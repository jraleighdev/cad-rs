//! Sketch data model: points, entities and constraints on one workplane,
//! solved live through the vendored SolveSpace solver.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use solver::SolveStatus;

// Reserved ids for the fixed workplane group (group 1).
const ORIGIN_POINT: u32 = 100;
const NORMAL_3D: u32 = 101;
const WORKPLANE: u32 = 1;
const SKETCH_POINT_BASE: u32 = 110;
const SKETCH_ENTITY_BASE: u32 = 200;
const SKETCH_PARAM_BASE: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point2 {
    pub id: u32,
    pub u_param: u32,
    pub v_param: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SketchEntity {
    Line { id: u32, p1: u32, p2: u32 },
    Circle { id: u32, center: u32, radius_param: u32, dist_entity: u32 },
    /// Arc of circle through `start` and `end`, swept CCW around `center`
    /// in plane UV (SolveSpace convention); radius is |start − center|.
    Arc { id: u32, center: u32, start: u32, end: u32 },
}

impl SketchEntity {
    pub fn id(&self) -> u32 {
        match self {
            SketchEntity::Line { id, .. }
            | SketchEntity::Circle { id, .. }
            | SketchEntity::Arc { id, .. } => *id,
        }
    }

    pub fn references_point(&self, pid: u32) -> bool {
        match self {
            SketchEntity::Line { p1, p2, .. } => *p1 == pid || *p2 == pid,
            SketchEntity::Circle { center, .. } => *center == pid,
            SketchEntity::Arc { center, start, end, .. } => {
                *center == pid || *start == pid || *end == pid
            }
        }
    }
}

/// The endpoint shared by two lines, if they touch (for line-line tangency).
fn shared_point_of(a: u32, b: u32, entities: &[SketchEntity]) -> Option<u32> {
    let endpoints = |want: u32| -> Option<(u32, u32)> {
        entities.iter().find_map(|e| match e {
            SketchEntity::Line { id: i, p1, p2 } if *i == want => Some((*p1, *p2)),
            _ => None,
        })
    };
    let (a1, a2) = endpoints(a)?;
    let (b1, b2) = endpoints(b)?;
    if a1 == b1 || a1 == b2 {
        Some(a1)
    } else if a2 == b1 || a2 == b2 {
        Some(a2)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SketchConstraint {
    Coincident { a: u32, b: u32 },
    Distance {
        a: u32,
        b: u32,
        value: f64,
        /// Bound variable name; `None` (or absent in old files) is a
        /// plain fixed dimension. The solver reads `value` only.
        #[serde(default)]
        var: Option<String>,
        /// Signed perpendicular placement of the in-canvas dimension
        /// line, in mm (display-only; 0 = on the measured line).
        #[serde(default)]
        offset: f64,
    },
    Diameter {
        circle: u32,
        value: f64,
        #[serde(default)]
        var: Option<String>,
        /// Placement angle of the in-canvas dimension line, in degrees
        /// CCW from +u in the sketch plane (display-only).
        #[serde(default)]
        angle: f64,
    },
    Horizontal { line: u32 },
    Vertical { line: u32 },
    Parallel { a: u32, b: u32 },
    Perpendicular { a: u32, b: u32 },
    EqualLength { a: u32, b: u32 },
    Angle { a: u32, b: u32, degrees: f64 },
    Tangent { a: u32, b: u32 },
    /// `point` is pinned to the midpoint of `line` (solver-enforced; the
    /// point tracks the line). `point` is never the origin.
    Midpoint { point: u32, line: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchError {
    UnknownPoint,
    UnknownEntity,
    UnknownConstraint,
}

impl std::fmt::Display for SketchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SketchError::UnknownPoint => write!(f, "unknown point"),
            SketchError::UnknownEntity => write!(f, "unknown entity"),
            SketchError::UnknownConstraint => write!(f, "unknown constraint"),
        }
    }
}

/// The three origin planes a sketch can live on. `u`/`v` are the sketch's
/// in-plane coordinates; `normal` is the plane's world-space normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Plane {
    XY,
    YZ,
    XZ,
}

impl Plane {
    /// Sketch (u, v) → world (mm).
    pub fn to_world(&self, u: f64, v: f64) -> [f64; 3] {
        match self {
            Plane::XY => [u, v, 0.0],
            Plane::YZ => [0.0, u, v],
            Plane::XZ => [u, 0.0, v],
        }
    }

    /// World-space unit normal.
    pub fn normal(&self) -> [f64; 3] {
        match self {
            Plane::XY => [0.0, 0.0, 1.0],
            Plane::YZ => [1.0, 0.0, 0.0],
            Plane::XZ => [0.0, -1.0, 0.0],
        }
    }

    /// Basis vectors (world) for u and v.
    pub fn basis(&self) -> ([f64; 3], [f64; 3]) {
        match self {
            Plane::XY => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            Plane::YZ => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            Plane::XZ => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        }
    }

    /// Unit quaternion (qw, qx, qy, qz) whose rotated basis vectors are
    /// exactly this plane's U, V, N — the form libslvs expects for the
    /// workplane's normal entity. Rotation-matrix columns are U, V, N;
    /// Shepperd's method, indices per that convention.
    pub fn quaternion(&self) -> [f64; 4] {
        let (u, v) = self.basis();
        let n = self.normal();
        let (m00, m01, m02) = (u[0], v[0], n[0]);
        let (m10, m11, m12) = (u[1], v[1], n[1]);
        let (m20, m21, m22) = (u[2], v[2], n[2]);
        let trace = m00 + m11 + m22;
        let (qw, qx, qy, qz);
        if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            qw = 0.25 * s;
            qx = (m21 - m12) / s;
            qy = (m02 - m20) / s;
            qz = (m10 - m01) / s;
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            qw = (m21 - m12) / s;
            qx = 0.25 * s;
            qy = (m01 + m10) / s;
            qz = (m02 + m20) / s;
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            qw = (m02 - m20) / s;
            qx = (m01 + m10) / s;
            qy = 0.25 * s;
            qz = (m12 + m21) / s;
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            qw = (m10 - m01) / s;
            qx = (m02 + m20) / s;
            qy = (m12 + m21) / s;
            qz = 0.25 * s;
        }
        [qw, qx, qy, qz]
    }
}

#[derive(Debug)]
pub struct Sketch {
    pub plane: Plane,
    pub points: Vec<Point2>,
    pub entities: Vec<SketchEntity>,
    pub constraints: Vec<SketchConstraint>,
    pub params: BTreeMap<u32, f64>,
    /// Indexes into `constraints` the solver blamed for the last failed
    /// solve; empty after a successful solve.
    pub failed_constraints: Vec<usize>,
    /// Param handles marked dragged for the next solve (drag-to-solve).
    dragged: Vec<u32>,
    /// Entity ids flagged as construction geometry: they solve and
    /// dimension normally but are never part of an extruded profile.
    pub construction: std::collections::BTreeSet<u32>,
    next_point: u32,
    next_entity: u32,
    next_param: u32,
}

// Default must be the anchored workplane sketch, never an empty one —
// a bare Default-derived sketch has no workplane params and the solver
// aborts on missing handles.
impl Default for Sketch {
    fn default() -> Self {
        Self::new()
    }
}

impl Sketch {
    /// A sketch on the XY workplane with its origin anchored.
    pub fn new() -> Self {
        Self::on_plane(Plane::XY)
    }

    /// A sketch on one of the three origin planes.
    pub fn on_plane(plane: Plane) -> Self {
        let mut sk = Sketch {
            plane,
            points: Vec::new(),
            entities: Vec::new(),
            constraints: Vec::new(),
            params: BTreeMap::new(),
            failed_constraints: Vec::new(),
            dragged: Vec::new(),
            construction: std::collections::BTreeSet::new(),
            next_point: SKETCH_POINT_BASE,
            next_entity: SKETCH_ENTITY_BASE,
            next_param: SKETCH_PARAM_BASE,
        };
        // Workplane group: origin point (params 1,2,3, world origin for all
        // planes), normal quaternion (params 4..8) for the plane's basis.
        let [qw, qx, qy, qz] = plane.quaternion();
        for (h, v) in [(1, 0.0), (2, 0.0), (3, 0.0), (4, qw), (5, qx), (6, qy), (7, qz)] {
            sk.params.insert(h, v);
        }
        sk
    }

    pub fn origin_point(&self) -> u32 {
        ORIGIN_POINT
    }

    fn alloc_param(&mut self, val: f64) -> u32 {
        let h = self.next_param;
        self.next_param += 1;
        self.params.insert(h, val);
        h
    }

    /// Add a free point at (u, v); returns its point id.
    pub fn add_point(&mut self, u: f64, v: f64) -> u32 {
        let id = self.next_point;
        self.next_point += 1;
        let up = self.alloc_param(u);
        let vp = self.alloc_param(v);
        self.points.push(Point2 {
            id,
            u_param: up,
            v_param: vp,
        });
        id
    }

    fn point(&self, id: u32) -> Option<&Point2> {
        self.points.iter().find(|p| p.id == id)
    }

    /// Add a line through two existing points; returns its entity id.
    pub fn add_line(&mut self, p1: u32, p2: u32) -> u32 {
        let id = self.next_entity;
        self.next_entity += 1;
        self.entities.push(SketchEntity::Line { id, p1, p2 });
        id
    }

    /// Arc through `start` and `end`, CCW around `center` in plane UV.
    /// The radius is implicit: |start − center| (solver convention).
    pub fn add_arc(&mut self, center: u32, start: u32, end: u32) -> u32 {
        let id = self.next_entity;
        self.next_entity += 1;
        self.entities.push(SketchEntity::Arc { id, center, start, end });
        id
    }

    /// Add a circle centered at an existing point with a free radius;
    /// returns its entity id.
    pub fn add_circle(&mut self, center: u32, radius: f64) -> u32 {
        let dist_entity = self.next_entity;
        self.next_entity += 1;
        let id = self.next_entity;
        self.next_entity += 1;
        let rp = self.alloc_param(radius);
        self.entities.push(SketchEntity::Circle {
            id,
            center,
            radius_param: rp,
            dist_entity,
        });
        id
    }

    /// Add a constraint; returns its index for `set_dimension`.
    pub fn add_constraint(&mut self, c: SketchConstraint) -> Result<u32, SketchError> {
        let known = |sk: &Self, p: u32| sk.point(p).is_some() || p == ORIGIN_POINT;
        let known_line = |sk: &Self, e: u32| {
            sk.entities
                .iter()
                .any(|ent| matches!(ent, SketchEntity::Line { id, .. } if *id == e))
        };
        match c {
            SketchConstraint::Coincident { a, b } | SketchConstraint::Distance { a, b, .. } => {
                if !(known(self, a) && known(self, b)) {
                    return Err(SketchError::UnknownPoint);
                }
            }
            SketchConstraint::Diameter { circle, .. } => {
                // Works on circles and arcs alike: the solver derives an
                // arc's radius from |start − center|.
                if !self
                    .entities
                    .iter()
                    .any(|e| matches!(e, SketchEntity::Circle { id, .. } | SketchEntity::Arc { id, .. } if *id == circle))
                {
                    return Err(SketchError::UnknownEntity);
                }
            }
            SketchConstraint::Horizontal { line } | SketchConstraint::Vertical { line } => {
                if !known_line(self, line) {
                    return Err(SketchError::UnknownEntity);
                }
            }
            SketchConstraint::Parallel { a, b }
            | SketchConstraint::Perpendicular { a, b }
            | SketchConstraint::EqualLength { a, b }
            | SketchConstraint::Angle { a, b, .. }
            | SketchConstraint::Tangent { a, b } => {
                if !(known_line(self, a) && known_line(self, b)) {
                    return Err(SketchError::UnknownEntity);
                }
            }
            SketchConstraint::Midpoint { point, line } => {
                // The origin is refused as the point — a 3-D anchor is
                // not a placeable sketch point.
                if point == ORIGIN_POINT || !known(self, point) {
                    return Err(SketchError::UnknownPoint);
                }
                if !known_line(self, line) {
                    return Err(SketchError::UnknownEntity);
                }
            }
        }
        self.constraints.push(c);
        Ok((self.constraints.len() - 1) as u32)
    }

    /// Update a dimensioned constraint's value by index.
    pub fn set_dimension(&mut self, index: u32, value: f64) -> Result<(), SketchError> {
        let c = self
            .constraints
            .get_mut(index as usize)
            .ok_or(SketchError::UnknownConstraint)?;
        match c {
            SketchConstraint::Distance { value: v, .. } | SketchConstraint::Diameter { value: v, .. } => {
                *v = value;
                Ok(())
            }
            SketchConstraint::Angle { degrees: v, .. } => {
                *v = value;
                Ok(())
            }
            // Not dimensionable: coincidence, orientation constraints, etc.
            _ => Err(SketchError::UnknownConstraint),
        }
    }

    /// Bind or unbind a dimension's variable tag by index. The embedded
    /// value is untouched — the caller decides it.
    pub fn bind_dimension(&mut self, index: u32, var: Option<String>) -> Result<(), SketchError> {
        let c = self
            .constraints
            .get_mut(index as usize)
            .ok_or(SketchError::UnknownConstraint)?;
        match c {
            SketchConstraint::Distance { var: v, .. } | SketchConstraint::Diameter { var: v, .. } => {
                *v = var;
                Ok(())
            }
            _ => Err(SketchError::UnknownConstraint),
        }
    }

    /// The variable name a dimensioned constraint is bound to, if any.
    pub fn dimension_var(&self, index: u32) -> Option<&str> {
        let c = self.constraints.get(index as usize)?;
        match c {
            SketchConstraint::Distance { var, .. } | SketchConstraint::Diameter { var, .. } => {
                var.as_deref()
            }
            _ => None,
        }
    }

    /// Set a dimension's in-canvas placement offset by index. Display
    /// only — the value is untouched.
    pub fn set_dimension_offset(
        &mut self,
        index: u32,
        offset: f64,
    ) -> Result<(), SketchError> {
        let c = self
            .constraints
            .get_mut(index as usize)
            .ok_or(SketchError::UnknownConstraint)?;
        match c {
            SketchConstraint::Distance { offset: o, .. } => {
                *o = offset;
                Ok(())
            }
            _ => Err(SketchError::UnknownConstraint),
        }
    }

    /// Set a Diameter dimension's placement angle by index, in degrees
    /// CCW from +u. Display only — the value is untouched.
    pub fn set_dimension_angle(
        &mut self,
        index: u32,
        angle: f64,
    ) -> Result<(), SketchError> {
        let c = self
            .constraints
            .get_mut(index as usize)
            .ok_or(SketchError::UnknownConstraint)?;
        match c {
            SketchConstraint::Diameter { angle: a, .. } => {
                *a = angle;
                Ok(())
            }
            _ => Err(SketchError::UnknownConstraint),
        }
    }

    /// Remove a constraint by index.
    pub fn remove_constraint(&mut self, index: u32) {
        if (index as usize) < self.constraints.len() {
            self.constraints.remove(index as usize);
        }
    }

    /// Flag or unflag an entity as construction geometry (insert or
    /// remove; the caller passes a real entity id).
    pub fn toggle_construction(&mut self, entity_id: u32) {
        if !self.construction.remove(&entity_id) {
            self.construction.insert(entity_id);
        }
    }

    pub fn is_construction(&self, entity_id: u32) -> bool {
        self.construction.contains(&entity_id)
    }

    /// Remove an entity (or a bare point) plus everything that only existed
    /// to support it: dependent entities, referenced points, and constraints
    /// referencing removed geometry.
    ///
    /// Semantics: deleting an entity takes its referenced points with it;
    /// deleting a point takes entities through it, but their other endpoints
    /// survive (they may be independently drawn points).
    pub fn remove_entity(&mut self, id: u32) {
        let mut dead_points: Vec<u32> = Vec::new();
        let mut removed_entities: Vec<u32> = Vec::new();
        self.collect_removal(id, true, &mut dead_points, &mut removed_entities);

        // A line's midpoint points are derived geometry: they die with it,
        // cascading entities through them like a point delete does — to
        // fixpoint, since a cascaded line may itself carry midpoint points.
        loop {
            let mut newly: Vec<u32> = Vec::new();
            for lid in &removed_entities {
                if self
                    .entities
                    .iter()
                    .any(|e| matches!(e, SketchEntity::Line { id, .. } if *id == *lid))
                {
                    for c in &self.constraints {
                        if let SketchConstraint::Midpoint { point, line } = *c
                            && line == *lid
                            && !dead_points.contains(&point)
                            && !newly.contains(&point)
                        {
                            newly.push(point);
                        }
                    }
                }
            }
            if newly.is_empty() {
                break;
            }
            for p in newly {
                // Dependent entities die without sweeping their other
                // endpoints (point-delete semantics).
                self.collect_removal(p, false, &mut dead_points, &mut removed_entities);
            }
        }

        self.entities.retain(|e| !removed_entities.contains(&e.id()));

        // A candidate point stays if a surviving entity still references it,
        // and the workplane origin is never deletable.
        dead_points.retain(|pid| {
            *pid != ORIGIN_POINT
                && self
                    .entities
                    .iter()
                    .all(|e| !e.references_point(*pid))
        });
        for pid in &dead_points {
            self.points.retain(|p| p.id != *pid);
        }

        let gone_entities: std::collections::HashSet<u32> = removed_entities.into_iter().collect();
        self.drop_constraints_referencing(&gone_entities, &dead_points.iter().copied().collect());
    }

    /// Drop constraints whose referenced points or entities no longer exist.
    /// Used by removal and by any manual truncation of sketch contents.
    pub fn drop_constraints_referencing(
        &mut self,
        gone_entities: &std::collections::HashSet<u32>,
        gone_points: &std::collections::HashSet<u32>,
    ) {
        // The construction set holds entity ids — prune it alongside the
        // constraints so every removal path (delete, Esc truncation) keeps
        // it honest.
        self.construction.retain(|id| !gone_entities.contains(id));
        self.constraints.retain(|c| match *c {
            SketchConstraint::Coincident { a, b } => {
                !(gone_points.contains(&a) || gone_points.contains(&b))
            }
            SketchConstraint::Distance { a, b, .. } => {
                !(gone_points.contains(&a) || gone_points.contains(&b))
            }
            SketchConstraint::Diameter { circle, .. } => !gone_entities.contains(&circle),
            SketchConstraint::Horizontal { line } | SketchConstraint::Vertical { line } => {
                !gone_entities.contains(&line)
            }
            SketchConstraint::Parallel { a, b }
            | SketchConstraint::Perpendicular { a, b }
            | SketchConstraint::EqualLength { a, b }
            | SketchConstraint::Angle { a, b, .. }
            | SketchConstraint::Tangent { a, b } => {
                !(gone_entities.contains(&a) || gone_entities.contains(&b))
            }
            SketchConstraint::Midpoint { point, line } => {
                !(gone_points.contains(&point) || gone_entities.contains(&line))
            }
        });
    }

    /// Walk what dies when `id` is removed. `sweep_endpoints` is true when
    /// `id` is an entity being deleted directly (its points die with it) and
    /// false for entities removed only because they pass through a deleted
    /// point (their other endpoints are independent).
    fn collect_removal(
        &self,
        id: u32,
        sweep_endpoints: bool,
        dead_points: &mut Vec<u32>,
        removed_entities: &mut Vec<u32>,
    ) {
        if let Some(e) = self.entities.iter().find(|e| e.id() == id) {
            removed_entities.push(id);
            if sweep_endpoints {
                match *e {
                    SketchEntity::Line { p1, p2, .. } => {
                        dead_points.push(p1);
                        dead_points.push(p2);
                    }
                    SketchEntity::Circle { center, .. } => dead_points.push(center),
                    SketchEntity::Arc { center, start, end, .. } => {
                        dead_points.push(center);
                        dead_points.push(start);
                        dead_points.push(end);
                    }
                }
            }
            return;
        }
        // A bare point: dependent entities go too, without sweeping their
        // other endpoints.
        dead_points.push(id);
        let dependent: Vec<u32> = self
            .entities
            .iter()
            .filter(|e| e.references_point(id))
            .map(|e| e.id())
            .collect();
        for dep in dependent {
            self.collect_removal(dep, false, dead_points, removed_entities);
        }
    }

    /// Solved (u, v) of a point.
    pub fn point_pos(&self, id: u32) -> (f64, f64) {
        if id == ORIGIN_POINT {
            return (self.params[&1], self.params[&2]);
        }
        let p = self.point(id).expect("known point id");
        (
            self.params[&p.u_param],
            self.params[&p.v_param],
        )
    }

    /// Solved (center, radius) of a circle.
    pub fn circle_center_radius(&self, id: u32) -> ((f64, f64), f64) {
        let e = self
            .entities
            .iter()
            .find(|e| matches!(e, SketchEntity::Circle { id: i, .. } if *i == id))
            .expect("known circle id");
        if let SketchEntity::Circle {
            center, radius_param, ..
        } = e
        {
            (self.point_pos(*center), self.params[radius_param])
        } else {
            unreachable!()
        }
    }

    /// The three defining points of an arc: (center, start, end).
    pub fn arc_points(&self, id: u32) -> ((f64, f64), (f64, f64), (f64, f64)) {
        let e = self
            .entities
            .iter()
            .find(|e| matches!(e, SketchEntity::Arc { id: i, .. } if *i == id))
            .expect("known arc id");
        let SketchEntity::Arc { center, start, end, .. } = e else {
            unreachable!()
        };
        (
            self.point_pos(*center),
            self.point_pos(*start),
            self.point_pos(*end),
        )
    }

    /// Move a point to (u, v) without solving (drag start).
    pub fn set_point_pos(&mut self, id: u32, u: f64, v: f64) {
        if let Some(p) = self.points.iter().find(|p| p.id == id) {
            self.params.insert(p.u_param, u);
            self.params.insert(p.v_param, v);
        }
    }

    /// Solve with the given params marked dragged: the solver favors them,
    /// following the cursor while other constraints hold.
    pub fn solve_dragged(&mut self, dragged: &[u32]) -> SolveStatus {
        self.dragged = dragged.to_vec();
        let status = self.solve();
        self.dragged.clear();
        status
    }

    /// Convert to solver input, solve, write solved values back.
    pub fn solve(&mut self) -> SolveStatus {
        let mut sys = solver::System::new();
        for (h, v) in &self.params {
            sys.add_param(*h, *v);
        }
        for d in &self.dragged {
            sys.mark_dragged(*d);
        }
        sys.add_point_3d(ORIGIN_POINT, 1, 1, 2, 3);
        sys.add_normal_3d(NORMAL_3D, 1, 4, 5, 6, 7);
        sys.add_workplane(WORKPLANE, ORIGIN_POINT, NORMAL_3D);
        for p in &self.points {
            sys.add_point_2d(p.id, WORKPLANE, p.u_param, p.v_param);
        }
        for e in &self.entities {
            match *e {
                SketchEntity::Line { id, p1, p2 } => sys.add_line_segment(id, WORKPLANE, p1, p2),
                SketchEntity::Circle {
                    id,
                    center,
                    radius_param,
                    dist_entity,
                } => {
                    sys.add_distance_entity(dist_entity, WORKPLANE, radius_param);
                    sys.add_circle(id, WORKPLANE, center, NORMAL_3D, dist_entity, radius_param);
                }
                SketchEntity::Arc { id, center, start, end } => {
                    sys.add_arc(id, WORKPLANE, NORMAL_3D, center, start, end);
                }
            }
        }
        for (idx, c) in self.constraints.iter().enumerate() {
            let handle = 1000 + idx as u32;
            match *c {                SketchConstraint::Coincident { a, b } => {
                    sys.add_constraint_coincident(handle, WORKPLANE, a, b)
                }
                SketchConstraint::Distance { a, b, value, .. } => {
                    sys.add_constraint_distance(handle, WORKPLANE, a, b, value);
                }
                SketchConstraint::Diameter { circle, value, .. } => {
                    sys.add_constraint_diameter(handle, circle, value);
                }
                SketchConstraint::Horizontal { line } => {
                    sys.add_constraint_horizontal(handle, WORKPLANE, line);
                }
                SketchConstraint::Vertical { line } => {
                    sys.add_constraint_vertical(handle, WORKPLANE, line);
                }
                SketchConstraint::Parallel { a, b } => {
                    sys.add_constraint_parallel(handle, WORKPLANE, a, b);
                }
                SketchConstraint::Perpendicular { a, b } => {
                    sys.add_constraint_perpendicular(handle, WORKPLANE, a, b);
                }
                SketchConstraint::EqualLength { a, b } => {
                    sys.add_constraint_equal_length(handle, WORKPLANE, a, b);
                }
                SketchConstraint::Angle { a, b, degrees } => {
                    sys.add_constraint_angle(handle, WORKPLANE, a, b, degrees);
                }
                SketchConstraint::Tangent { a, b } => {
                    // Lines must share an endpoint for line-line tangency;
                    // a sketch missing it can't express the constraint.
                    if let Some(shared) = shared_point_of(a, b, &self.entities) {
                        sys.add_constraint_tangent_lines(handle, WORKPLANE, a, b, shared);
                    }
                }
                SketchConstraint::Midpoint { point, line } => {
                    sys.add_constraint_at_midpoint(handle, WORKPLANE, point, line);
                }
            }
        }

        let status = sys.solve(1);
        // Write back only on success: a failed solve must not deform the
        // sketch — the pre-solve state stands and the failure is reported
        // (defense against partial solver writes on no-convergence).
        if matches!(
            status,
            SolveStatus::SolvedOk { .. } | SolveStatus::RedundantOk
        ) {
            for h in self.params.keys().copied().collect::<Vec<_>>() {
                self.params.insert(h, sys.param_value(h));
            }
        }
        // Solver handles are 1000 + constraint index.
        self.failed_constraints = sys
            .failed_constraints()
            .iter()
            .map(|h| (*h - 1000) as usize)
            .filter(|i| *i < self.constraints.len())
            .collect();
        status
    }
}

/// The serializable mirror of a [`Sketch`]: everything that lives on disk.
/// `failed_constraints` and `dragged` are runtime-only and never serialized.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchData {
    pub plane: Plane,
    pub points: Vec<Point2>,
    pub entities: Vec<SketchEntity>,
    pub constraints: Vec<SketchConstraint>,
    pub params: BTreeMap<u32, f64>,
    /// Construction-geometry entity ids; absent in pre-construction files.
    #[serde(default)]
    pub construction: std::collections::BTreeSet<u32>,
}

impl SketchData {
    /// Boundary check for a loaded sketch: every reference must resolve.
    /// Pure — checks only, no repair, first problem wins. Workplane group
    /// params (1-7) are merged in at conversion time and may be absent on
    /// disk; the origin point (a legal Coincident/Distance reference, but
    /// never a Midpoint point) is not serialized in `points`.
    pub fn validate(&self) -> Result<(), String> {
        const WORKPLANE_PARAMS: std::ops::RangeInclusive<u32> = 1..=7;
        let known_param = |h: u32| self.params.contains_key(&h) || WORKPLANE_PARAMS.contains(&h);
        let point_ids: std::collections::HashSet<u32> =
            self.points.iter().map(|p| p.id).collect();
        let entity_ids: std::collections::HashSet<u32> =
            self.entities.iter().map(|e| e.id()).collect();
        let known_point = |id: u32| point_ids.contains(&id) || id == ORIGIN_POINT;

        // Ids must be unique.
        let mut seen: std::collections::HashSet<u32> = Default::default();
        for p in &self.points {
            if !seen.insert(p.id) {
                return Err(format!("duplicate point id {}", p.id));
            }
        }
        let mut seen: std::collections::HashSet<u32> = Default::default();
        for e in &self.entities {
            if !seen.insert(e.id()) {
                return Err(format!("duplicate entity id {}", e.id()));
            }
        }

        for p in &self.points {
            for (h, kind) in [(p.u_param, "u"), (p.v_param, "v")] {
                if !known_param(h) {
                    return Err(format!("point {} references missing {kind} param {h}", p.id));
                }
            }
        }

        for e in &self.entities {
            let id = e.id();
            let fail = |kind: &str, v: u32| -> Result<(), String> {
                Err(format!("entity {id} references missing {kind} {v}"))
            };
            match *e {
                SketchEntity::Line { p1, p2, .. } => {
                    for pt in [p1, p2] {
                        if !known_point(pt) {
                            fail("point", pt)?;
                        }
                    }
                }
                SketchEntity::Circle { center, radius_param, dist_entity, .. } => {
                    if !known_point(center) {
                        fail("point", center)?;
                    }
                    for h in [radius_param, dist_entity] {
                        if !known_param(h) {
                            fail("param", h)?;
                        }
                    }
                }
                SketchEntity::Arc { center, start, end, .. } => {
                    for pt in [center, start, end] {
                        if !known_point(pt) {
                            fail("point", pt)?;
                        }
                    }
                }
            }
        }

        let is_line = |v: u32| {
            self.entities
                .iter()
                .any(|e| matches!(e, SketchEntity::Line { id, .. } if *id == v))
        };
        let is_round = |v: u32| {
            self.entities.iter().any(|e| {
                matches!(e, SketchEntity::Circle { id, .. } | SketchEntity::Arc { id, .. } if *id == v)
            })
        };
        for (i, c) in self.constraints.iter().enumerate() {
            let fail = |kind: &str, v: u32| -> Result<(), String> {
                Err(format!("constraint {i} references missing {kind} {v}"))
            };
            match *c {
                SketchConstraint::Coincident { a, b }
                | SketchConstraint::Distance { a, b, .. } => {
                    for pt in [a, b] {
                        if !known_point(pt) {
                            fail("point", pt)?;
                        }
                    }
                }
                SketchConstraint::Diameter { circle, .. } => {
                    // Same type bar as add_constraint: a circle or an arc.
                    if !is_round(circle) {
                        fail("entity", circle)?;
                    }
                }
                SketchConstraint::Horizontal { line } | SketchConstraint::Vertical { line } => {
                    if !is_line(line) {
                        fail("entity", line)?;
                    }
                }
                SketchConstraint::Parallel { a, b }
                | SketchConstraint::Perpendicular { a, b }
                | SketchConstraint::EqualLength { a, b }
                | SketchConstraint::Angle { a, b, .. }
                | SketchConstraint::Tangent { a, b } => {
                    for e in [a, b] {
                        if !is_line(e) {
                            fail("entity", e)?;
                        }
                    }
                }
                SketchConstraint::Midpoint { point, line } => {
                    // The origin is never a placeable midpoint point.
                    if point == ORIGIN_POINT || !known_point(point) {
                        return Err(format!(
                            "constraint {i} cannot use the origin as a midpoint point"
                        ));
                    }
                    if !is_line(line) {
                        fail("entity", line)?;
                    }
                }
            }
        }

        for id in &self.construction {
            if !entity_ids.contains(id) {
                return Err(format!("construction references missing entity {id}"));
            }
        }

        for (h, v) in &self.params {
            if !v.is_finite() {
                return Err(format!("param {h} is not finite"));
            }
        }

        Ok(())
    }
}

impl From<&Sketch> for SketchData {
    fn from(sk: &Sketch) -> Self {
        SketchData {
            plane: sk.plane,
            points: sk.points.clone(),
            entities: sk.entities.clone(),
            constraints: sk.constraints.clone(),
            params: sk.params.clone(),
            construction: sk.construction.clone(),
        }
    }
}

/// Counter for one id series: one above the max loaded id, or the series
/// base when nothing was loaded.
fn next_id_after(loaded: impl Iterator<Item = u32>, base: u32) -> u32 {
    loaded.max().map_or(base, |m| m + 1)
}

impl From<SketchData> for Sketch {
    fn from(data: SketchData) -> Self {
        let next_point = next_id_after(data.points.iter().map(|p| p.id), SKETCH_POINT_BASE);
        let next_entity = next_id_after(data.entities.iter().map(|e| e.id()), SKETCH_ENTITY_BASE);
        let next_param = next_id_after(data.params.keys().copied(), SKETCH_PARAM_BASE);
        let mut sk = Sketch::on_plane(data.plane);
        sk.points = data.points;
        sk.entities = data.entities;
        sk.constraints = data.constraints;
        // Merge, don't overwrite: the freshly built sketch already holds
        // the workplane group (params 1-7), which a hand-trimmed file may
        // lack — solving without them aborts inside the C solver.
        sk.params.extend(data.params);
        sk.construction = data.construction;
        sk.next_point = next_point;
        sk.next_entity = next_entity;
        sk.next_param = next_param;
        sk
    }
}

impl Serialize for Sketch {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SketchData::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Sketch {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let data = SketchData::deserialize(deserializer)?;
        Ok(Sketch::from(data))
    }
}
