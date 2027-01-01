# Drag-to-draw + Attach-on-press Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** With the Rectangle or Line tool armed, a drag draws the shape and a press on an existing point attaches to it — fixing drag-to-draw (drew nothing) and corner-attach (click swallowed) — while click-click and no-tool behavior stay unchanged.

**Architecture:** App-layer gesture arbitration only. `pointer_press_at` routes tool-armed presses to draw-start (attach on a point, `tool_drag_start` on empty space), `pointer_move` previews, `pointer_release` completes or falls through to click. The rectangle completion block becomes one helper shared by the click and drag paths.

**Tech Stack:** Rust, `crates/app` (egui input handling), kittest GPU e2e where a full click-through is needed.

**Spec:** `docs/superpowers/specs/2027-01-01-drag-to-draw-design.md`

## Global Constraints

- Scope: Rectangle and Line only — Arc, Polygon, Point keep today's behavior untouched.
- Storage/solver untouched: shapes are built by the same `add_point_snapped`/`add_line`/constraint calls the click path uses.
- A press-release without movement is a click (no zero-size shapes).
- While Rectangle/Line is armed: no point-move, no box-select (accepted trade-offs). No-tool behavior is byte-for-byte unchanged.
- Rectangle stays one-shot (drag-completion disarms like click-completion).
- clippy `--workspace` default targets: 0 warnings (3 pre-existing test-only warnings under `--all-targets` are allowed).

## Review Focus

1. A zero-size rectangle from a no-move press-release — the click path must still route when nothing moved. (Pinned: `no_move_press_still_clicks` in Task 1.)
2. Drag-draw must snap its far corner/end to existing points (a rectangle drawn ending on an old corner shares it). (Pinned: `drag_rectangle_snaps_far_corner` in Task 1.)
3. Attach-on-press must not duplicate the point — a rectangle started on an existing corner keeps exactly 5 points when completed. (Pinned: `rectangle_started_on_existing_corner_shares_it` in Task 2.)
4. With no tool armed, box-select and point-drag are unchanged. (Pinned: existing `box_drag_selects_entities_e2e`, `ctrl_click*` and point-drag tests keep passing — verification step, no new test.)
5. A line drag ending on an existing point attaches (shared endpoint, no duplicate). (Pinned: `drag_line_onto_existing_point_shares_it` in Task 2.)

---

### Task 1: Drag-to-draw for the Rectangle tool

**Files:**
- Modify: `crates/app/src/main.rs` (`pointer_press_at`, `pointer_move`, `pointer_release`, new `tool_drag_start: Option<(f64, f64)>` state; extract `complete_rectangle(first_corner_id, end_pos)`)
- Test: `crates/app/src/main.rs` `tests` module

**Interfaces:**
- Consumes: `add_point_snapped`, `Tool::Rectangle`'s click-path completion block (~line 888–917), `sketch_last_point`.
- Produces: field `tool_drag_start: Option<(f64, f64)>` (inited `None`); `fn complete_rectangle(&mut self, first: u32, end: (f64, f64))` — the click path's second-corner body, shared by click and drag.

- [ ] **Step 1: Write the failing tests** next to `rectangle_tool_two_corners_makes_constrained_rect`:

```rust
#[test]
fn drag_draws_rectangle() {
    // tool=Rectangle; press (10,10); move (30,20); move (60,30);
    // release: 4 points, 4 lines, 2 Horizontal + 2 Vertical, tool
    // disarmed (Tool::None).
}

#[test]
fn no_move_press_still_clicks() {
    // tool=Rectangle; press (10,10); release same: exactly one point
    // placed (the first corner), tool still armed, no lines.
}

#[test]
fn drag_rectangle_snaps_far_corner() {
    // An existing point at (60,30) (place one with the Point-less path:
    // draw a first rectangle, then start a second at (10,40) by click...
    // simpler: pre-seed via two clicks of an unrelated line);
    // drag a rectangle ending exactly on that point: the far corner
    // snaps — total points = first rect's 4 + 1 new (the drag's first
    // corner) and NO point at (10,40)-duplicate... assert: the completed
    // rectangle's far corner id == the existing point id.
}
```

(Exact seeding is the implementer's choice; the assertion pins "far corner shares the existing point".)

- [ ] **Step 2: Run the app tests to verify they fail**

Run: `cargo test -p app --bin cad-rs drag_draws no_move_press drag_rectangle_snaps`
Expected: FAIL (drag draws nothing today; press+release leaves no point).

- [ ] **Step 3: Implement** — press routing, `tool_drag_start`, move preview (reuse the rubber-band preview if it renders from `hover`; otherwise draw from `tool_drag_start`), release completion via `complete_rectangle`, click suppression on real movement.

- [ ] **Step 4: Run the app suite**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS — click-click rectangle tests unchanged.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: rectangle tool draws on drag, shared completion helper"
```

---

### Task 2: Attach-on-press + drag-to-draw for the Line tool

**Files:**
- Modify: `crates/app/src/main.rs` (`pointer_press_at`, `pointer_release` attach-start branch; line drag completion)
- Test: `crates/app/src/main.rs` `tests` module

**Interfaces:**
- Consumes: `tool_drag_start`, `complete_rectangle` (Task 1), `add_point_snapped`, `Tool::Line`'s click handler.
- Produces: attach-start behavior (press on an existing point with Rectangle/Line armed sets `sketch_last_point` and suppresses the gesture's click); line drag completion (`segment from press to release, both snapped`).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn line_click_at_existing_corner_attaches() {
    // Rectangle drawn (corner at 10,10); tool=Line; press on (10,10),
    // release (no move); click at (60,10): ONE line whose endpoint IS
    // the rectangle corner point (no duplicate point at the corner).
}

#[test]
fn line_drag_draws_segment() {
    // tool=Line; press (10,10); move; release (60,10): one segment,
    // 2 points, tool still armed (Line chains).
}

#[test]
fn drag_line_onto_existing_point_shares_it() {
    // Rectangle corner at (10,10); tool=Line; drag from (80,80)
    // releasing exactly on (10,10): the line's end point id IS the
    // rectangle's corner id (shared, no duplicate).
}

#[test]
fn rectangle_started_on_existing_corner_shares_it() {
    // Rectangle exists (corner 10,10); tool=Rectangle; press on
    // (10,10) (attach-start), drag to (90,50), release: 5 points total
    // (4 + 1 new far corner), the shared corner id appears in both
    // rectangles' adjacent lines.
}
```

- [ ] **Step 2: Run the app tests to verify they fail**

Run: `cargo test -p app --bin cad-rs line_click_at line_drag drag_line_onto rectangle_started_on`
Expected: FAIL.

- [ ] **Step 3: Implement** — the attach-start branch (press on point with Rectangle/Line armed → `sketch_last_point = Some(id)`, `drag_moved = true`), the line drag completion (snap both ends), and the no-move release semantics (nothing further; click suppressed).

- [ ] **Step 4: Run the app suite**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS — including the pre-existing line-tool chain tests.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: attach-on-press and drag-to-draw for the line tool"
```

---

### Task 3: Whole-workspace validation

- [ ] **Step 1:** `cargo test --workspace` — expected: all pass (283 + new).
- [ ] **Step 2:** `cargo clippy --workspace` — expected: 0 `warning:` lines on default targets.
- [ ] **Step 3:** Fresh reviewer over the whole branch (`git diff main...HEAD`) with the plan's Review Focus verbatim, one fix pass, then merge to `main` locally (standing rule), close the thread, move the card.
