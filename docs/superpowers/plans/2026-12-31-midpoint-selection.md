# Sketch Midpoint Selection Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** While drawing, a line's midpoint is a snap candidate: hovering near it shows a small triangle marker, and clicking places the new point there under a solver-enforced `SketchConstraint::Midpoint { point, line }` that tracks the line forever after.

**Architecture:** Virtual midpoint + native constraint (the spec's chosen approach): the midpoint is computed from geometry, never stored; the new constraint maps to the vendored solver's `SLVS_C_AT_MIDPOINT` (100018). App-side, a midpoint candidate joins the drawing-time snap contest only (`add_point_snapped`); the dimension tool and point-grabbing keep their point-only snap, and select mode never sees midpoints.

**Tech Stack:** Rust workspace (`crates/model`, `crates/solver`, `crates/app`), vendored libslvs, serde JSON part files, wgpu LineList overlay, egui/kittest tests.

**Spec:** `docs/superpowers/specs/2026-12-22-sketch-midpoint-selection-design.md` (approved 2026-12-31 in the Inbox)

## Global Constraints

- The 8 mm snap/hover radius used everywhere (`nearby_point`, `hover_target`, polygon CLOSE) applies to midpoints.
- Every exhaustive `match` over `SketchConstraint` gains a `Midpoint` arm: validation, constraint-drop bookkeeping, solve mapping, UI label. `set_dimension` needs none (its `_` fallback already refuses non-dimensions).
- Old part files unaffected: the new enum variant is additive; nothing serde-defaulted.
- Select mode unchanged: midpoints never appear in `hover_target`/selection; no new `Selection` variant.

## Review Focus

Failure modes the spec implies that no task's main flow exercises:

1. **Cascade through the midpoint point** — second line drawn through the midpoint-constrained point; deleting the constrained line kills point AND constraint AND the second line (its other endpoints survive), consistent with today's point-delete semantics. *(Pinned: Task 1, `delete_line_cascades_through_midpoint_point`.)*
2. **Origin as the midpoint point is refused** — the origin is a 3-D anchor point, not a placeable sketch point; `Midpoint { point: ORIGIN_POINT, .. }` is rejected at `add_constraint` rather than handed to the solver. *(Pinned: Task 1, `midpoint_refuses_origin_point`.)*
3. **Dimension tool and point-grabbing never snap midpoints** — clicks within 8 mm of a midpoint in the dimension tool resolve to real points only. *(Pinned: Task 3, `dimension_snap_stays_point_only`.)*
4. **Marker visibility rule** — triangle renders only when a point-placing tool is armed AND the midpoint would win the snap; nothing when the cursor is far, in select mode, or when a real point is nearer. *(Pinned: Task 3, `midpoint_marker_visibility`.)*
5. **Midpoint conflicting with another constraint** reports Inconsistent with the failed-solve guard intact (sketch keeps its shape). *(Pinned: Task 2, `midpoint_conflict_reports_inconsistent`.)*

---

### Task 1: Model — Midpoint variant, validation, deletion cascade

**Files:**
- Modify: `crates/model/src/sketch.rs`
- Create: `crates/model/tests/midpoint.rs`

**Interfaces:**
- Consumes: existing `add_constraint` validation closures (`known`, `known_line`), `remove_entity`/`collect_removal`/`drop_constraints_referencing`.
- Produces (Tasks 2–3 depend on these):
  - `SketchConstraint::Midpoint { point: u32, line: u32 }` (serde externally tagged like the other variants)
  - Deletion semantics: removing a line removes every point constrained by a `Midpoint` on that line (which cascades entities through them, as point deletion does today).

- [ ] **Step 1: Write the failing tests** in `crates/model/tests/midpoint.rs`

```rust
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
    assert!(sk.point(p).is_some());
    sk.remove_entity(line);
    assert!(
        !sk.constraints
            .iter()
            .any(|c| matches!(c, SketchConstraint::Midpoint { .. })),
        "constraint dropped with the line"
    );
    assert!(sk.point(p).is_none(), "derived midpoint point dies with the line");
    // Endpoints are swept as today.
    assert!(sk.point(a).is_none() && sk.point(b).is_none());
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
    assert!(sk.point(p).is_none(), "midpoint point cascades");
    assert!(
        sk.constraints
            .iter()
            .all(|c| !matches!(c, SketchConstraint::Midpoint { .. })),
        "midpoint constraint gone"
    );
    // The hanging second line died through p; its other endpoint survives.
    assert!(sk.point(a).is_none());
    assert!(sk.point(q).is_some());
    assert_eq!(sk.entities.len(), 0);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model --test midpoint`
Expected: FAIL — `no variant 'Midpoint'` (compile errors are the RED here)

- [ ] **Step 3: Implement in `crates/model/src/sketch.rs`**

- Variant on `SketchConstraint`:
```rust
/// `point` is pinned to the midpoint of `line` (solver-enforced; the
/// point tracks the line). `point` is never the origin.
Midpoint { point: u32, line: u32 },
```
- `add_constraint` validation arm:
```rust
SketchConstraint::Midpoint { point, line } => {
    // The origin is refused as the point — a 3-D anchor is not a
    // placeable sketch point.
    if point == ORIGIN_POINT || !known(self, point) {
        return Err(SketchError::UnknownPoint);
    }
    if !known_line(self, line) {
        return Err(SketchError::UnknownEntity);
    }
}
```
- `crates/model/src/sketch.rs`, validation arm (the parenthetical about error brevity is superseded — the two checks report their own errors)
- Deletion cascade in `remove_entity`, after `collect_removal` fills `removed_entities` and before the dead-point filter:
```rust
// A line's midpoint points are derived geometry: they die with it
// (and cascade entities through them) like swept endpoints do.
for lid in &removed_entities {
    if self.entities.iter().any(|e| matches!(e, SketchEntity::Line { id, .. } if *id == *lid)) {
        for c in &self.constraints {
            if let SketchConstraint::Midpoint { point, line } = *c {
                if line == *lid {
                    dead_points.push(point);
                }
            }
        }
    }
}
```
- `drop_constraints_referencing` gains the arm (the Midpoint references a point AND a line):
```rust
SketchConstraint::Midpoint { point, line } => {
    !(gone_points.contains(&point) || gone_entities.contains(&line))
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p model`
Expected: PASS (midpoint tests + existing suite)

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/sketch.rs crates/model/tests/midpoint.rs
git commit -m "model: Midpoint constraint with validation and line-deletion cascade"
```

---

### Task 2: Solver — AT_MIDPOINT mapping + tracking

**Files:**
- Modify: `crates/solver/src/lib.rs`, `crates/model/src/sketch.rs` (solve match only)
- Test: `crates/model/tests/midpoint.rs` (append)

**Interfaces:**
- Consumes: `SketchConstraint::Midpoint { point, line }` (Task 1); the `System::add_constraint_*` wrapper pattern.
- Produces: `System::add_constraint_at_midpoint(&mut self, h: u32, workplane: u32, point: u32, line: u32)`.

- [ ] **Step 1: Write the failing tests** (append to `crates/model/tests/midpoint.rs`)

```rust
use model::SolveStatus;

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

#[test]
fn midpoint_tracks_line_endpoints() {
    let (mut sk, a, _b, p) = line_and_constrained_point();
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    sk.set_point_pos(a, 10.0, 0.0); // drag an endpoint
    assert!(matches!(sk.solve(), SolveStatus::SolvedOk { .. }));
    let (x, y) = sk.point_pos(p);
    // Line is now (10,0)-(50,0); midpoint (30,0).
    assert!((x - 30.0).abs() < 1e-6 && y.abs() < 1e-6, "tracked to ({x},{y})");
}

#[test]
fn midpoint_conflict_reports_inconsistent() {
    let (mut sk, _a, _b, p) = line_and_constrained_point();
    // Origin-to-p distance 70 conflicts with p pinned at (25,0) —
    // unsatisfiable, and the sketch keeps its shape (failed-solve
    // write-back guard).
    let origin = sk.origin_point();
    sk.add_constraint(SketchConstraint::Distance { a: origin, b: p, value: 70.0, var: None, offset: 0.0 })
        .unwrap();
    let before = sk.point_pos(p);
    let status = sk.solve();
    assert!(
        !matches!(status, SolveStatus::SolvedOk { .. } | SolveStatus::RedundantOk),
        "conflicting midpoint must not solve (got {status:?})"
    );
    assert_eq!(sk.point_pos(p), before, "no deformation on failure");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model --test midpoint`
Expected: FAIL — `no method 'add_constraint_at_midpoint'` / solve reports the constraint as unsatisfied (point not tracked)

- [ ] **Step 3: Implement**

- `crates/solver/src/lib.rs`, with the other constants:
```rust
const C_AT_MIDPOINT: i32 = 100018;
```
and beside the other `add_constraint_*` wrappers:
```rust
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
```
- `crates/model/src/sketch.rs` solve match arm:
```rust
SketchConstraint::Midpoint { point, line } => {
    sys.add_constraint_at_midpoint(handle, WORKPLANE, point, line);
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p model && cargo test -p solver`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/solver/src/lib.rs crates/model/src/sketch.rs crates/model/tests/midpoint.rs
git commit -m "solver: map Midpoint constraint to SLVS_C_AT_MIDPOINT"
```

---

### Task 3: App — midpoint snap, marker, constraint label

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `SketchConstraint::Midpoint { point, line }` (Task 1); `nearby_point`, `add_point_snapped`, `hover_target`, `push_plane_*` helpers.
- Produces:
  - `ViewApp::midpoint_snap_at(&self, pos: (f64, f64)) -> Option<u32>` — the line id whose midpoint would WIN the snap at `pos` (within 8 mm and no nearer real point), or None.
  - `ViewApp::push_plane_triangle(dest: &mut Vec<[f32; 3]>, plane: &model::Plane, center: (f64, f64), size: f64)` — 3 outlined strokes.

- [ ] **Step 1: Write the failing tests** (in `mod tests` in `crates/app/src/main.rs`)

```rust
#[test]
fn drawing_snaps_to_line_midpoint() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    let p = app.add_point_snapped((25.0, 1.0), &[]);
    let (x, y) = app.sketch.point_pos(p);
    assert!((x - 25.0).abs() < 1e-9 && y.abs() < 1e-9, "placed at the midpoint");
    assert!(app.sketch.constraints.iter().any(
        |c| matches!(c, model::SketchConstraint::Midpoint { point, l } if *point == p && *l == line)
    ));
}

#[test]
fn real_point_beats_midpoint() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    app.sketch.add_line(a, b);
    let r = app.sketch.add_point(25.0, 0.0); // a real point ON the midpoint
    let p = app.add_point_snapped((25.0, 0.5), &[]);
    assert!(app.sketch.constraints.iter().any(
        |c| matches!(c, model::SketchConstraint::Coincident { a: x, b: y }
            if (*x == p && *y == r) || (*x == r && *y == p))
    ));
    assert!(
        !app.sketch
            .constraints
            .iter()
            .any(|c| matches!(c, model::SketchConstraint::Midpoint { .. }))
    );
}

#[test]
fn midpoint_snap_visibility() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    assert_eq!(app.midpoint_snap_at((25.0, 1.0)), Some(line), "within 8 mm of the midpoint");
    assert_eq!(app.midpoint_snap_at((25.0, 20.0)), None, "too far");
    // A real point nearer than the midpoint hides the candidate.
    let r = app.sketch.add_point(24.0, 0.0);
    assert_eq!(app.midpoint_snap_at((25.0, 0.5)), None, "real point wins");
    let _ = r;
}

#[test]
fn midpoint_marker_visibility() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let _ = app.sketch.add_line(a, b);
    // Marker only while a point-placing tool is armed.
    app.arm_tool(Tool::Line);
    let marker = app.midpoint_marker((25.0, 1.0));
    assert!(marker.is_some(), "marker while drawing");
    app.arm_tool(Tool::None);
    assert!(app.midpoint_marker((25.0, 1.0)).is_none(), "no marker in select mode");
}

#[test]
fn dimension_snap_stays_point_only() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let _ = app.sketch.add_line(a, b);
    // A dimension click near the midpoint resolves to a real point or
    // nothing — never a phantom midpoint.
    assert_eq!(app.nearby_point((25.0, 1.0), &[]), None);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app drawing_snaps_to_line_midpoint midpoint_snap_visibility midpoint_marker_visibility dimension_snap_stays_point_only real_point_beats_midpoint` (one filter per run; cargo takes a single filter)
Expected: FAIL — `no method 'midpoint_snap_at'`, snap places at (25, 1) with no constraint

- [ ] **Step 3: Implement in `crates/app/src/main.rs`**

- Snap resolution (near `nearby_point`):
```rust
/// The line whose midpoint would WIN the snap at `pos` (within the
/// 8 mm radius and no nearer real point), or None. Drawing-time only;
/// the dimension tool and point grabs never see this.
fn midpoint_snap_at(&self, pos: (f64, f64)) -> Option<u32> {
    const SNAP: f64 = 8.0;
    let mut best: Option<(f64, u32)> = None;
    for e in &self.sketch.entities {
        if let model::SketchEntity::Line { id, p1, p2 } = *e {
            let (ax, ay) = self.sketch.point_pos(p1);
            let (bx, by) = self.sketch.point_pos(p2);
            let (mu, mv) = ((ax + bx) / 2.0, (ay + by) / 2.0);
            let d = ((mu - pos.0).powi(2) + (mv - pos.1).powi(2)).sqrt();
            if d <= SNAP && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, id));
            }
        }
    }
    // A real point at equal-or-nearer distance wins (checked first).
    if let Some((pd, _)) = self.nearby_point_dist(pos, &[]) {
        if best.is_none_or(|(bd, _)| pd <= bd) {
            return None;
        }
    }
    best.map(|(_, id)| id)
}
```
  with `nearby_point_dist` the existing `nearby_point` body returning `Option<(f64, u32)>` and `nearby_point` mapping `.map(|(_, id)| id)` (no behavior change for its other callers).
- `add_point_snapped` extension:
```rust
fn add_point_snapped(&mut self, pos: (f64, f64), skip: &[u32]) -> u32 {
    if let Some(line) = self.midpoint_snap_at(pos) {
        // skip-list semantics hold: midpoints exist only for committed
        // lines, so a shape being drawn can never snap to itself.
        let model::SketchEntity::Line { p1, p2, .. } = self.sketch
            .entities
            .iter()
            .find(|e| e.id() == line)
            .copied()
            .unwrap()
        else { unreachable!("midpoint_snap_at returns a committed line") };
        let (ax, ay) = self.sketch.point_pos(p1);
        let (bx, by) = self.sketch.point_pos(p2);
        let p = self.sketch.add_point((ax + bx) / 2.0, (ay + by) / 2.0);
        let _ = self.sketch.add_constraint(model::SketchConstraint::Midpoint { point: p, line });
        return p;
    }
    // ...existing real-point anchor path unchanged...
}
```
- Marker (near the hover-preview block in `ui()`, and as a testable helper):
```rust
/// The midpoint to mark under `cursor` while a point-placing tool is
/// armed — the same condition that makes it the snap target.
fn midpoint_marker(&self, cursor: Option<(f64, f64)>) -> Option<(f64, f64)> {
    let placing = matches!(
        self.tool,
        Tool::Line | Tool::Circle | Tool::Rectangle | Tool::Polygon | Tool::Arc
    );
    let cu = cursor?;
    if !placing {
        return None;
    }
    let line = self.midpoint_snap_at(cu)?;
    let model::SketchEntity::Line { p1, p2, .. } = self.sketch
        .entities
        .iter()
        .find(|e| e.id() == line)
        .copied()
        .unwrap()
    else { unreachable!() };
    let (ax, ay) = self.sketch.point_pos(p1);
    let (bx, by) = self.sketch.point_pos(p2);
    Some(((ax + bx) / 2.0, (ay + by) / 2.0))
}
```
  Wire in the hover-preview block (where `hover_segs` is built): after the `self.hover` match,
```rust
if let Some((mu, mv)) = self.midpoint_marker(cursor_plane) {
    Self::push_plane_triangle(&mut hover_segs, &self.sketch.plane, (mu, mv), 4.0);
}
```
- Triangle helper (near `push_point_marker`): three strokes joining (center ± size on u/v), e.g. vertices `(u, v + size)`, `(u − size·0.866, v − size/2)`, `(u + size·0.866, v − size/2)` — an upward triangle ~ the visual weight of the 5 px hover cross.
- Constraint label: in the properties-panel label match, beside Tangent:
```rust
model::SketchConstraint::Midpoint { .. } => {
    ui.label(format!("{mark}midpoint"));
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS (new tests + existing suite)

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: midpoint snap and triangle marker while drawing"
```

---

### Task 4: Validation, clippy, merge

- [ ] **Step 1:** `cargo test --workspace`. Kittest GPU tests may flake in parallel — a SIGSEGV rerun goes serial: `cargo test -p app -- --test-threads=1`.
- [ ] **Step 2:** `cargo clippy --workspace 2>&1 | grep -c "^warning"` — must be 0 (the three pre-existing `--all-targets` test-code warnings are out of scope, verified to predate this branch).
- [ ] **Step 3:** Fresh whole-branch reviewer subagent; one fix pass on its findings.
- [ ] **Step 4:** Merge to `main` locally (standing rule), close `cad-rs-8gs`, sync beads, move the Board card to Done. Push only on explicit ask.
- [ ] **Step 5:** Manual acceptance on screen (user): draw a line; start a second line near the first's midpoint — triangle appears only when close; click — point lands on the midpoint with "midpoint" in the constraints list; drag an endpoint — the point tracks; delete the line — point and constraint go with it; in select mode clicking the midpoint selects the line, never a phantom point.
