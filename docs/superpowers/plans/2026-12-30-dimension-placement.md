# Dimension placement implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every Distance dimension renders off-line (witness lines, arrowheads, label riding the dimension line) and the user drags the line or its label to place it; the offset is signed, stored on the constraint, and round-trips through `.cadrs`.

**Architecture:** The offset is `offset: f64` on `SketchConstraint::Distance` (serde default 0 = today's rendering, exactly) — display-only, solver untouched. Rendering derives the perpendicular at draw time so the offset follows rotating geometry; the drag interaction rides the existing press/move/release state machine with a dedicated `dimension_dragging` state, grabbing as a fallback after entity/point picks.

**Tech Stack:** Rust, serde, egui, wgpu overlay channels (crates `model` and `app`).

**Spec:** `docs/superpowers/specs/2026-12-30-dimension-placement-design.md` (approved, including the four requester calls: grab wins over box-select/drop-click, label IS grabbable, separate dimension-hover check, entity wins at offset 0).

## Global Constraints

- Solver untouched: the offset never affects solving; `set_dimension` keeps writing `value` only; the solver mapping ignores the new field.
- Old files load unchanged: `#[serde(default)]` on `offset`; `PART_VERSION` stays 1; offset 0 renders **exactly** as today — plain connector, label at the connector midpoint, no witness lines, no arrowheads, no label push.
- Display-only drag: moving a dimension marks `sketch_dirty` + `part_dirty` but never calls `re_solve` — geometry and solve status unchanged.
- Grab rules: entity/point picks first (old files stay selectable); a grab suppresses box-select start and the drop click; the drag marks `drag_moved`.
- Label grab is screen-space: ~12 px from the projected anchor; the line pick stays plane-mm point-to-segment within 8 mm (`dist_point_segment`).
- `PART_VERSION`/format fields follow the existing serde-default patterns.

## Review Focus

Failure modes the spec's anti-goals imply — each pinned by the named test:

1. **Dragging a dimension moves geometry or re-solves** — points and solve status must be untouched by a drag. → `dimension_drag_moves_only_the_dimension` (Task 2).
2. **Point drag broken by the new grab** — pressing near a point still starts point drag, never a dimension grab. → `point_drag_still_wins_over_dimension_grab` (Task 2).
3. **Offset flips side after the line rotates** — the offset must stay perpendicular to the *current* direction: re-solve a rotated line and the rendered geometry stays at `dot`-perpendicular `o`. → `offset_stays_perpendicular_after_rotation` (Task 1).
4. **Old-file regression** — offset-0 JSON loads and renders exactly as today (no arrows/witness, label at midpoint). → `old_file_offset0_renders_as_today` (Task 1).
5. **Grab priority at offset 0** — pressing on a coincident dimension line does not grab. → `offset0_grab_yields_to_entities` (Task 2).
6. **Drop-click side effect** — press+release on a dimension line without moving selects nothing. → `dimension_grab_suppresses_drop_click` (Task 2).

---

### Task 1: Model — offset field; Rendering — witness lines, arrowheads, label anchor (bead filed at build time)

**Files:**
- Modify: `crates/model/src/sketch.rs` (`offset` field, `set_dimension_offset`)
- Modify: `crates/app/src/main.rs` (construction sites, panel destructure, `sketch_segments`, `dimension_labels`)
- Test: `crates/model/tests/variables.rs` (serde pattern reuse), `crates/app/src/main.rs` tests

**Interfaces:**
- Consumes: `SketchConstraint::Distance`, `add_distance_dimension`, `sketch_segments`/`dimension_labels`, the violet dimension channel.
- Produces (Task 2 relies on exactly these):
  - `SketchConstraint::Distance { a, b, value, var, #[serde(default)] offset: f64 }`.
  - `Sketch::set_dimension_offset(&mut self, index: u32, offset: f64) -> Result<(), SketchError>` — non-Distance constraint → `Err(UnknownConstraint)`.
  - `add_distance_dimension` sets `offset: 12.0`; the panel two-point offer and its "dist" button carry `12.0` too.
  - Rendering math pinned: `d = normalize(b − a)`, `n = (−d.y, d.x)`; offset 0 → today's connector; offset o ≠ 0 → witness lines A→A+n·o and B→B+n·o with 2 mm overshoot past each foot, dimension line between the feet with arrowheads (two ~4 mm strokes per end, ~30° inward), label anchor = dimension-line midpoint + n·4; degenerate (|b − a| < 1e-6) → no lines, label at the point.

- [ ] **Step 1: Write the failing tests**

```rust
// model (crates/model/tests/variables.rs, same strip-and-reload pattern):
// - old JSON without "offset" deserializes with offset == 0.0.
// - a fresh round-trip preserves offset == 12.0.
// - set_dimension_offset sets it; on a Coincident index → Err(UnknownConstraint).
// - set_dimension still writes value only (offset untouched by a value edit).

// app (main.rs tests):
// - distance_dimension_renders_a_connector / old fixtures (offset 0)
//   keep passing unchanged (they pin offset-0 rendering).
// - dimension_offset_renders_witness_lines: a Distance with offset 12.0
//   between A=(30,30), B=(80,30) — segments include the dimension line
//   endpoints A + n·12 = (30,42), B + n·12 = (80,42) (n = (0,1) for a→b
//   along +x), witness line endpoints at A, B, and feet, and NO vertex
//   equal to A or B alone on the dimension line (feet only via witness).
//   Assert: dimensions contains (30,42,0)→(80,42,0) and witness feet
//   (30,42)/(80,42) with overshoot to (30,44)/(80,44) (2 mm past).
// - offset0_renders_as_today: offset 0.0 → segments are exactly the two
//   connector endpoints, no (30,42)-style vertices. (Review Focus #4.)
// - offset_stays_perpendicular_after_rotation (Review Focus #3): solve a
//   sketch whose line rotates (edit another constraint so a→b points
//   along +y), then the rendered dimension line is parallel to the new
//   direction at offset 12 (vertices == A' + n'·12 etc.).
// - dimension_label_anchor_clears_the_line: dimension_labels() for an
//   offset-12 dimension anchors at dim-line midpoint + n·4.
// - degenerate_offset_renders_finite: both points at the same position,
//   offset 12 — no NaN/inf in the geometry, label present.
// - compile fallout: panel row destructure gains `..`; every Distance
//   construction gains offset (0.0 in fixtures/tests, 12.0 for
//   user-created paths). Existing tests keep passing.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model && cargo test -p app --bin cad-rs`
Expected: FAIL (field/helpers don't exist).

- [ ] **Step 3: Implement**

`sketch.rs`: add the field with `#[serde(default)]`; `set_dimension_offset` parallel to `set_dimension`; solver mapping ignores it.

`main.rs`: constructions per Interfaces; `sketch_segments`'s `Distance` arm computes `d`/`n` and emits offset-0 connector or witness+dimension-line+arrowhead segments per the pinned math; `dimension_labels` anchors per the pinned math (offset 0 → connector midpoint as today). Degenerate guard in both.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --workspace -- --test-threads=1`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/sketch.rs crates/app/src/main.rs crates/model/tests/variables.rs
git commit -m "model+app: dimension offset — witness lines, arrowheads, label anchor"
```

---

### Task 2: Interaction — grab, drag, hover highlight (bead filed at build time)

**Files:**
- Modify: `crates/app/src/main.rs` (state, press/move/release, hover, upload)
- Modify: `crates/app/src/viewport.rs` (dimension-highlight pipeline + buffer)
- Test: `crates/app/src/main.rs` tests

**Interfaces:**
- Consumes: Task 1's `set_dimension_offset`, rendering math; `dist_point_segment`; `project_to_screen`; the press/move/release state machine; the dimension channel.
- Produces:
  - `ViewApp.dimension_dragging: Option<u32>` — cleared by `arm_tool`, `cancel_tool`, `new_part`, `open_from_path`.
  - `fn begin_dimension_drag(&mut self, screen: egui::Pos2, plane: (f64, f64), rect: egui::Rect) -> Option<u32>` — the fallback grab: returns the grabbed constraint index (set `dimension_dragging`, suppress box-select) or `None`. Line pick: `dist_point_segment(plane, dim-line endpoints) ≤ 8.0`; label pick: `|screen − project_to_screen(rect, label_anchor)| ≤ 12 px`. The press path calls it after point-drag picking and before starting a box; a grab marks `drag_moved = true` on first move.
  - `OverlayGeometry.dimensions_highlighted: Vec<[f32; 3]>` — the hovered dimension's segments; `Viewport::set_dimension_overlay(normal, highlighted)` + `dimension_highlight_pipeline` (lighter violet `0.80, 0.50, 1.0`), painted after the dimension channel.
  - Drop-click suppression: a release whose press grabbed a dimension never routes a click, moved or not.

- [ ] **Step 1: Write the failing tests**

```rust
// - point_drag_still_wins_over_dimension_grab (Review Focus #2): press
//   within 8 mm of a POINT (dimension line also near, offset small) —
//   self.dragging == Some(point), dimension_dragging == None.
// - dimension_grab_as_fallback: press near an offset-12 dimension line,
//   far from any entity/point — begin_dimension_drag returns Some(idx),
//   no box_select start.
// - dimension_drag_moves_only_the_dimension (Review Focus #1): grab,
//   pointer_move to 20 mm off — offset == the perpendicular projection
//   (dot(cursor − A, n)), points unchanged (point_pos equal), solve
//   status unchanged, part_dirty true, no re_solve.
// - dimension_grab_suppresses_drop_click (Review Focus #6): press on the
//   line, release without moving — selection unchanged (empty), no
//   click routed.
// - offset0_grab_yields_to_entities (Review Focus #5): an offset-0
//   dimension coincident with a line — begin_dimension_drag returns
//   None for a press near the line.
// - label_grab_by_screen_pixel: begin_dimension_drag with the screen
//   position of the projected label anchor (fabricated rect) grabs.
// - hovered_dimension_highlights: cursor near the dimension line →
//   sketch_segments(Some(cursor)).dimensions_highlighted == that
//   dimension's segments; cursor far → empty.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL.

- [ ] **Step 3: Implement**

State field + clears; `begin_dimension_drag` per Interfaces wired into the press path after point-drag pick, before box-select; drag arm in `pointer_move` (early return, no re_solve, `sketch_dirty` + `part_dirty`); release clears `dimension_dragging` and suppresses the routed click for a grabbed press; hover check computes the nearest dimension within the same pick rules and routes its segments through `dimensions_highlighted`; viewport highlight pipeline per Interfaces.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Full regression**

Run: `cargo test --workspace -- --test-threads=1`, then `cargo clippy --workspace` — expected: zero `warning:` lines (grep the count).

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/main.rs crates/app/src/viewport.rs
git commit -m "app: drag dimension placement — grab line or label, live offset, hover highlight"
```

---

## Validation (acceptance, from the spec — manual pass at the end)

1. Create a point-to-point dimension — it starts off the measured line with witness lines and arrowheads; the label sits clear of the line.
2. Drag the dimension line to the other side — it follows the cursor, lands where dropped, geometry untouched.
3. Save and reload — the placement survives; an old (pre-offset) file loads and renders exactly as it did before this change.
4. Edit the dimension's value in the panel — geometry re-solves, the dimension line stays perpendicular at the same offset.
5. Drag a point — point drag-to-solve still works; a press near the dimension line grabs the dimension, not the point beneath it.
