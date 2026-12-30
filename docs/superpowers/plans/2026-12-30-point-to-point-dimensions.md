# Point-to-point dimensions implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A dimension can be added between any two sketch points — via a one-shot Dimension tool (click point, click point) and via a two-point selection in the panel.

**Architecture:** UI-only change in `crates/app/src/main.rs`. One shared helper (`add_distance_dimension`) measures the current size, adds `SketchConstraint::Distance`, re-solves, and sets a status line; the tool flow and the selection flow are thin shells over it. No model, solver, or panel-editing changes — the new dimension is editable in the Dimensions panel like any existing one.

**Tech Stack:** Rust, egui (crate `app` only).

**Spec:** `docs/superpowers/specs/2026-12-22-point-to-point-dimensions-design.md` (approved). Bead: `cad-rs-41w`.

## Global Constraints

- No model or solver changes: `SketchConstraint::Distance` already takes any two point ids and solves.
- Points that can be dimensioned are exactly what `nearby_point` snaps to: any point in `sketch.points` plus the origin — line endpoints, circle/arc centers, arc ends all qualify for free.
- No in-canvas dimension rendering; no new dimension types (Distance only); no auto-adding of points (a click away from any point is ignored with a status hint).
- The tool is one-shot like Line: a completed dimension disarms back to select mode.
- The two-point selection's existing Coincident offer must keep working.

## Review Focus

Failure modes the spec's anti-goals imply — each pinned by the named test in the task:

1. **Dimension between the wrong points** — a click must resolve through `nearby_point` (the same snap the hover highlight shows), never a different point. → `dimension_tool_adds_cross_entity_distance`.
2. **Two-point Coincident offer broken** — the two-point selection must offer Coincident *and* Distance. → `two_point_selection_offers_and_adds_distance`.
3. **Same point twice** — silently creating a zero-length dimension must not happen; the click is ignored with a hint. → `dimension_tool_same_point_twice_ignored`.
4. **Empty-space click while armed** — ignored with a hint, tool stays armed; Escape disarms. → `dimension_tool_empty_space_and_escape`.
5. **The origin not dimensionable** — the origin is a snap candidate like any point. → `dimension_tool_reaches_the_origin`.

---

### Task 1: Dimension tool + shared helper + selection path (bead `cad-rs-41w`)

**Files:**
- Modify: `crates/app/src/main.rs` (`Tool` enum, `ViewApp` state, `arm_tool`/`cancel_tool`/`new_part`, `click`, status line, toolbar/menu, `constraints_for_selection`, `add_dimension_to_selection`, panel offer label)
- Test: `crates/app/src/main.rs` `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: `SketchConstraint::Distance { a, b, value, var: None }`, `Sketch::add_constraint`, `nearby_point(pos, &[])`, `point_pos`, `re_solve`, `status_hint`.
- Produces:
  - `fn add_distance_dimension(&mut self, a: u32, b: u32)` — measures the current distance via `point_pos`, `add_constraint(SketchConstraint::Distance { a, b, value, var: None })`, one `re_solve()`, then `status_hint = Some(format!("Distance added: {:.1}", value))` (set *after* `re_solve`, which clears the hint).
  - `Tool::Dimension` variant; `ViewApp.dimension_first: Option<u32>` — the tool's first-click capture (dedicated field per the spec's builder note: reusing `sketch_last_point` would entangle polygon/arc staging). Every tool-state clearer (`arm_tool`, `cancel_tool`, `new_part`) also sets `dimension_first = None`.
  - `fn tool_armed_hint(tool: Tool) -> Option<&'static str>` — `Some("click two points to dimension")` for `Tool::Dimension`, `None` otherwise; the status line tries `status_hint`, then this, then the solve status.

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

Shared helper `add_distance_dimension(&mut self, a: u32, b: u32)` as in Interfaces — measured value, `var: None`, one `re_solve`, hint after the solve.

`click()` gains the `Tool::Dimension` arm per Interfaces: first click captures `nearby_point(pos, &[])` into `dimension_first` (no point near → hint, stay armed); second click on a *different* point calls the helper and disarms (`arm_tool(Tool::None)`); same point twice → hint only.

Status line while armed: the status text computation tries `status_hint`, then `tool_armed_hint(self.tool)`, then `status_text(self.last_status)`.

Toolbar: a "Dimension" button next to "Arc" (selected state `self.tool == Tool::Dimension`); `toolbar_tools(Mode::Sketch)` gains `"Dimension"`; `sketch_menu_items()` gains `"Dimension"`; `sketch_menu_action` maps `"Dimension" => Tool::Dimension`.

Selection path: the two-points arm of `constraints_for_selection` returns `vec![Coincident { a, b }, Distance { a, b, value: measured, var: None }]` (measured via `point_pos`, same convention as the other offers). `add_dimension_to_selection`: when the selection is exactly two `Selection::Point`s, call the helper and return (before the single-item `match`, which today returns for points). The panel's constraint-offer loop gains a label arm `model::SketchConstraint::Distance { .. } => "dist"` (it currently falls through `_ => continue`, which would hide the new offer).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Full regression**

Run: `cargo test --workspace -- --test-threads=1`, then `cargo clippy --workspace` — expected: zero `warning:` lines (grep the count).

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: point-to-point Distance dimensions via the Dimension tool and two-point selection"
```

---

## Validation (acceptance, from the spec — manual pass at the end)

1. Arm Dimension, click a line's endpoint, then a different line's endpoint — a Distance dimension appears in the Dimensions panel at the current measured size; the tool disarms.
2. Same but second point = a circle's center — works identically.
3. Edit the value in the Dimensions panel — the geometry re-solves (existing panel path, unchanged).
4. Ctrl+click two points — the panel offers Coincident and Distance; Add Dimension (or the Distance offer) adds it.
5. Clicking empty space with the tool armed gives a hint and the tool stays armed; Escape disarms.
6. Dragging one of the two points re-solves live against the dimension (existing `Distance` behavior, unchanged).
