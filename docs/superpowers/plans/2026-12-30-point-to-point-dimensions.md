# Point-to-point dimensions implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A dimension can be added between any two sketch points (one-shot Dimension tool + two-point selection), and every dimension renders in-canvas — a connector line plus its value label — so the user can see what it measures.

**Architecture:** UI/app-only. One shared helper (`add_distance_dimension`) backs the tool and the selection path. The viewport's overlay gains a third channel — dimension segments with their own color — following the existing sketch/hover channel pattern; value labels draw as projected egui text over the viewport (no GPU text pipeline). No model or solver changes.

**Tech Stack:** Rust, egui, wgpu overlay channels (crates `app` and `viewport`).

**Spec:** `docs/superpowers/specs/2026-12-22-point-to-point-dimensions-design.md` — including its 2026-12-30 amendment overriding the "no in-canvas rendering" non-goal at the requester's direction. Beads: `cad-rs-41w` (Task 1) + a follow-up bead for the rendering (Task 2).

## Global Constraints

- No model or solver changes: `SketchConstraint::Distance` already takes any two point ids and solves.
- Dimensionable points are exactly what `nearby_point` snaps to: any point in `sketch.points` plus the origin.
- No new dimension types (Distance only between points); no auto-adding of points (a click away from any point is ignored with a status hint).
- The tool is one-shot like Line: a completed dimension disarms back to select mode.
- The two-point selection's existing Coincident offer must keep working.
- Dimension rendering draws in both modes (the overlay does); labels are egui painter text projected through the camera, drawn after the 3D callback so they sit on top.
- The dimension overlay channel gets its own color (orange) — distinct from sketch blue and selection highlight.

## Review Focus

Failure modes the spec implies that no task's happy path exercises — each pinned by the named test:

1. **Dimension between the wrong points** — a click must resolve through `nearby_point` (the same snap the hover highlight shows). → `dimension_tool_adds_cross_entity_distance` (Task 1).
2. **Two-point Coincident offer broken** — the two-point selection must offer Coincident *and* Distance. → `two_point_selection_offers_and_adds_distance` (Task 1).
3. **Same point twice** — no zero-length dimension; the click is ignored with a hint. → `dimension_tool_same_point_twice_ignored` (Task 1).
4. **Empty-space click while armed** — ignored with a hint, tool stays armed; Escape disarms. → `dimension_tool_empty_space_and_escape` (Task 1).
5. **The origin not dimensionable** — the origin is a snap candidate like any point. → `dimension_tool_reaches_the_origin` (Task 1).
6. **Stale in-canvas rendering after a solve** — points move when a dimension edits; the connector must follow the *solved* positions. → `dimension_connector_follows_solved_geometry` (Task 2).
7. **A dimension on a deleted/degenerate circle rendering garbage** — Diameter rendering must handle a circle whose radius is 0 or missing. → `diameter_render_handles_degenerate_circle` (Task 2).

---

### Task 1: Dimension tool + shared helper + selection path (bead `cad-rs-41w`)

**Files:**
- Modify: `crates/app/src/main.rs` (`Tool` enum, `ViewApp` state, `arm_tool`/`cancel_tool`/`new_part`, `click`, status line, toolbar/menu, `constraints_for_selection`, `add_dimension_to_selection`, panel offer label)
- Test: `crates/app/src/main.rs` `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: `SketchConstraint::Distance { a, b, value, var: None }`, `Sketch::add_constraint`, `nearby_point(pos, &[])`, `point_pos`, `re_solve`, `status_hint`.
- Produces (Task 2 and later work rely on exactly these):
  - `fn add_distance_dimension(&mut self, a: u32, b: u32)` — measures the current distance via `point_pos`, `add_constraint(SketchConstraint::Distance { a, b, value, var: None })`, one `re_solve()`, then `status_hint = Some(format!("Distance added: {:.1}", value))` (set *after* `re_solve`, which clears the hint).
  - `Tool::Dimension` variant; `ViewApp.dimension_first: Option<u32>` — the tool's first-click capture (dedicated field per the spec's builder note). Every tool-state clearer (`arm_tool`, `cancel_tool`, `new_part`) also sets `dimension_first = None`.
  - `fn tool_armed_hint(tool: Tool) -> Option<&'static str>` — `Some("click two points to dimension")` for `Tool::Dimension`, `None` otherwise.

- [ ] **Step 1: Write the failing tests** (in `main.rs`'s test module)

```rust
// Setup used by all: two lines at different spots and a circle, so points
// are unambiguous; clicks resolve within the 8 mm snap radius.
// - dimension_tool_adds_cross_entity_distance: arm Tool::Dimension; click
//   near line 1's endpoint a, then near circle's center — exactly one
//   Distance constraint between those two ids at the measured value;
//   tool == Tool::None afterwards.
// - dimension_tool_reaches_the_origin: first click at (0,0) snaps to the
//   origin (sketch.origin_point()); second click near a line endpoint —
//   the Distance references the origin id. (Review Focus #5.)
// - two_point_selection_offers_and_adds_distance: selected =
//   [Point(a), Point(b)] — constraints_for_selection() contains BOTH
//   Coincident { a, b } and Distance { a, b, .. } (Review Focus #2);
//   add_dimension_to_selection() adds the Distance and solve() is
//   SolvedOk.
// - dimension_tool_same_point_twice_ignored (Review Focus #3): two clicks
//   near the same point — no new Distance, tool still armed.
// - dimension_tool_empty_space_and_escape (Review Focus #4): a click far
//   from any point — no constraint, tool still armed, status_hint set;
//   then a valid first click, Escape — tool disarmed and dimension_first
//   is None.
// - dimension_toolbar_and_menu_entries: toolbar_tools(Mode::Sketch)
//   contains "Dimension" and sketch_menu_items() contains "Dimension".
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL (`Tool::Dimension` and the helper don't exist).

- [ ] **Step 3: Implement**

`Tool` gains `Dimension`. `ViewApp` gains `dimension_first: Option<u32>` (default `None`); `arm_tool`, `cancel_tool`, `new_part` clear it.

Shared helper `add_distance_dimension(&mut self, a: u32, b: u32)` as in Interfaces.

`click()` gains the `Tool::Dimension` arm: first click captures `nearby_point(pos, &[])` into `dimension_first` (no point near → hint, stay armed); second click on a *different* point calls the helper and disarms (`arm_tool(Tool::None)`); same point twice → hint only.

Status line while armed: the status text computation tries `status_hint`, then `tool_armed_hint(self.tool)`, then `status_text(self.last_status)`.

Toolbar: a "Dimension" button next to "Arc" (selected state `self.tool == Tool::Dimension`); `toolbar_tools(Mode::Sketch)` gains `"Dimension"`; `sketch_menu_items()` gains `"Dimension"`; `sketch_menu_action` maps `"Dimension" => Tool::Dimension`.

Selection path: the two-points arm of `constraints_for_selection` returns `vec![Coincident { a, b }, Distance { a, b, value: measured, var: None }]` (measured via `point_pos`, same convention as the other offers). `add_dimension_to_selection`: when the selection is exactly two `Selection::Point`s, call the helper and return (before the single-item `match`, which today returns for points). The panel's constraint-offer loop gains a label arm `model::SketchConstraint::Distance { .. } => "dist"` (it currently falls through `_ => continue`, which would hide the new offer).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: point-to-point Distance dimensions via the Dimension tool and two-point selection"
```

---

### Task 2: In-canvas dimension rendering (follow-up bead, filed at build time)

**Files:**
- Modify: `crates/app/src/viewport.rs` (dimension overlay channel: buffers, pipeline, paint block)
- Modify: `crates/app/src/main.rs` (`sketch_segments` dimension connector geometry; projected value labels; upload gate)
- Test: `crates/app/src/main.rs` `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: Task 1's helper/variants; `OverlayGeometry`; the existing overlay channel pattern (`set_sketch`/`set_hover`, `make_line_pipeline`).
- Produces:
  - `Viewport::set_dimension_overlay(&mut self, segments: Vec<[f32; 3]>)` — mirror of `set_hover`; paint draws `dimension_count` segments last (on top) through a `dimension_pipeline` (orange, same line shader).
  - `OverlayGeometry.dimensions: Vec<[f32; 3]>` — one connector line per dimension: `Distance { a, b, .. }` → segment `to_world(a)…to_world(b)`; `Diameter { circle, .. }` → segment from the circle's center to its edge along the +u direction.
  - `fn dimension_labels(&self) -> Vec<(String, [f64; 3])>` — the label text and world anchor per dimension: `Distance` → `format!("{:.1}", value)` at the segment midpoint; `Diameter` → `format!("⌀{:.1}", value)` at the radius-line midpoint.
  - `fn project_to_screen(&self, rect: egui::Rect, world: [f64; 3]) -> Option<egui::Pos2>` — world → NDC via `camera.projection(rect.aspect_ratio()) * camera.view()` (same math as the click mapping), NDC → rect-relative pixels.

- [ ] **Step 1: Write the failing tests**

```rust
// - distance_dimension_renders_a_connector: a sketch with a line and a
//   Distance constraint on it — sketch_segments(None).dimensions contains
//   the segment between the two endpoints' world positions.
// - dimension_connector_follows_solved_geometry (Review Focus #6): change
//   the dimension's value via set_dimension + solve; the connector's end
//   points equal the SOLVED positions (not the pre-solve ones).
// - diameter_render_handles_degenerate_circle (Review Focus #7): a circle
//   whose radius param is 0 — the diameter connector is still just two
//   finite points (center and edge), no NaN/inf in the geometry.
// - dimension_labels_list_text_and_anchors: dimension_labels() returns
//   ("30.0", midpoint-of-connector) for a Distance and ("⌀50.0", …) for a
//   Diameter at radius 25.
// - project_to_screen_maps_plane_center_near_rect_center: with the
//   default camera on the XY plane, the world origin projects to a point
//   inside the viewport rect (and never outside it for in-plane points
//   within the workplane square).
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL (no dimension channel / helpers).

- [ ] **Step 3: Implement**

`viewport.rs`: add the dimension channel following the hover channel exactly — pending field, buffers + count in `ViewportState`, a `dimension_pipeline` built by `make_line_pipeline` with an orange fragment entry (copy the shader's fragment entry pattern), a paint block after the hover draw, upload path alongside the sketch upload. `set_dimension_overlay` mirrors `set_hover`.

`main.rs`: `OverlayGeometry` gains `dimensions`; `sketch_segments` fills it from every `Distance`/`Diameter` constraint per Interfaces (world-space via `plane.to_world`). The upload site (`set_sketch` after `sketch_dirty`) also calls `set_dimension_overlay(geo.dimensions)`.

Labels: after `self.viewport.paint(...)` in `ui()`, for each `(text, world)` from `dimension_labels()`, `project_to_screen(rect, world)` and `ui.painter().text(pos, egui::Anchor2::CENTER, text, egui::FontId::proportional(12.0), orange)` — skip `None` projections (behind the camera).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Full regression**

Run: `cargo test --workspace -- --test-threads=1`, then `cargo clippy --workspace` — expected: zero `warning:` lines (grep the count).

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/main.rs crates/app/src/viewport.rs
git commit -m "app: dimensions render in-canvas — connector lines and projected value labels"
```

---

## Validation (acceptance, from the spec — manual pass at the end)

1. Arm Dimension, click a line's endpoint, then a different line's endpoint — a Distance dimension appears in the Dimensions panel AND as a labeled connector in the canvas; the tool disarms.
2. Same but second point = a circle's center — works identically.
3. Edit the value in the Dimensions panel — the geometry re-solves and the in-canvas connector follows the solved positions.
4. Ctrl+click two points — the panel offers Coincident and Distance; Add Dimension (or the Distance offer) adds it.
5. Clicking empty space with the tool armed gives a hint and the tool stays armed; Escape disarms.
6. Dragging one of the two points re-solves live against the dimension; the connector follows.
7. A line-length Distance and a circle's Diameter also render their connectors and labels (pre-existing dimensions gain the rendering).
