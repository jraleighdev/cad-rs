# Circle/arc dimension rendering and placement implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Circle dimensions render as an angled ⌀ line through the center (arrows on the circle, label outside) and arc dimensions as an R leader pointing at the arc — both rotated by dragging, the angle stored on the constraint and round-tripping through `.cadrs`.

**Architecture:** `SketchConstraint::Diameter` gains `angle: f64` (degrees CCW from +u, serde default 0 = old files, display-only). One geometry helper computes each Diameter's pick segment, rendered segments, label anchor, and label text from (center, radius, angle) — circles get the through-center line, arcs the clamped-into-sweep leader. Drag reuses the placement state machine, branching to atan2 at move time. No solver change.

**Tech Stack:** Rust, serde, egui, wgpu overlay channels (crates `model` and `app`).

**Spec:** `docs/superpowers/specs/2026-12-30-circle-arc-dimension-design.md` (approved, including the requester's three calls: circle center point wins, arc arrow zone grabs the leader, hover mirrors the grab rules for all dimensions).

## Global Constraints

- Solver untouched: the angle never affects solving; `set_dimension` keeps writing `value` only; the solver mapping ignores the new field.
- Old files load unchanged: `#[serde(default)]` on `angle`; `PART_VERSION` stays 1. Angle 0 renders the NEW placed form (the approved look change) — every existing Diameter rendering test's assertions update accordingly.
- Display-only drag: rotating marks `sketch_dirty` + `part_dirty`, never `re_solve`; geometry and solve status unchanged.
- Grab/hover rules are one rule for every dimension: point picks first; the dimension (line ≤ 8 mm plane pick, label ≤ 12 px screen pick) is the fallback; grab suppresses box-select and the drop-click; hover mirrors the grab pick.
- Arc rendering: the clamped angle θ′ drives the attach point, leader, arrow, and label anchor — the leader never detaches from the attach point.

## Review Focus

Failure modes the spec's anti-goals imply — each pinned by the named test:

1. **Arc arrow lands off the sweep** — the attach angle clamps into the arc's sweep at render time, whatever angle is stored. → `arc_angle_clamps_to_sweep` (Task 1).
2. **Rotating moves geometry or re-solves** — points and solve status untouched. → `circle_dim_drag_rotates_only_the_angle` (Task 2).
3. **The circle's center zone rotates instead of dragging the point** — point picks win. → `circle_center_point_wins_over_dim_grab` (Task 2).
4. **Old-file serde regression** — angle defaults to 0.0. → `dimension_angle_serde_defaults_and_roundtrips` (Task 1).
5. **Label colliding with the geometry** — anchors are outside the circle/arc. → pinned by the label-anchor assertions in Task 1's rendering tests.
6. **Angle normalization drift** — atan2 negatives normalize into [0, 360). → `angle_drag_normalizes_to_positive_degrees` (Task 2).

---

### Task 1: Model — angle field; Rendering — ⌀ line and R leader (bead filed at build time)

**Files:**
- Modify: `crates/model/src/sketch.rs` (`angle` field, `set_dimension_angle`)
- Modify: `crates/app/src/main.rs` (`diameter_geometry` helper, `sketch_segments`/`dimension_labels` Diameter arms, `push_arrowhead` extraction, construction sites)
- Test: `crates/model/tests/variables.rs` (strip-and-reload pattern), `crates/app/src/main.rs` tests

**Interfaces:**
- Consumes: `diameter_target(circle) -> Option<((cu, cv), r)>`, `arc_points(id)` (positions: center, start, end), the Distance arm's arrowhead strokes.
- Produces (Task 2 relies on exactly these):
  - `SketchConstraint::Diameter { circle, value, var, #[serde(default)] angle: f64 }` — degrees CCW from +u.
  - `Sketch::set_dimension_angle(&mut self, index: u32, angle: f64) -> Result<(), SketchError>` — non-Diameter → `Err(UnknownConstraint)`.
  - `struct DiameterGeom { center: (f64, f64), radius: f64, pick: ((f64, f64), (f64, f64)), segments: Vec<((f64, f64), (f64, f64))>, label_anchor: (f64, f64), label: String }` and `fn diameter_geometry(&self, circle: u32, angle: f64) -> Option<DiameterGeom>` — `None` for unknown/degenerate (r < 1e-6). Circle: pick = the two attach points ±r·(cos θ, sin θ); segments = the through-center line + two arrowheads pointing outward (tips on the circle, ~4 mm strokes ~30° off the line); label = `⌀{value:.1}` at attach-primary + 4 mm along the line. Arc: θ clamped into the CCW sweep (exact ties → the sweep's end angle), θ′ drives everything; pick = (outer, attach) with outer = center + (r + 10)·dir(θ′), attach = center + r·dir(θ′); segments = leader (outer→attach) + one arrowhead pointing inward (tip on the arc); label = `R{value/2:.1}` at outer + 2 mm further outward.
  - `fn push_arrowhead(segs: &mut Vec<[f32; 3]>, plane: &Plane, tip: (f64, f64), dir: (f64, f64))` — extracted from the Distance arm's inline strokes (two ~4 mm strokes ~30° off `dir`, behind the tip); the Distance arm calls it too.

- [ ] **Step 1: Write the failing tests**

```rust
// model (crates/model/tests/variables.rs, strip-and-reload pattern):
// - dimension_angle_serde_defaults_and_roundtrips (Review Focus #4):
//   old JSON without "angle" → angle 0.0; round-trip preserves 90.0;
//   set_dimension_angle sets it and never touches value; Coincident →
//   Err(UnknownConstraint); set_dimension leaves angle alone.
// (Review Focus: all Diameter literal sites gain angle: 0.0; the arc
//  label test's "⌀50.0" becomes "R25.0".)

// app (main.rs tests):
// - circle_dim_renders_angled_line: circle center (40,40) r 25, angle 0 —
//   segments include the attach points (65,40) and (15,40); label anchor
//   (69,40), text "⌀50.0". (Label OUTSIDE the circle — Review Focus #5.)
// - circle_dim_angle_rotates_rendering: same circle, angle 90 — attach
//   points (40,65)/(40,15), label anchor (40,69).
// - arc_dim_renders_radius_leader: arc center (40,40) r 25, sweep 0°→90°
//   (start (65,40), end (40,65)), angle 90 — pick = ((40,75),(40,65)),
//   label anchor (40,77), text "R25.0".
// - arc_angle_clamps_to_sweep (Review Focus #1): same arc, angle 180 —
//   clamped to the nearer sweep end (90°), pick = ((40,75),(40,65)).
// - degenerate_diameter_renders_label_only: r = 0 — no segments, label
//   "⌀50.0" at the center.
// - existing Diameter rendering tests update to the new form: the arc
//   test asserts the R leader; the degenerate test asserts no segments.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model && cargo test -p app --bin cad-rs`
Expected: FAIL (field/helper don't exist).

- [ ] **Step 3: Implement**

`sketch.rs`: the field with `#[serde(default)]`; `set_dimension_angle` parallel to `set_dimension_offset`; solver mapping ignores it.

`main.rs`: extract `push_arrowhead` from the Distance arm (Distance keeps its exact rendered output — the pinning tests must not move); implement `diameter_geometry` per Interfaces and rewrite the Diameter arms of `sketch_segments` and `dimension_labels` over it (segments world-converted via `plane.to_world`, same as today); construction sites gain `angle: 0.0`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --workspace -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/sketch.rs crates/app/src/main.rs crates/model/tests/variables.rs
git commit -m "model+app: circle ⌀ line and arc R leader — angled, placed outside the geometry"
```

---

### Task 2: Interaction — rotate drag, grab, hover (bead filed at build time)

**Files:**
- Modify: `crates/app/src/main.rs` (`begin_dimension_drag` pick, `pointer_move` branch, hover)
- Test: `crates/app/src/main.rs` tests

**Interfaces:**
- Consumes: Task 1's `diameter_geometry` (pick segment, label anchor), `set_dimension_angle`; the placement state machine (`pointer_press_at`, `pointer_move`, `pointer_release`, `dimension_dragging`).
- Produces:
  - `begin_dimension_drag` gains the Diameter pick: `diameter_geometry`'s `pick` segment ≤ 8 mm, label ≤ 12 px — same fallback rules.
  - `pointer_move`'s dimension branch: Distance → perpendicular projection (today); Diameter → `angle = atan2(cursor_y − cy, cursor_x − cx)` in degrees normalized to [0, 360), via `set_dimension_angle`, display-only.
  - Hover: the pick computation covers Diameter via `diameter_geometry` (line + label), so the highlight channel works for every dimension.

- [ ] **Step 1: Write the failing tests**

```rust
// - circle_dim_drag_rotates_only_the_angle (Review Focus #2): grab the
//   ⌀ line, pointer_move at 90° from the center — angle == 90.0,
//   circle geometry unmoved, solve status unchanged, part_dirty true.
// - angle_drag_normalizes_to_positive_degrees (Review Focus #6): move at
//   −90° (i.e. 270°) — stored angle == 270.0.
// - circle_center_point_wins_over_dim_grab (Review Focus #3):
//   pointer_press within 8 mm of the circle's center point —
//   dragging == Some(center), dimension_dragging == None.
// - arc_arrow_grabs_leader: pointer_press near the arc's leader —
//   dimension_dragging == Some(idx).
// - circle_dim_label_grab: label pick grabs (12 px, as today).
// - hovered_circle_dim_highlights: cursor on the ⌀ line →
//   dimensions_highlighted carries it; cursor far → empty.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL.

- [ ] **Step 3: Implement**

`begin_dimension_drag`: extend the loop to Diameter via `diameter_geometry` (pick + label pick, same thresholds). `pointer_move`: branch on the grabbed constraint's variant — Distance keeps the offset projection; Diameter rotates. Hover: the pick computation iterates both variants.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Full regression**

Run: `cargo test --workspace -- --test-threads=1`, then `cargo clippy --workspace` — expected: zero `warning:` lines (grep the count).

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: drag-rotate circle/arc dimensions — grab line or label, angle persists"
```

---

## Validation (acceptance, from the spec — manual pass at the end)

1. A circle with a Diameter dimension renders a ⌀ line through the center with arrows on the circle and the label outside.
2. An arc with a Diameter dimension renders an R leader with the arrow on the arc, label outside; the attach point stays inside the arc's sweep.
3. Dragging rotates the line/leader around the center; geometry and solve status untouched; the angle persists on save/reload.
4. Old files load (angle 0) and render in the new placed form.
5. Grab priority, box-select suppression, hover highlight behave exactly as they do for linear dimensions.
