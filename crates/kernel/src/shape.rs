use cxx::UniquePtr;
use opencascade_sys as ffi;

/// A B-Rep shape handle from the OCCT kernel.
pub struct Shape {
    pub(crate) inner: UniquePtr<ffi::topo_ds::TopoDS_Shape>,
}

impl Shape {
    pub fn from_topods(inner: UniquePtr<ffi::topo_ds::TopoDS_Shape>) -> Self {
        Self { inner }
    }

    /// Exact solid volume in mm³ via OCCT's GProp volume properties.
    /// Zero for non-solid shapes.
    pub fn volume(&self) -> f64 {
        let mut props = ffi::g_prop::GProps_new();
        ffi::b_rep_g_prop::BRepGProp::VolumeProperties(
            &self.inner,
            props.pin_mut(),
            false,
            false,
            false,
        );
        props.Mass()
    }
}
