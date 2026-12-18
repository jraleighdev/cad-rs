//! Sketch data model: points, entities and constraints on one workplane,
//! solved live through the vendored SolveSpace solver.

use std::collections::BTreeMap;

pub use solver::SolveStatus;

// Reserved ids for the fixed workplane group (group 1).
const ORIGIN_POINT: u32 = 100;
const NORMAL_3D: u32 = 101;
const WORKPLANE: u32 = 1;
const SKETCH_POINT_BASE: u32 = 110;
const SKETCH_ENTITY_BASE: u32 = 200;
const SKETCH_PARAM_BASE: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point2 {
    pub id: u32,
    pub u_param: u32,
    pub v_param: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SketchEntity {
    Line { id: u32, p1: u32, p2: u32 },
    Circle { id: u32, center: u32, radius_param: u32, dist_entity: u32 },
}

impl SketchEntity {
    pub fn id(&self) -> u32 {
        match self {
            SketchEntity::Line { id, .. } | SketchEntity::Circle { id, .. } => *id,
        }
    }

    pub fn references_point(&self, pid: u32) -> bool {
        match self {
            SketchEntity::Line { p1, p2, .. } => *p1 == pid || *p2 == pid,
            SketchEntity::Circle { center, .. } => *center == pid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SketchConstraint {
    Coincident { a: u32, b: u32 },
    Distance { a: u32, b: u32, value: f64 },
    Diameter { circle: u32, value: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchError {
    UnknownPoint,
    UnknownEntity,
    UnknownConstraint,
}

#[derive(Debug)]
pub struct Sketch {
    pub points: Vec<Point2>,
    pub entities: Vec<SketchEntity>,
    pub constraints: Vec<SketchConstraint>,
    pub params: BTreeMap<u32, f64>,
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
        let mut sk = Sketch {
            points: Vec::new(),
            entities: Vec::new(),
            constraints: Vec::new(),
            params: BTreeMap::new(),
            next_point: SKETCH_POINT_BASE,
            next_entity: SKETCH_ENTITY_BASE,
            next_param: SKETCH_PARAM_BASE,
        };
        // Workplane group: origin point (params 1,2,3), identity normal
        // (params 4..8 → qw,qx,qy,qz), workplane entity.
        for (h, v) in [(1, 0.0), (2, 0.0), (3, 0.0), (4, 1.0), (5, 0.0), (6, 0.0), (7, 0.0)] {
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
        match c {
            SketchConstraint::Coincident { a, b } | SketchConstraint::Distance { a, b, .. } => {
                if !(known(self, a) && known(self, b)) {
                    return Err(SketchError::UnknownPoint);
                }
            }
            SketchConstraint::Diameter { circle, .. } => {
                if !self
                    .entities
                    .iter()
                    .any(|e| matches!(e, SketchEntity::Circle { id, .. } if *id == circle))
                {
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
            SketchConstraint::Coincident { .. } => Err(SketchError::UnknownConstraint),
        }
    }

    /// Remove a constraint by index.
    pub fn remove_constraint(&mut self, index: u32) {
        if (index as usize) < self.constraints.len() {
            self.constraints.remove(index as usize);
        }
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

        // Constraints referencing removed points or entities die with them.
        let gone_entities: std::collections::HashSet<u32> = removed_entities.into_iter().collect();
        let gone_points: std::collections::HashSet<u32> = dead_points.iter().copied().collect();
        self.constraints.retain(|c| match *c {
            SketchConstraint::Coincident { a, b } => {
                !(gone_points.contains(&a) || gone_points.contains(&b))
            }
            SketchConstraint::Distance { a, b, .. } => {
                !(gone_points.contains(&a) || gone_points.contains(&b))
            }
            SketchConstraint::Diameter { circle, .. } => !gone_entities.contains(&circle),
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

    /// Convert to solver input, solve, write solved values back.
    pub fn solve(&mut self) -> SolveStatus {
        let mut sys = solver::System::new();
        for (h, v) in &self.params {
            sys.add_param(*h, *v);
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
            }
        }
        for (idx, c) in self.constraints.iter().enumerate() {
            let handle = 1000 + idx as u32;
            match *c {
                SketchConstraint::Coincident { a, b } => {
                    sys.add_constraint_coincident(handle, WORKPLANE, a, b)
                }
                SketchConstraint::Distance { a, b, value } => {
                    sys.add_constraint_distance(handle, WORKPLANE, a, b, value);
                }
                SketchConstraint::Diameter { circle, value } => {
                    sys.add_constraint_diameter(handle, circle, value);
                }
            }
        }

        let status = sys.solve(1);
        // Read solved values back for every param we handed over.
        for h in self.params.keys().copied().collect::<Vec<_>>() {
            self.params.insert(h, sys.param_value(h));
        }
        status
    }
}
