# Zoom-aware Pick Radii Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hover, selection and the point-drag grab use screen-pixel radii (entities 6 px, points 10 px) converted to plane units at the cursor — the hitbox matches what you see at any zoom; drawing snap stays 8 mm.

**Architecture:** One new helper measures px-per-mm at a plane position by projecting two points 1 mm apart through the same projection the dimension-label pick uses; the frame dispatch computes the two pick radii once and passes them into `hover_target`; `pointer_press_at` (already holding `screen` + `rect`) computes its own grab radius. Drawing snap untouched.

**Tech Stack:** Rust, `crates/app` (egui, camera projection), kittest GPU e2e where the full input path matters.

**Spec:** `docs/superpowers/specs/2027-01-01-selection-hitbox-design.md`

## Global Constraints

- Entity pick = 6 px; point pick AND point-drag grab = 10 px (hover and grab must agree).
- Drawing snap (`nearby_point_dist`, `midpoint_snap_at`) stays 8 mm — untouched.
- Tie-break stays nearest-wins, ties favor points (considered first).
- Radii are measured in pixels and converted at the cursor (the plane is viewed tilted; do not use a single global scale).
- clippy `--workspace` default targets: 0 warnings (3 pre-existing test-only warnings under `--all-targets` are allowed).

## Review Focus

1. Hover and grab must agree — a point you hover is a point a press grabs. (Pinned: `hover_grab_radii_agree` in Task 1.)
2. The headline dense case: two edges closer than the old 8 mm radius, cursor between them → nearest wins; a click clearly off both edges (inside the old radius) picks nothing. (Pinned: `dense_edges_pick_nearest_and_off_picks_nothing` in Task 2.)
3. The conversion must track zoom — the same mm offset picks at one zoom and not at another. (Pinned: `pick_radius_tracks_zoom` in Task 1.)
4. Points stay easier to grab than edges at the same cursor position (10 px vs 6 px). (Pinned: `point_beats_edge_outside_its_pixel_band` in Task 2.)
5. Drawing snap unchanged — attach still works from 8 mm away. (Pinned: existing snap tests keep passing; verification step, no new test.)

---

### Task 1: The px↔mm helper and pixel-radii picking

**Files:**
- Modify: `crates/app/src/main.rs` (helper near the label-pick projection; `hover_target` gains radius parameters; dispatch computes them; `pointer_press_at` grab radius)
- Test: `crates/app/src/main.rs` `tests` module

**Interfaces:**
- Consumes: the label-pick projection (~main.rs:2252), `Camera`, viewport `rect`.
- Produces: `fn px_per_mm_at(&self, pos: (f64, f64), rect: egui::Rect) -> f64`; `fn pick_radii_mm(&self, pos, rect) -> (f64 /*entity*/, f64 /*point*/)` (6 px / 10 px converted); `hover_target(&self, pos, entity_mm: f64, point_mm: f64)`; `pointer_press_at` grab radius = point radius.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn pick_radius_tracks_zoom() {
    // Same mm offset from a line: inside the pixel band at close zoom,
    // outside it at far zoom (the old fixed mm radius could not tell
    // the two apart).
}

#[test]
fn hover_grab_radii_agree() {
    // A point hovered at the pixel band's edge is also grabbed by
    // pointer_press_at at that position (same 10 px radius).
}
```

(Existing mm-based picking tests — "click 5 mm off the line", the 8 mm radius pins, snap tests — are updated to the pixel-derived radii in this task, computing expectations through the shared helper.)

- [ ] **Step 2: Run the app tests to verify they fail**

Run: `cargo test -p app --bin cad-rs pick_radius hover_grab`
Expected: FAIL (helper does not exist).

- [ ] **Step 3: Implement the helper + conversions**, thread the radii through `hover_target`'s callers (`try_select`, press hover checks, dimension-grab fallback ordering), and set the grab radius to the point radius.

- [ ] **Step 4: Run the app suite**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS — snap tests unchanged.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: zoom-aware pixel pick radii (entities 6px, points 10px)"
```

---

### Task 2: The dense-sketch pins

**Files:**
- Modify: `crates/app/src/main.rs` `tests` module

**Interfaces:**
- Consumes: `hover_target(pos, entity_mm, point_mm)` (Task 1).
- Produces: no new names — behavior pins only.

- [ ] **Step 1: Write the failing-behavior pins** (they should PASS after Task 1 — write them to catch regressions; if one fails, Task 1 has a bug):

```rust
#[test]
fn dense_edges_pick_nearest_and_off_picks_nothing() {
    // Two parallel edges 2 mm apart; cursor between them -> nearest;
    // cursor 5 mm off both (inside the old 8 mm) -> no pick at the
    // default camera.
}

#[test]
fn point_beats_edge_outside_its_pixel_band() {
    // A point 4 mm off an edge (inside the old entity radius, outside
    // the new one): hovering the edge's midpoint selects the EDGE, not
    // the far point.
}
```

- [ ] **Step 2: Run the app suite**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: dense-sketch pick pins for pixel radii"
```

---

### Task 3: Whole-workspace validation

- [ ] **Step 1:** `cargo test --workspace` — expected: all pass (292 + new).
- [ ] **Step 2:** `cargo clippy --workspace` — expected: 0 `warning:` lines on default targets.
- [ ] **Step 3:** Fresh reviewer over the whole branch (`git diff main...HEAD`) with the plan's Review Focus verbatim, one fix pass, then merge to `main` locally (standing rule), close the thread, move the card.
