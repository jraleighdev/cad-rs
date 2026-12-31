use model::{Sketch, SketchConstraint, SolveStatus};

#[test]
fn dimension_moves_line_endpoint() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _line = sk.add_line(a, b);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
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
    sk.add_constraint(SketchConstraint::Distance { a: origin, b: a, value: 40.0, var: None, offset: 0.0 })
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
    sk.add_constraint(SketchConstraint::Diameter { circle, value: 25.0, var: None, angle: 0.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (_, radius) = sk.circle_center_radius(circle);
    assert!((radius - 12.5).abs() < 1e-6, "got {radius}");
}

#[test]
fn inconsistent_reports_failing_indexes() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
        .unwrap();
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 40.0, var: None, offset: 0.0 })
        .unwrap();
    let status = sk.solve();
    assert!(!matches!(status, SolveStatus::SolvedOk { .. }));
    // The solver reports a non-empty subset of the conflicting constraints.
    let failed = sk.failed_constraints.iter().copied().collect::<std::collections::HashSet<_>>();
    assert!(!failed.is_empty());
    assert!(failed.is_subset(&[0usize, 1].into_iter().collect()));
}

#[test]
fn consistent_solve_clears_failures() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
        .unwrap();
    sk.solve();
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 40.0, var: None, offset: 0.0 })
        .unwrap();
    sk.solve();
    sk.remove_constraint(1);
    sk.solve();
    assert!(sk.failed_constraints.is_empty());
}

#[test]
fn single_point_no_constraints_solves() {
    let mut sk = Sketch::new();
    sk.add_point(10.0, 20.0);
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
}

#[test]
fn yz_plane_solves_dimension_and_maps_world() {
    // Sketch on the YZ plane: u→world y, v→world z.
    let mut sk = Sketch::on_plane(model::Plane::YZ);
    let a = sk.add_point(5.0, 0.0);
    let b = sk.add_point(20.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (au, av) = sk.point_pos(a);
    let (bu, bv) = sk.point_pos(b);
    let d = ((bu - au).powi(2) + (bv - av).powi(2)).sqrt();
    assert!((d - 30.0).abs() < 1e-6, "got {d}");
    // World mapping: a point at u=10,v=20 is (0, 10, 20) in mm.
    assert_eq!(model::Plane::YZ.to_world(10.0, 20.0), [0.0, 10.0, 20.0]);
}

#[test]
fn xz_plane_solves_dimension_and_maps_world() {
    let mut sk = Sketch::on_plane(model::Plane::XZ);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(40.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 40.0, var: None, offset: 0.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    // u→world x, v→world z.
    assert_eq!(model::Plane::XZ.to_world(7.0, 9.0), [7.0, 0.0, 9.0]);
}

#[test]
fn plane_quaternions_match_basis() {
    // The solver's normal entity is a quaternion; reconstruct its basis with
    // the same formulas slvs.h documents (U=rot(x̂), V=rot(ŷ), N=rot(ẑ)) and
    // check against each plane's basis.
    fn basis(quat: [f64; 4]) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let [w, x, y, z] = quat;
        let u = [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (z * x - w * y)];
        let v = [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x)];
        let n = [2.0 * (z * x + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)];
        (u, v, n)
    }
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    for (plane, u, v, n) in [
        (model::Plane::XY, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        (model::Plane::YZ, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        (model::Plane::XZ, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
    ] {
        let q = plane.quaternion();
        let (uq, vq, nq) = basis(q);
        assert!((0..3).all(|i| near(u[i], uq[i])), "{plane:?} U {uq:?}");
        assert!((0..3).all(|i| near(v[i], vq[i])), "{plane:?} V {vq:?}");
        assert!((0..3).all(|i| near(n[i], nq[i])), "{plane:?} N {nq:?}");
    }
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
        .add_constraint(SketchConstraint::Distance { a, b, value: 50.0, var: None, offset: 0.0 })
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
        .add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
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
        .add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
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
fn drag_moves_point_under_constraints() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    sk.add_constraint(SketchConstraint::Distance { a, b, value: 30.0, var: None, offset: 0.0 })
        .unwrap();
    sk.solve();
    // Drag A to (100, 0): the solver must keep |A−B| == 30 while following.
    let up = sk.points.iter().find(|p| p.id == a).unwrap().u_param;
    let vp = sk.points.iter().find(|p| p.id == a).unwrap().v_param;
    sk.set_point_pos(a, 100.0, 0.0);
    assert!(matches!(
        sk.solve_dragged(&[up, vp]),
        SolveStatus::SolvedOk { .. }
    ));
    let (ax, _) = sk.point_pos(a);
    assert!(ax > 50.0, "dragged point should have followed the cursor: ax={ax}");
    let (ax, ay) = sk.point_pos(a);
    let (bx, by) = sk.point_pos(b);
    let d = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    assert!((d - 30.0).abs() < 1e-6, "constraint broke during drag: {d}");
}

#[test]
fn drag_coincident_point_pulls_partner() {
    let mut sk = Sketch::new();
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(30.0, 30.0);
    sk.add_constraint(SketchConstraint::Coincident { a, b }).unwrap();
    sk.solve();
    sk.set_point_pos(a, 40.0, 0.0);
    sk.solve_dragged(&[]);
    assert_eq!(sk.point_pos(a), sk.point_pos(b), "coincident partner must follow");
}

// ---------- full constraint set ----------

fn line_from(sk: &mut Sketch, x1: f64, y1: f64, x2: f64, y2: f64) -> u32 {
    let a = sk.add_point(x1, y1);
    let b = sk.add_point(x2, y2);
    sk.add_line(a, b)
}

#[test]
fn horizontal_constraint_levels_a_line() {
    let mut sk = Sketch::new();
    let line = line_from(&mut sk, 0.0, 0.0, 50.0, 5.0);
    sk.add_constraint(SketchConstraint::Horizontal { line }).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (x1, y1) = sk.point_pos(sk.points[0].id);
    let (x2, y2) = sk.point_pos(sk.points[1].id);
    assert!((y1 - y2).abs() < 1e-9, "y1 {y1} y2 {y2}");
    assert!((x2 - x1).abs() > 10.0);
}

#[test]
fn vertical_constraint_squares_a_line() {
    let mut sk = Sketch::new();
    let line = line_from(&mut sk, 0.0, 0.0, 5.0, 50.0);
    sk.add_constraint(SketchConstraint::Vertical { line }).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (x1, _) = sk.point_pos(sk.points[0].id);
    let (x2, _) = sk.point_pos(sk.points[1].id);
    assert!((x1 - x2).abs() < 1e-9, "x1 {x1} x2 {x2}");
}

#[test]
fn parallel_constraint_aligns_two_lines() {
    let mut sk = Sketch::new();
    let a = line_from(&mut sk, 0.0, 0.0, 50.0, 0.0);
    let b = line_from(&mut sk, 0.0, 10.0, 45.0, 3.0);
    sk.add_constraint(SketchConstraint::Parallel { a, b }).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (ax1, ay1) = sk.point_pos(sk.points[0].id);
    let (ax2, ay2) = sk.point_pos(sk.points[1].id);
    let (bx1, by1) = sk.point_pos(sk.points[2].id);
    let (bx2, by2) = sk.point_pos(sk.points[3].id);
    let da = (ay2 - ay1) / (ax2 - ax1);
    let db = (by2 - by1) / (bx2 - bx1);
    assert!((da - db).abs() < 1e-9, "slopes must match: {da} vs {db}");
}

#[test]
fn perpendicular_constraint_squares_two_lines() {
    let mut sk = Sketch::new();
    let a = line_from(&mut sk, 0.0, 0.0, 50.0, 0.0);
    let b = line_from(&mut sk, 0.0, 0.0, 5.0, 45.0);
    sk.add_constraint(SketchConstraint::Perpendicular { a, b }).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (ax1, ay1) = sk.point_pos(sk.points[0].id);
    let (ax2, ay2) = sk.point_pos(sk.points[1].id);
    let (bx1, by1) = sk.point_pos(sk.points[2].id);
    let (bx2, by2) = sk.point_pos(sk.points[3].id);
    let dot = (ax2 - ax1) * (bx2 - bx1) + (ay2 - ay1) * (by2 - by1);
    assert!(dot.abs() < 1e-6, "dot {dot}");
}

#[test]
fn equal_length_constraint() {
    let mut sk = Sketch::new();
    let a = line_from(&mut sk, 0.0, 0.0, 50.0, 0.0);
    let b = line_from(&mut sk, 0.0, 10.0, 10.0, 10.0);
    sk.add_constraint(SketchConstraint::EqualLength { a, b }).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let la = {
        let (ax1, ay1) = sk.point_pos(sk.points[0].id);
        let (ax2, ay2) = sk.point_pos(sk.points[1].id);
        ((ax2 - ax1).powi(2) + (ay2 - ay1).powi(2)).sqrt()
    };
    let lb = {
        let (bx1, by1) = sk.point_pos(sk.points[2].id);
        let (bx2, by2) = sk.point_pos(sk.points[3].id);
        ((bx2 - bx1).powi(2) + (by2 - by1).powi(2)).sqrt()
    };
    assert!((la - lb).abs() < 1e-6, "la {la} lb {lb}");
}

#[test]
fn angle_constraint_sets_angle_between_lines() {
    let mut sk = Sketch::new();
    // Two lines sharing point (0,0): one along +x, one going down-ish.
    let a = line_from(&mut sk, 0.0, 0.0, 50.0, 0.0);
    let b = line_from(&mut sk, 0.0, 0.0, -20.0, -5.0);
    sk.add_constraint(SketchConstraint::Angle { a, b, degrees: 45.0 })
        .unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    // Angle between the two line directions is 45° (or 135°/225°/315° — the
    // unsigned angle is 45 modulo the direction picks).
    let (ax1, ay1) = sk.point_pos(sk.points[0].id);
    let (ax2, ay2) = sk.point_pos(sk.points[1].id);
    let (bx1, by1) = sk.point_pos(sk.points[2].id);
    let (bx2, by2) = sk.point_pos(sk.points[3].id);
    let ang = {
        let d1 = ((ax2 - ax1), (ay2 - ay1));
        let d2 = ((bx2 - bx1), (by2 - by1));
        let dot = d1.0 * d2.0 + d1.1 * d2.1;
        let m1 = (d1.0 * d1.0 + d1.1 * d1.1).sqrt();
        let m2 = (d2.0 * d2.0 + d2.1 * d2.1).sqrt();
        (dot.abs() / (m1 * m2)).clamp(-1.0, 1.0).acos() * 180.0 / std::f64::consts::PI
    };
    assert!((ang - 45.0).abs() < 1e-6, "angle {ang}");
}

#[test]
fn arc_solves_with_start_end_center() {
    let mut sk = Sketch::new();
    let c = sk.add_point(0.0, 0.0);
    let a = sk.add_point(30.0, 0.0);
    let b = sk.add_point(0.0, 30.0);
    let arc = sk.add_arc(c, a, b);
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    // Geometry helper reads back the three defining points.
    let (cc, pa, pb) = sk.arc_points(arc);
    assert_eq!(cc, sk.point_pos(c));
    assert_eq!(pa, sk.point_pos(a));
    assert_eq!(pb, sk.point_pos(b));
    // Radius comes from |start - center|; sweep is CCW in plane UV.
    let ((cu, cv), (au, av), (bu, bv)) = sk.arc_points(arc);
    let r = ((au - cu).powi(2) + (av - cv).powi(2)).sqrt();
    assert!((r - 30.0).abs() < 1e-9);
    let _ = (bu, bv);
    // Dragging a point re-solves without error.
    assert!(matches!(
        sk.solve_dragged(&[c]),
        SolveStatus::SolvedOk { .. }
    ));
}

#[test]
fn diameter_constraint_accepts_arc_and_edits() {
    let mut sk = Sketch::new();
    let c = sk.add_point(0.0, 0.0);
    let a = sk.add_point(20.0, 0.0);
    let b = sk.add_point(0.0, 20.0);
    let arc = sk.add_arc(c, a, b);
    // Diameter = 40 at add time.
    let idx = sk
        .add_constraint(SketchConstraint::Diameter { circle: arc, value: 40.0, var: None, angle: 0.0 })
        .expect("diameter accepted on arc");
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    // Edit the diameter to 20: the solver moves the geometry to fit.
    sk.set_dimension(idx, 20.0).unwrap();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (cc, (au, av), _) = sk.arc_points(arc);
    let r = ((au - cc.0).powi(2) + (av - cc.1).powi(2)).sqrt();
    assert!((r - 10.0).abs() < 1e-6, "radius after edit: {r}");
}
