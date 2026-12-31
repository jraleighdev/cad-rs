//! Vendored libslvs — the SolveSpace geometric constraint solver (GPLv3).
//! Sources: solvespace/solvespace, see third_party/libslvs/README.md.
//!
//! Safe wrapper over the C API (slvs.h): build a System from plain Rust
//! buffers, call Slvs_Solve, read back solved parameter values.

/// Result of `System::solve`. Mirrors `SLVS_RESULT_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveStatus {
    SolvedOk { dof: u32 },
    Inconsistent,
    DidntConverge,
    TooManyUnknowns,
    RedundantOk,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SlvsParam {
    h: u32,
    group: u32,
    val: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SlvsEntity {
    h: u32,
    group: u32,
    kind: i32,
    wrkpl: u32,
    point: [u32; 4],
    normal: u32,
    distance: u32,
    param: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SlvsConstraint {
    h: u32,
    group: u32,
    kind: i32,
    wrkpl: u32,
    val_a: f64,
    pt_a: u32,
    pt_b: u32,
    entity_a: u32,
    entity_b: u32,
    entity_c: u32,
    entity_d: u32,
    other: i32,
    other2: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct SlvsSystem {
    param: *mut SlvsParam,
    params: i32,
    entity: *mut SlvsEntity,
    entities: i32,
    constraint: *mut SlvsConstraint,
    constraints: i32,
    dragged: *mut u32,
    ndragged: i32,
    calculate_faileds: i32,
    failed: *mut u32,
    faileds: i32,
    dof: i32,
    result: i32,
}

// slvs.h constants
const E_POINT_IN_3D: i32 = 50000;
const E_POINT_IN_2D: i32 = 50001;
const E_NORMAL_IN_3D: i32 = 60000;
const E_WORKPLANE: i32 = 80000;
const E_LINE_SEGMENT: i32 = 80001;
const E_CIRCLE: i32 = 80003;
const E_ARC_OF_CIRCLE: i32 = 80004;
const C_POINTS_COINCIDENT: i32 = 100000;
const C_PT_PT_DISTANCE: i32 = 100001;
const C_HORIZONTAL: i32 = 100019;
const C_VERTICAL: i32 = 100020;
const C_DIAMETER: i32 = 100021;
const C_ANGLE: i32 = 100024;
const C_PARALLEL: i32 = 100025;
const C_PERPENDICULAR: i32 = 100026;
const C_EQUAL_LENGTH_LINES: i32 = 100008;
const C_AT_MIDPOINT: i32 = 100018;
const C_CURVE_CURVE_TANGENT: i32 = 100032;

unsafe extern "C" {
    fn Slvs_Solve(sys: *mut SlvsSystem, hg: u32);
}

/// The vendored solver keeps global state (static Sketch/System in lib.cpp)
/// and is not thread-safe; every solve takes this lock.
static SOLVER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Default)]
pub struct System {
    params: Vec<SlvsParam>,
    entities: Vec<SlvsEntity>,
    constraints: Vec<SlvsConstraint>,
    dragged: Vec<u32>,
    /// Handles of constraints the solver blamed for the last failed solve
    /// (only populated when the solve failed).
    failed: Vec<u32>,
}

impl System {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_param(&mut self, h: u32, val: f64) {
        self.params.push(SlvsParam { h, group: 1, val });
    }

    pub fn add_point_2d(&mut self, h: u32, workplane: u32, u: u32, v: u32) {
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: E_POINT_IN_2D,
            wrkpl: workplane,
            ..Default::default()
        };
        e.param = [u, v, 0, 0];
        self.entities.push(e);
    }

    pub fn add_point_3d(&mut self, h: u32, group: u32, x: u32, y: u32, z: u32) {
        let mut e = SlvsEntity {
            h,
            group,
            kind: E_POINT_IN_3D,
            ..Default::default()
        };
        e.param = [x, y, z, 0];
        self.entities.push(e);
    }

    pub fn add_normal_3d(&mut self, h: u32, group: u32, qw: u32, qx: u32, qy: u32, qz: u32) {
        let mut e = SlvsEntity {
            h,
            group,
            kind: E_NORMAL_IN_3D,
            ..Default::default()
        };
        e.param = [qw, qx, qy, qz];
        self.entities.push(e);
    }

    pub fn add_workplane(&mut self, h: u32, origin: u32, normal: u32) {
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: E_WORKPLANE,
            ..Default::default()
        };
        e.point[0] = origin;
        e.normal = normal;
        self.entities.push(e);
    }

    pub fn add_line_segment(&mut self, h: u32, workplane: u32, pta: u32, ptb: u32) {
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: E_LINE_SEGMENT,
            wrkpl: workplane,
            ..Default::default()
        };
        e.point[0] = pta;
        e.point[1] = ptb;
        self.entities.push(e);
    }

    /// Arc of circle: center/start/end points, CCW around `normal`'s UV.
    /// Radius is implicit from the start point (solver convention).
    pub fn add_arc(&mut self, h: u32, workplane: u32, normal: u32, center: u32, start: u32, end: u32) {
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: E_ARC_OF_CIRCLE,
            wrkpl: workplane,
            ..Default::default()
        };
        e.point[0] = center;
        e.point[1] = start;
        e.point[2] = end;
        e.normal = normal;
        self.entities.push(e);
    }

    pub fn add_distance_entity(&mut self, h: u32, workplane: u32, param: u32) {
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: 70000, // SLVS_E_DISTANCE
            wrkpl: workplane,
            ..Default::default()
        };
        e.param[0] = param;
        self.entities.push(e);
    }

    pub fn add_circle(
        &mut self,
        h: u32,
        workplane: u32,
        center: u32,
        normal: u32,
        distance_entity: u32,
        _radius_param: u32,
    ) {
        // slvs.h Slvs_MakeCircle: point[0] = center, normal = normal entity,
        // distance = DISTANCE entity wrapping the radius param.
        let mut e = SlvsEntity {
            h,
            group: 1,
            kind: E_CIRCLE,
            wrkpl: workplane,
            ..Default::default()
        };
        e.point[0] = center;
        e.normal = normal;
        e.distance = distance_entity;
        self.entities.push(e);
    }

    pub fn add_constraint_coincident(&mut self, h: u32, workplane: u32, pta: u32, ptb: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_POINTS_COINCIDENT,
            wrkpl: workplane,
            pt_a: pta,
            pt_b: ptb,
            ..Default::default()
        });
    }

    pub fn add_constraint_distance(
        &mut self,
        h: u32,
        workplane: u32,
        pta: u32,
        ptb: u32,
        value: f64,
    ) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_PT_PT_DISTANCE,
            wrkpl: workplane,
            val_a: value,
            pt_a: pta,
            pt_b: ptb,
            ..Default::default()
        });
    }

    pub fn add_constraint_diameter(&mut self, h: u32, circle: u32, value: f64) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_DIAMETER,
            entity_a: circle,
            val_a: value,
            ..Default::default()
        });
    }

    /// Horizontal/Vertical: `line`'s endpoints level in v (resp. u) within
    /// the workplane.
    /// Midpoint of a workplane line (`pt_a` = the constrained point,
    /// `entity_a` = the line — `Slvs_Midpoint`'s field layout).
    pub fn add_constraint_at_midpoint(&mut self, h: u32, workplane: u32, point: u32, line: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_AT_MIDPOINT,
            wrkpl: workplane,
            pt_a: point,
            entity_a: line,
            ..Default::default()
        });
    }

    pub fn add_constraint_horizontal(&mut self, h: u32, workplane: u32, line: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_HORIZONTAL,
            wrkpl: workplane,
            entity_a: line,
            ..Default::default()
        });
    }

    pub fn add_constraint_vertical(&mut self, h: u32, workplane: u32, line: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_VERTICAL,
            wrkpl: workplane,
            entity_a: line,
            ..Default::default()
        });
    }

    pub fn add_constraint_parallel(&mut self, h: u32, workplane: u32, a: u32, b: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_PARALLEL,
            wrkpl: workplane,
            entity_a: a,
            entity_b: b,
            ..Default::default()
        });
    }

    pub fn add_constraint_perpendicular(&mut self, h: u32, workplane: u32, a: u32, b: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_PERPENDICULAR,
            wrkpl: workplane,
            entity_a: a,
            entity_b: b,
            ..Default::default()
        });
    }

    pub fn add_constraint_equal_length(&mut self, h: u32, workplane: u32, a: u32, b: u32) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_EQUAL_LENGTH_LINES,
            wrkpl: workplane,
            entity_a: a,
            entity_b: b,
            ..Default::default()
        });
    }

    /// Angle between two lines in degrees (valA semantics).
    pub fn add_constraint_angle(&mut self, h: u32, workplane: u32, a: u32, b: u32, degrees: f64) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_ANGLE,
            wrkpl: workplane,
            val_a: degrees,
            entity_a: a,
            entity_b: b,
            ..Default::default()
        });
    }

    /// Two lines tangent at a shared endpoint (CURVE_CURVE_TANGENT).
    pub fn add_constraint_tangent_lines(
        &mut self,
        h: u32,
        workplane: u32,
        a: u32,
        b: u32,
        shared_point: u32,
    ) {
        self.constraints.push(SlvsConstraint {
            h,
            group: 1,
            kind: C_CURVE_CURVE_TANGENT,
            wrkpl: workplane,
            entity_a: a,
            entity_b: b,
            pt_a: shared_point,
            pt_b: shared_point,
            ..Default::default()
        });
    }

    pub fn mark_dragged(&mut self, param: u32) {
        self.dragged.push(param);
    }

    pub fn param_value(&self, h: u32) -> f64 {
        self.params
            .iter()
            .find(|p| p.h == h)
            .map(|p| p.val)
            .unwrap_or(f64::NAN)
    }

    /// Handles of the constraints the solver blamed for the last failed
    /// solve (empty after a successful solve).
    pub fn failed_constraints(&self) -> &[u32] {
        &self.failed
    }

    /// Solve group `hg` in place: parameter values are updated in `self`.
    pub fn solve(&mut self, group: u32) -> SolveStatus {
        let mut failed: Vec<u32> = vec![0; self.constraints.len().max(1)];
        let mut sys = SlvsSystem {
            param: self.params.as_mut_ptr(),
            params: self.params.len() as i32,
            entity: self.entities.as_mut_ptr(),
            entities: self.entities.len() as i32,
            constraint: self.constraints.as_mut_ptr(),
            constraints: self.constraints.len() as i32,
            dragged: self.dragged.as_mut_ptr(),
            ndragged: self.dragged.len() as i32,
            calculate_faileds: 1,
            failed: failed.as_mut_ptr(),
            faileds: failed.len() as i32,
            dof: 0,
            result: 0,
        };
        // SAFETY: Slvs_System fields point at our live buffers, laid out
        // exactly per slvs.h; Slvs_Solve only mutates param values in place
        // and writes failing constraint handles into `failed`.
        let _guard = SOLVER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { Slvs_Solve(&mut sys, group) };
        let n = (sys.faileds as usize).min(failed.len());
        self.failed = failed[..n].to_vec();
        if !matches!(sys.result, 1 | 2 | 4) {
            self.failed.clear();
        }
        match sys.result {
            0 => SolveStatus::SolvedOk {
                dof: sys.dof as u32,
            },
            1 => SolveStatus::Inconsistent,
            2 => SolveStatus::DidntConverge,
            3 => SolveStatus::TooManyUnknowns,
            4 => SolveStatus::RedundantOk,
            _ => SolveStatus::DidntConverge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Workplane group 1: origin point (params 1,2,3), normal (params 4..8),
    // two 2D points with u/v params 10,11 and 12,13.
    fn system_with_two_points() -> System {
        let mut sys = System::new();
        sys.add_param(1, 0.0);
        sys.add_param(2, 0.0);
        sys.add_param(3, 0.0);
        sys.add_param(4, 1.0);
        sys.add_param(5, 0.0);
        sys.add_param(6, 0.0);
        sys.add_param(7, 0.0);
        sys.add_point_3d(100, 1, 1, 2, 3);
        sys.add_normal_3d(101, 1, 4, 5, 6, 7);
        sys.add_workplane(1, 100, 101);
        sys.add_point_2d(110, 1, 10, 11);
        sys.add_point_2d(120, 1, 12, 13);
        sys.add_param(10, 10.0);
        sys.add_param(11, 20.0);
        sys.add_param(12, 30.0);
        sys.add_param(13, 40.0);
        sys
    }

    #[test]
    fn free_system_solves_okay() {
        let mut sys = system_with_two_points();
        assert!(matches!(sys.solve(1), SolveStatus::SolvedOk { .. }));
        assert_eq!(sys.param_value(10), 10.0);
        assert_eq!(sys.param_value(13), 40.0);
    }

    #[test]
    fn distance_constraint_moves_points() {
        let mut sys = system_with_two_points();
        sys.add_constraint_distance(1000, 1, 110, 120, 10.0);
        assert!(matches!(sys.solve(1), SolveStatus::SolvedOk { .. }));
        let dx = sys.param_value(12) - sys.param_value(10);
        let dy = sys.param_value(13) - sys.param_value(11);
        assert!((dx * dx + dy * dy).sqrt() - 10.0 < 1e-6);
    }

    #[test]
    fn inconsistent_reports_failing_constraints() {
        let mut sys = system_with_two_points();
        sys.add_constraint_distance(1000, 1, 110, 120, 30.0);
        sys.add_constraint_distance(1001, 1, 110, 120, 40.0);
        assert!(matches!(sys.solve(1), SolveStatus::Inconsistent));
        let failed = sys.failed_constraints();
        assert!(!failed.is_empty(), "at least one failing constraint reported");
        assert!(
            failed.iter().all(|h| *h == 1000 || *h == 1001),
            "failed {failed:?}"
        );
    }
}
