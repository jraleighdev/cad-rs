use crate::shape::Shape;
use opencascade_sys as ffi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    InvalidDims,
    KernelFailed,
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
