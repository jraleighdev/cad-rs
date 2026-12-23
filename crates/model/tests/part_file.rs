use model::{Plane, Sketch, SketchConstraint};

#[test]
fn sketch_json_roundtrip() {
    let mut sk = Sketch::on_plane(Plane::YZ);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance { a, b, value: 50.0 });
    let json = serde_json::to_string(&sk).unwrap();
    let back: Sketch = serde_json::from_str(&json).unwrap();
    assert_eq!(back.plane, Plane::YZ);
    assert_eq!(back.points.len(), 2);
    assert_eq!(back.entities.len(), 1);
    assert_eq!(back.constraints.len(), 1);
    assert_eq!(back.params, sk.params);
}

#[test]
fn next_ids_continue_after_load() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(10.0, 0.0);
    let _ = sk.add_line(a, b);
    let json = serde_json::to_string(&sk).unwrap();
    let mut back: Sketch = serde_json::from_str(&json).unwrap();
    // Adding to the loaded sketch must not collide with loaded ids.
    let c = back.add_point(20.0, 20.0);
    assert_ne!(c, a);
    assert_ne!(c, b);
    // Ruling: plan said `.is_ok()` but add_line returns u32, not Result.
    let _ = back.add_line(a, c);
}
