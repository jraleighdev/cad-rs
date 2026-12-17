use crate::mesh::Mesh;
use crate::shape::Shape;
use opencascade_sys as ffi;
use std::collections::hash_map::Entry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    InvalidDims,
    KernelFailed,
    TriangulationFailed,
    StlWriteFailed,
}

/// Tessellation of a shape plus its visible edges as a line list.
pub struct Tessellation {
    pub mesh: Mesh,
    /// Line-list vertex positions (pairs of segment endpoints).
    pub edges: Vec<[f32; 3]>,
}

fn explore_faces(shape: &Shape) -> Vec<cxx::UniquePtr<ffi::topo_ds::TopoDS_Face>> {
    let mut faces = Vec::new();
    let mut explorer =
        ffi::top_exp::TopExp_Explorer_new(&shape.inner, ffi::top_abs::TopAbs_ShapeEnum::TopAbs_FACE);
    while explorer.More() {
        let topods_face = ffi::top_exp::ExplorerCurrentShape(&explorer);
        let face = ffi::topo_ds::TopoDS::Face(&topods_face);
        faces.push(ffi::topo_ds::TopoDS_Face_to_owned(face));
        explorer.pin_mut().Next();
    }
    faces
}

/// Write the shape as a binary STL file (triangulates at 0.001 mm chordal
/// tolerance). Overwrites an existing file.
pub fn export_stl(shape: &Shape, path: &std::path::Path) -> Result<(), KernelError> {
    // OCCT's StlAPI_Writer does not mesh internally; triangulate first.
    let mesher = ffi::b_rep_mesh::IncrementalMesh_new(&shape.inner, 0.001);
    if !mesher.IsDone() {
        return Err(KernelError::TriangulationFailed);
    }
    let mut writer = ffi::stl_api::StlAPI_Writer_new();
    let Some(path_str) = path.to_str() else {
        return Err(KernelError::StlWriteFailed);
    };
    if ffi::stl_api::write_stl(writer.pin_mut(), &shape.inner, path_str.to_string()) {
        Ok(())
    } else {
        Err(KernelError::StlWriteFailed)
    }
}

/// Tessellate the shape with the given linear deflection (mm).
pub fn tessellate(shape: &Shape, linear_deflection: f64) -> Result<Tessellation, KernelError> {
    let mesher =
        ffi::b_rep_mesh::IncrementalMesh_new(&shape.inner, linear_deflection);
    if !mesher.IsDone() {
        return Err(KernelError::TriangulationFailed);
    }

    let mut mesh = Mesh::default();
    // Boundary edges: triangle edges used by exactly one triangle.
    let mut boundary: std::collections::HashMap<[u32; 2], ()> = std::collections::HashMap::new();

    for face in explore_faces(shape) {
        let mut location = ffi::top_loc::Location_new();
        let triangulation_handle = ffi::b_rep::BRep_Tool_Triangulation(&face, location.pin_mut());
        let Some(triangulation) = ffi::poly::Handle_Poly_Triangulation_Get(&triangulation_handle)
            .ok() else {
            return Err(KernelError::TriangulationFailed);
        };
        let trsf = ffi::top_loc::TopLoc_Location_Transformation(&location);

        let index_offset = mesh.positions.len() as u32;
        let face_point_count = triangulation.NbNodes();

        ffi::b_rep_lib::BRepLib_ToolTriangulatedShape::ComputeNormals(
            &face,
            &triangulation_handle,
        );

        for i in 1..=face_point_count {
            let mut point = ffi::poly::Poly_Triangulation_Node(triangulation, i);
            point.pin_mut().Transform(&trsf);
            mesh.positions.push([point.X() as f32, point.Y() as f32, point.Z() as f32]);
            let normal = ffi::poly::Poly_Triangulation_Normal(triangulation, i);
            mesh.normals.push([normal.X() as f32, normal.Y() as f32, normal.Z() as f32]);
        }

        let reversed = face.Orientation() != ffi::top_abs::TopAbs_Orientation::TopAbs_FORWARD;
        for i in 1..=triangulation.NbTriangles() {
            let triangle = triangulation.Triangle(i);
            let (a, b, c) = {
                let (a, b, c) = (
                    index_offset + triangle.Value(1) as u32 - 1,
                    index_offset + triangle.Value(2) as u32 - 1,
                    index_offset + triangle.Value(3) as u32 - 1,
                );
                if reversed { (a, c, b) } else { (a, b, c) }
            };
            mesh.indices.extend_from_slice(&[a, b, c]);
            // Record the triangle's edges; an edge seen twice is interior.
            for edge in [[a, b], [b, c], [c, a]] {
                let key = if edge[0] < edge[1] { edge } else { [edge[1], edge[0]] };
                match boundary.entry(key) {
                    Entry::Vacant(e) => {
                        e.insert(());
                    }
                    Entry::Occupied(e) => {
                        e.remove();
                    }
                }
            }
        }
    }

    // The same face triangulation node is shared between faces, so a
    // boundary edge used once is a silhouette/topological edge.
    let mut edges = Vec::new();
    let mut boundary: Vec<_> = boundary.into_keys().collect();
    boundary.sort();
    for [a, b] in boundary {
        edges.push(mesh.positions[a as usize]);
        edges.push(mesh.positions[b as usize]);
    }

    Ok(Tessellation { mesh, edges })
}

/// An axis-aligned box with one corner at the origin, extending into
/// +X (width), +Y (height), +Z (depth). All dimensions in mm.
pub fn make_box(width: f64, height: f64, depth: f64) -> Result<Shape, KernelError> {
    let valid = |v: f64| v > 0.0 && v.is_finite();
    if !(valid(width) && valid(height) && valid(depth)) {
        return Err(KernelError::InvalidDims);
    }
    let point = ffi::gp::new_point(0.0, 0.0, 0.0);
    let mut maker = ffi::b_rep_prim_api::BRepPrimAPI_MakeBox_new(&point, width, height, depth);
    let shape = maker.pin_mut().Shape();
    if shape.IsNull() {
        return Err(KernelError::KernelFailed);
    }
    Ok(Shape::from_topods(ffi::topo_ds::TopoDS_Shape_to_owned(shape)))
}
