# Sketch/Part Origin Reference Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the solver's origin a first-class reference: a visible, hoverable, selectable, snap-able origin marker in the sketch overlay (drawing in both modes), so the user can ground part geometry to the world center.

**Architecture:** Pure `app`-slice change. The model already anchors `ORIGIN_POINT` (id 100, `Sketch::origin_point()`) at the world center and accepts constraints to it. The plan surfaces that origin through the overlay's existing render/hit-test paths by treating the origin id as one extra point — no viewport, pipeline, model, or file-format changes. The sketch overlay draws unconditionally in both modes (`viewport.rs` PaintJob gates only the solid and planes), so one marker serves sketch and orbit views.

**Tech Stack:** Existing wgpu overlay channels (normal/highlighted), existing test harness (`cargo test -p app`, kittest `E2E=1`).

**Spec:** `docs/superpowers/specs/2026-12-22-origin-reference-design.md`

## Global Constraints

- No changes to `crates/model` or the `.cadrs` format — app crate only.
- The origin is referenced via `self.sketch.origin_point()` (`ORIGIN_POINT` is private in `model`); `Selection::Point(origin_id)` is reused, no enum change.
- Drag-to-solve must never move the origin: `pointer_press`'s drag pick keeps iterating only `self.sketch.points` (origin stays un-grabbable); do not add the origin there.
- The Show planes toggle keeps its exact behavior; the origin marker is not gated by it.

## Review Focus

- **Drag-pick grabbing the origin** would overwrite the world-origin params (1,2) and corrupt every solve — pinned: Task 2's `press_near_origin_never_starts_dragging_it`.
- **Empty sketch must still show the origin** (a fresh part has zero points; the marker is the only ground reference) — pinned: Task 1's `origin_marker_present_on_empty_sketch`.
- **Origin must survive deletion** (box-select + delete Selected must leave the sketch solvable, origin intact) — pinned: Task 2's `deleting_selected_origin_leaves_sketch_solvable`.
- **Orbit-mode visibility:** the overlay draws in both modes only because `PaintJob` gates `sketch/highlight/hover` unconditionally — no test pins pixels; the reviewer verifies no draw gate is added (viewport.rs:476-490).

---

### Task 1: Origin marker in the sketch overlay

**Files:**
- Modify: `crates/app/src/main.rs` (`sketch_segments`, new `push_origin_marker`)

**Interfaces:**
- Consumes: `Sketch::origin_point() -> u32`, `Sketch::point_pos(id) -> (f64, f64)` (returns the solved origin for id 100), `Sketch::plane`, `OverlayGeometry { normal, highlighted }`, existing `Self::push_point_marker` shape conventions (radius 3.0 normal, 4.0 selected).
- Produces: `fn push_origin_marker(segs: &mut Vec<[f32; 3]>, plane: &model::Plane, u: f64, v: f64, radius: f64)` — a square outline (4 edges, half-size `radius`) with a dot ring of radius `radius * 0.34` at the center; the square+dot reads distinct from the drawn points' circle-with-dot at the same size class.

- [ ] **Step 1: Write the failing tests** (in the `tests` module of `crates/app/src/main.rs`)

```rust
#[test]
fn origin_marker_present_on_empty_sketch() {
    let app = ViewApp::default();
    let g = app.sketch_segments(None);
    // Square corners sit at radius*sqrt(2) (3.5*1.414 ≈ 4.95) from the
    // world origin; no drawn point exists to confuse the match.
    let near_origin = |p: &[f32; 3]| {
        (p[0].powi(2) + p[1].powi(2) + p[2].powi(2)).sqrt() < 6.0
    };
    assert!(g.normal.iter().any(near_origin), "origin marker renders at world center with no points");
}

#[test]
fn selected_origin_highlights() {
    let mut app = ViewApp::default();
    let origin = app.sketch.origin_point();
    app.selected.push(Selection::Point(origin));
    let g = app.sketch_segments(None);
    let near_origin = |p: &[f32; 3]| {
        (p[0].powi(2) + p[1].powi(2) + p[2].powi(2)).sqrt() < 6.0
    };
    assert!(g.highlighted.iter().any(near_origin), "selected origin marker in highlighted channel");
    assert!(!g.normal.iter().any(near_origin), "not also in the normal channel");
}
```

- [ ] **Step 2: Run to verify fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL — no origin marker segments exist (`origin_marker_present_on_empty_sketch` finds none; `selected_origin_highlights` fails the same way).

- [ ] **Step 3: Implement**

In `sketch_segments`, after the `sketch.points` marker loop, add an origin block mirroring it: compute `(x, y) = self.sketch.point_pos(self.sketch.origin_point())`, radius 3.5 (5.0 when selected), route to `highlighted`/`normal` by `self.selected.contains(&Selection::Point(self.sketch.origin_point()))`, and call `Self::push_origin_marker`. Add `push_origin_marker` beside `push_point_marker` per the Interfaces shape (same 16-segment ring technique: 4 square edges, then one dot ring).

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p app`
Expected: PASS (both new tests + existing suite).

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: origin marker in the sketch overlay (square+dot, both modes)"
```

---

### Task 2: Origin hit-testing, selection, and snap

**Files:**
- Modify: `crates/app/src/main.rs` (`hover_target`, `nearby_point`, `box_select`; `pointer_press` and `delete_selected` are test-pinned only)

**Interfaces:**
- Consumes: Task 1's origin marker (visual confirmation only); `hover_target(&self, pos) -> Option<Selection>`; `nearby_point(&self, pos, skip) -> Option<u32>`; `box_select(&mut self, p1, p2)`; `Sketch::origin_point()`.
- Produces: the origin behaves as a point everywhere a drawn point does, except drag-grab (excluded by constraint) — hover/select returns `Selection::Point(origin)`, snap anchors `add_point_snapped`'s coincident to it, box-select may select it, deletion keeps it.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn hover_hits_origin() {
    let app = ViewApp::default();
    let origin = app.sketch.origin_point();
    assert_eq!(app.hover_target((0.5, 0.5)), Some(Selection::Point(origin)));
}

#[test]
fn press_near_origin_never_starts_dragging_it() {
    let mut app = ViewApp::default();
    app.pointer_press((0.5, 0.5));
    assert!(app.dragging.is_none(), "the origin is fixed; dragging it must not move the world origin");
}

#[test]
fn snap_draw_to_origin() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let p = app.add_point_snapped((1.0, 1.0), &[]);
    assert!(
        app.sketch.constraints.iter().any(|c| matches!(
            c, model::SketchConstraint::Coincident { a, b }
            if (a == p && b == app.sketch.origin_point()) || (b == p && a == app.sketch.origin_point())
        )),
        "drawing within snap distance of the origin pins to it"
    );
}

#[test]
fn box_select_includes_origin() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    app.sketch.add_point(50.0, 50.0);
    app.box_select((-5.0, -5.0), (5.0, 5.0));
    assert!(app.selected.contains(&Selection::Point(app.sketch.origin_point())));
}

#[test]
fn deleting_selected_origin_leaves_sketch_solvable() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(10.0, 10.0);
    let _ = app.sketch.add_line(app.sketch.origin_point(), a);
    app.selected = vec![Selection::Point(a)];
    app.delete_selected();
    app.re_solve();
    assert!(!matches!(app.last_status, Some(model::SolveStatus::Inconsistent)), "sketch still solves");
    assert_eq!(app.sketch.points.len(), 0, "the drawn point went with its line");
}
```

- [ ] **Step 2: Run to verify fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL — `hover_hits_origin`, `snap_draw_to_origin`, `box_select_includes_origin` fail (origin absent from those paths); `press_near_origin_never_starts_dragging_it` and `deleting_selected_origin_leaves_sketch_solvable` may already pass — they pin the constraint, not new behavior; note which passed in the commit message.

- [ ] **Step 3: Implement**

- `hover_target`: after the `sketch.points` loop, `consider` the origin the same way — `let (x, y) = self.sketch.point_pos(self.sketch.origin_point());` with the same 8 mm distance test and `Selection::Point(self.sketch.origin_point())`.
- `nearby_point`: same addition — the origin joins the anchor candidates.
- `box_select`: after the points loop, select the origin when `inside(self.sketch.origin_point())` (same push-with-dedup pattern).
- Do NOT touch `pointer_press` (its drag pick iterates `sketch.points` only — that exclusion is the safety pin) or `delete_selected` (the model's `remove_entity` already retains the origin).

- [ ] **Step 4: Run to verify pass**

Run: `cargo test -p app`
Expected: PASS, all five tests green, existing suite green.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: origin is hoverable, selectable, box-selectable, and a snap anchor"
```

---

### Task 3: Regression

- [ ] **Step 1: Full suite + lint**

Run: `E2E=1 cargo test --workspace && cargo clippy --workspace`
Expected: all PASS, no new warnings.

- [ ] **Step 2: Commit (only if anything needed fixing)**

```bash
git add -A && git commit -m "app: origin reference — regression clean"
```
