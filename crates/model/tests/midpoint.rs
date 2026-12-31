use model::{Plane, Sketch, SketchConstraint, SketchError, SolveStatus};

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

fn line_and_constrained_point() -> (Sketch, u32, u32, u32) {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 3.0);
    sk.add_constraint(SketchConstraint::Midpoint { point: p, line })
        .unwrap();
    (sk, a, b, p)
}

/// The constrained line, fully anchored: `a` on the origin, the line
/// horizontal, `b` 50 mm out. Without an anchor the solve is
/// under-constrained and the solver's least-norm step drifts every free
/// point (midpoint equations are translation-invariant), so tracking
/// must be tested on a determinate sketch.
fn anchored_midpoint_sketch() -> (Sketch, u32, u32, u32) {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let p = sk.add_point(25.0, 3.0);
    sk.add_constraint(SketchConstraint::Midpoint { point: p, line })
        .unwrap();
    let origin = sk.origin_point();
    sk.add_constraint(SketchConstraint::Coincident { a, b: origin })
        .unwrap();
    sk.add_constraint(SketchConstraint::Horizontal { line })
        .unwrap();
    (sk, a, b, p)
}

#[test]
fn midpoint_tracks_line_endpoints() {
    let (mut sk, _a, b, p) = anchored_midpoint_sketch();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (x, y) = sk.point_pos(p);
    assert!((x - 25.0).abs() < 1e-6 && y.abs() < 1e-6);
    // Drag the far endpoint the way the app does: move it, then solve
    // with its params marked dragged (drag-to-solve).
    sk.set_point_pos(b, 80.0, 0.0);
    let bpt = sk.points.iter().find(|pt| pt.id == b).copied().unwrap();
    assert!(matches!(
        sk.solve_dragged(&[bpt.u_param, bpt.v_param]),
        SolveStatus::SolvedOk { .. }
    ));
    let (x, y) = sk.point_pos(p);
    assert!((x - 40.0).abs() < 1e-2 && y.abs() < 1e-6, "point tracked the midpoint");
}

#[test]
fn midpoint_conflict_reports_inconsistent() {
    let (mut sk, a, b, p) = anchored_midpoint_sketch();
    // Pin the line's length too: then the midpoint forces p=(25,0) and a
    // 70 mm distance to the origin cannot hold — unsatisfiable, and the
    // sketch keeps its shape (failed-solve write-back guard).
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
        .unwrap();
    let origin = sk.origin_point();
    sk.add_constraint(SketchConstraint::Distance { a: origin, b: p, value: 70.0, var: None, offset: 0.0 })
        .unwrap();
    let before = sk.point_pos(p);
    let status = sk.solve();
    assert!(
        !matches!(status, SolveStatus::SolvedOk { .. } | SolveStatus::RedundantOk),
        "conflicting midpoint must not solve (got {status:?})"
    );
    let (x, y) = sk.point_pos(p);
    let (bx, by) = before;
    assert!((x - bx).abs() < 1e-9 && (y - by).abs() < 1e-9, "no deformation on failure");
}
