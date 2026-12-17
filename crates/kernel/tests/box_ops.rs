use kernel::{make_box, KernelError};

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
