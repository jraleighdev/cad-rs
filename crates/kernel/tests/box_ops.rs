use kernel::{export_stl, make_box, tessellate, KernelError};

#[test]
fn box_volume() {
    let shape = make_box(10.0, 20.0, 30.0).expect("make_box");
    assert!((shape.volume() - 6000.0).abs() < 1e-6, "got {}", shape.volume());
}

#[test]
fn negative_dims_rejected() {
    assert!(matches!(
        make_box(-1.0, 20.0, 30.0),
        Err(KernelError::InvalidDims)
    ));
}

#[test]
fn zero_dim_rejected() {
    assert!(matches!(make_box(0.0, 20.0, 30.0), Err(KernelError::InvalidDims)));
}

#[test]
fn nan_dims_rejected() {
    assert!(matches!(
        make_box(f64::NAN, 20.0, 30.0),
        Err(KernelError::InvalidDims)
    ));
}

#[test]
fn box_tessellation_triangle_count() {
    let shape = make_box(50.0, 50.0, 25.0).expect("make_box");
    let tess = tessellate(&shape, 0.1).expect("tessellate");
    assert_eq!(tess.mesh.indices.len(), 36); // 12 triangles
}

#[test]
fn box_tessellation_corners_present() {
    let shape = make_box(50.0, 50.0, 25.0).expect("make_box");
    let tess = tessellate(&shape, 0.1).expect("tessellate");
    // All 8 corners of the box appear among the tessellation vertices.
    let corners = [
        [0.0, 0.0, 0.0], [50.0, 0.0, 0.0], [0.0, 50.0, 0.0], [50.0, 50.0, 0.0],
        [0.0, 0.0, 25.0], [50.0, 0.0, 25.0], [0.0, 50.0, 25.0], [50.0, 50.0, 25.0],
    ];
    for c in corners {
        let hit = tess.mesh.positions.iter().any(|p| {
            p.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-3)
        });
        assert!(hit, "corner {c:?} missing");
    }
    // Edges overlay exists and is a line list (even count).
    assert_eq!(tess.edges.len() % 2, 0);
    assert!(!tess.edges.is_empty());
}

#[test]
fn stl_file_written() {
    let shape = make_box(50.0, 50.0, 25.0).expect("make_box");
    let path = std::env::temp_dir().join("cad-rs-test-box.stl");
    export_stl(&shape, &path).expect("export_stl");

    let text = std::fs::read_to_string(&path).expect("stl file readable");
    assert!(text.starts_with("solid"));
    assert!(text.trim_end().ends_with("endsolid"));
    // A box has exactly 12 triangles.
    assert_eq!(text.matches("facet normal").count(), 12);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn stl_bad_path_is_error() {
    let shape = make_box(50.0, 50.0, 25.0).expect("make_box");
    assert!(export_stl(&shape, std::path::Path::new("/nonexistent-dir/x.stl")).is_err());
}

#[test]
fn edge_overlay_is_topological_edges() {
    let shape = make_box(50.0, 50.0, 25.0).expect("make_box");
    let tess = tessellate(&shape, 0.1).expect("tessellate");
    // A box has exactly 12 topological edges → 24 line-list positions.
    // Faces carry coincident-but-distinct node copies, so dedup must be
    // by position, not by vertex index.
    assert_eq!(tess.edges.len(), 24, "edge overlay should be 12 deduped segments");
}
