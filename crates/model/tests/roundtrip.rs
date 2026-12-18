use model::{Sketch, SketchConstraint, SolveStatus};

#[test]
fn dimension_moves_line_endpoint() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _line = sk.add_line(a, b);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (ax, ay) = sk.point_pos(a);
    let (bx, by) = sk.point_pos(b);
    let d = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    assert!((d - 30.0).abs() < 1e-6, "got {d}");
}

#[test]
fn coincident_merges_position() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(30.0, 30.0);
    let origin = sk.origin_point();
    sk.add_constraint(SketchConstraint::Coincident { a, b }).unwrap();
    sk.add_constraint(SketchConstraint::Distance { a: origin, b: a, value: 40.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    assert_eq!(sk.point_pos(a), sk.point_pos(b));
    let (x, y) = sk.point_pos(a);
    assert!((x * x + y * y).sqrt() - 40.0 < 1e-6, "got ({x},{y})");
}

#[test]
fn diameter_solves_circle() {
    let mut sk = Sketch::new();
    let c = sk.add_point(10.0, 10.0);
    let circle = sk.add_circle(c, 50.0);
    sk.add_constraint(SketchConstraint::Diameter { circle, value: 25.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (_, radius) = sk.circle_center_radius(circle);
    assert!((radius - 12.5).abs() < 1e-6, "got {radius}");
}

#[test]
fn inconsistent_reports_error() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0 })
        .unwrap();
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 40.0 })
        .unwrap();
    let status = sk.solve();
    assert!(!matches!(status, SolveStatus::SolvedOk { .. }));
}

#[test]
fn single_point_no_constraints_solves() {
    let mut sk = Sketch::new();
    sk.add_point(10.0, 20.0);
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
}

#[test]
fn distinct_points_same_position_stay_distinct() {
    let mut sk = Sketch::new();
    let a = sk.add_point(10.0, 20.0);
    let b = sk.add_point(10.0, 20.0);
    assert_ne!(a, b);
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    assert_eq!(sk.point_pos(a), sk.point_pos(b));
}

#[test]
fn edit_dimension_resolves() {
    // Line with distance 50; set_dimension → 30; solve; |B-A| == 30.
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let idx = sk
        .add_constraint(SketchConstraint::Distance { a, b, value: 50.0 })
        .unwrap();
    sk.solve();
    sk.set_dimension(idx, 30.0).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (ax, ay) = sk.point_pos(a);
    let (bx, by) = sk.point_pos(b);
    let d = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    assert!((d - 30.0).abs() < 1e-6, "got {d}");
}

#[test]
fn remove_constraint_unconstrains() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let idx = sk
        .add_constraint(SketchConstraint::Distance { a, b, value: 30.0 })
        .unwrap();
    sk.solve();
    sk.remove_constraint(idx);
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
}

#[test]
fn delete_line_removes_points_and_constraints() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    let idx = sk
        .add_constraint(SketchConstraint::Distance { a, b, value: 30.0 })
        .unwrap();
    sk.remove_entity(line);
    assert_eq!(sk.entities.len(), 0);
    assert_eq!(sk.points.len(), 0, "endpoints of a deleted line go too");
    assert_eq!(sk.constraints.len(), 0, "constraints referencing deleted points go too");
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    assert_eq!(idx, idx); // idx no longer meaningful; remove_entity is id-based
}

#[test]
fn delete_point_takes_dependent_entity() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    sk.add_line(a, b);
    sk.remove_entity(a); // deleting a point removes the line through it
    assert_eq!(sk.entities.len(), 0);
    assert_eq!(sk.points.len(), 1);
}

#[test]
fn delete_circle_removes_center_and_dist_entity() {
    let mut sk = Sketch::new();
    let c = sk.add_point(10.0, 10.0);
    let circle = sk.add_circle(c, 10.0);
    sk.remove_entity(circle);
    assert_eq!(sk.entities.len(), 0);
    assert_eq!(sk.points.len(), 0, "center point goes too");
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
}

#[test]
fn delete_unknown_entity_is_noop() {
    let mut sk = Sketch::new();
    sk.add_point(0.0, 0.0);
    sk.remove_entity(9999);
    assert_eq!(sk.points.len(), 1);
}
