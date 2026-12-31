use model::{Plane, Sketch, SketchConstraint, SketchError};

#[test]
fn add_constraint_validates_midpoint() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 0.0);
    assert!(matches!(
        sk.add_constraint(SketchConstraint::Midpoint { point: 9999, line }),
        Err(SketchError::UnknownPoint)
    ));
    assert!(matches!(
        sk.add_constraint(SketchConstraint::Midpoint { point: p, line: 9999 }),
        Err(SketchError::UnknownEntity)
    ));
    // The origin anchors the workplane; it is never a placeable midpoint.
    let origin = sk.origin_point();
    assert!(matches!(
        sk.add_constraint(SketchConstraint::Midpoint { point: origin, line }),
        Err(SketchError::UnknownPoint)
    ));
}

#[test]
fn midpoint_constraint_roundtrips_serde() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 3.0);
    sk.add_constraint(SketchConstraint::Midpoint { point: p, line })
        .unwrap();
    let json = serde_json::to_string(&sk).unwrap();
    let back: Sketch = serde_json::from_str(&json).unwrap();
    assert!(matches!(
        back.constraints[0],
        SketchConstraint::Midpoint { .. }
    ));
}

#[test]
fn delete_line_takes_midpoint_point_and_constraint() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 3.0);
    sk.add_constraint(SketchConstraint::Midpoint { point: p, line })
        .unwrap();
    sk.remove_entity(9999); // nonexistent id: no-op
    assert!(sk.points.iter().any(|pt| pt.id == p));
    sk.remove_entity(line);
    assert!(
        !sk.constraints
            .iter()
            .any(|c| matches!(c, SketchConstraint::Midpoint { .. })),
        "constraint dropped with the line"
    );
    assert!(
        sk.points.iter().all(|pt| pt.id != p),
        "derived midpoint point dies with the line"
    );
    // Endpoints are swept as today.
    assert!(sk.points.iter().all(|pt| pt.id != a && pt.id != b));
}

#[test]
fn delete_line_cascades_through_midpoint_point() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 3.0);
    sk.add_constraint(SketchConstraint::Midpoint { point: p, line })
        .unwrap();
    // A second line hangs off the midpoint point.
    let q = sk.add_point(25.0, 30.0);
    let _l2 = sk.add_line(p, q);
    sk.remove_entity(line);
    assert!(sk.points.iter().all(|pt| pt.id != p), "midpoint point cascades");
    assert!(
        sk.constraints
            .iter()
            .all(|c| !matches!(c, SketchConstraint::Midpoint { .. })),
        "midpoint constraint gone"
    );
    // The hanging second line died through p; its other endpoint survives.
    assert!(sk.points.iter().all(|pt| pt.id != a));
    assert!(sk.points.iter().any(|pt| pt.id == q));
    assert_eq!(sk.entities.len(), 0);
}
