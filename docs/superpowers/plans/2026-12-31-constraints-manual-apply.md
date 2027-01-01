# Constraints Manual Apply Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Select geometry, apply a constraint from the properties panel: Midpoint (point + line, either order) and Center point (point + circle/arc → Coincident to the shape's center point) join the existing two-point Coincident/Distance offers, and refusals surface as status-line Warnings instead of vanishing.

**Architecture:** Extend the panel's offer-builder (`constraints_for_selection`) with two mixed-selection arms using a point-first normalized view; route the panel's apply button through a new `apply_constraint` that maps `add_constraint` errors to a Warning status hint (re_solve only on success). Center needs no new constraint type — the center is already a real sketch point.

**Tech Stack:** Rust, egui panel, existing kittest e2e patterns.

**Spec:** `docs/superpowers/specs/2026-12-31-constraints-manual-apply-design.md` (approved 2026-12-31 in the Inbox)

## Global Constraints

- `add_constraint` validation is the authority (type checks included: a Midpoint line must be a Line; the origin is refused as a Midpoint point) — the panel must not bypass it, and its errors must surface.
- The failed-solve write-back guard applies to the post-apply re_solve.
- Existing offers unchanged: two-point Coincident/Distance, single-line H/V, two-line ∥/⊥/=/angle, single-arc Diameter.

## Review Focus

1. **A silent refusal** — any apply path still swallowing an `Err`. *(Pinned: Task 2, `refusal_surfaces_as_warning`; plus the Reviewer-check step greps that the panel's add call sites all route through `apply_constraint`.)*
2. **Selection order changes the offers** — `[Line, Point]` must offer Midpoint exactly like `[Point, Line]`. *(Pinned: Task 2, `midpoint_offer_order_normalized`.)*
3. **Center resolves to the wrong point** — Circle/Arc center ids must come from the entity itself. *(Pinned: Task 2, `center_offer_uses_entity_center`.)*
4. **A refused apply still re-solves and clobbers the refusal message** — re_solve must run only on success (the failed-solve hint would overwrite the refusal hint). *(Pinned: Task 2, `refusal_surfaces_as_warning` asserts the hint text survives.)*
5. **Existing offers regress** — two-point Coincident/Distance and line arms untouched. *(Covered: Task 2's offer tests assert them alongside the new arms.)*

---

### Task 1: Model — SketchError Display

**Files:**
- Modify: `crates/model/src/sketch.rs`

**Interfaces:**
- Consumes: `SketchError` (Debug-only today).
- Produces (Task 2 depends on): `impl std::fmt::Display for SketchError` — "unknown point" / "unknown entity" / "unknown constraint".

- [ ] **Step 1: Write the failing test** (in `crates/model/tests/part_validation.rs` or a new small test — placement: append to `crates/model/tests/midpoint.rs`, which already exercises `SketchError`)

```rust
#[test]
fn sketch_error_display_mentions_the_problem() {
    assert_eq!(model::SketchError::UnknownPoint.to_string(), "unknown point");
    assert_eq!(model::SketchError::UnknownEntity.to_string(), "unknown entity");
    assert_eq!(
        model::SketchError::UnknownConstraint.to_string(),
        "unknown constraint"
    );
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p model sketch_error_display`
Expected: FAIL — `` `SketchError` doesn't implement `Display` ``

- [ ] **Step 3: Implement** (beside the enum in `crates/model/src/sketch.rs`)

```rust
impl std::fmt::Display for SketchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SketchError::UnknownPoint => write!(f, "unknown point"),
            SketchError::UnknownEntity => write!(f, "unknown entity"),
            SketchError::UnknownConstraint => write!(f, "unknown constraint"),
        }
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p model` → PASS

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/sketch.rs crates/model/tests/midpoint.rs
git commit -m "model: Display for SketchError (refusal messages)"
```

---

### Task 2: App — offers, labels, apply path

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `SketchConstraint::Midpoint` (model), `SketchError` Display (Task 1); `constraints_for_selection`, `sel_label`, the panel's constraint-button handler.
- Produces: `ViewApp::apply_constraint(&mut self, c: model::SketchConstraint) -> bool` (true = added).

- [ ] **Step 1: Write the failing tests** (in `mod tests`)

```rust
fn app_with_point_and_line() -> (ViewApp, u32, u32, u32) {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    let p = app.sketch.add_point(10.0, 10.0);
    (app, a, b, p)
}

#[test]
fn midpoint_offer_order_normalized() {
    let (mut app, _a, _b, p) = app_with_point_and_line();
    let line = app.sketch.entities[0].id();
    app.selected = vec![Selection::Point(p), Selection::Line(line)];
    let offers = app.constraints_for_selection();
    assert!(
        offers.iter().any(
            |c| matches!(c, model::SketchConstraint::Midpoint { point, line: l } if *point == p && *l == line)
        ),
        "point-then-line offers Midpoint"
    );
    app.selected = vec![Selection::Line(line), Selection::Point(p)];
    let offers = app.constraints_for_selection();
    assert!(
        offers.iter().any(
            |c| matches!(c, model::SketchConstraint::Midpoint { point, line: l } if *point == p && *l == line)
        ),
        "line-then-point offers Midpoint too"
    );
}

#[test]
fn center_offer_uses_entity_center() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let c = app.sketch.add_point(10.0, 10.0);
    let circle = app.sketch.add_circle(c, 5.0);
    let q = app.sketch.add_point(60.0, 60.0);
    for order in [
        vec![Selection::Point(q), Selection::Circle(circle)],
        vec![Selection::Circle(circle), Selection::Point(q)],
    ] {
        app.selected = order;
        let offers = app.constraints_for_selection();
        assert!(
            offers.iter().any(
                |c| matches!(c, model::SketchConstraint::Coincident { a, b } if *a == q && *b == c_center)
            ),
            "point + circle offers Coincident to the circle's center"
        );
    }
}

#[test]
fn existing_offers_unchanged() {
    let (mut app, a, b, _p) = app_with_point_and_line();
    app.selected = vec![Selection::Point(a), Selection::Point(b)];
    let offers = app.constraints_for_selection();
    assert!(offers.iter().any(|c| matches!(c, model::SketchConstraint::Coincident { .. })));
    assert!(offers.iter().any(|c| matches!(c, model::SketchConstraint::Distance { .. })));
}

#[test]
fn applying_offered_midpoint_solves_and_tracks() {
    let (mut app, _a, _b, p) = app_with_point_and_line();
    let line = app.sketch.entities[0].id();
    let c = model::SketchConstraint::Midpoint { point: p, line };
    assert!(app.apply_constraint(c));
    assert!(matches!(app.sketch.solve(), model::SolveStatus::SolvedOk { .. }));
    let (x, _y) = app.sketch.point_pos(p);
    assert!((x - 25.0).abs() < 1e-6, "point tracked to the midpoint");
}

#[test]
fn refusal_surfaces_as_warning() {
    let (mut app, a, b, _p) = app_with_point_and_line();
    let line = app.sketch.entities[0].id();
    let origin = app.sketch.origin_point();
    let before = app.sketch.constraints.len();
    // Midpoint with the origin as the point is refused by the model.
    assert!(!app.apply_constraint(model::SketchConstraint::Midpoint { point: origin, line }));
    assert_eq!(app.sketch.constraints.len(), before, "nothing added");
    assert!(
        matches!(app.status_hint, Some((StatusSeverity::Warning, ref m)) if m.contains("origin")),
        "refusal surfaced on the status line"
    );
    let _ = (a, b);
}

// Panel end-to-end: two points selected, the panel's "coincid" button
// applies and solves (GPU harness, mirrors the variables-table pattern).
#[test]
fn panel_coincid_button_applies_e2e() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(1024.0, 768.0))
        .wgpu()
        .with_accessibility_check(false)
        .build_eframe(|_cc| {
            let mut app = ViewApp::default();
            app.enter_sketch();
            let a = app.sketch.add_point(0.0, 0.0);
            let b = app.sketch.add_point(50.0, 0.0);
            app.selected = vec![Selection::Point(a), Selection::Point(b)];
            app
        });
    harness.run();
    harness.get_by_label("coincid").click();
    harness.run();
    let app = harness.state();
    assert!(
        app.sketch.constraints.iter().any(|c| matches!(c, model::SketchConstraint::Coincident { .. })),
        "panel button applied the constraint"
    );
}
```

Note: in `center_offer_uses_entity_center`, bind the circle's center id
from `app.sketch` before the loop (the `c` point id) and use it in the
match — the plan's snippet names it `c_center` for clarity.

- [ ] **Step 2: Run tests to verify they fail**

Run: one filter per invocation (`midpoint_offer_order_normalized`, `center_offer_uses_entity_center`, `applying_offered_midpoint_solves_and_tracks`, `refusal_surfaces_as_warning`, `panel_coincid_button_applies_e2e`)
Expected: FAIL — `no method 'apply_constraint'`; the offer tests find no Midpoint/Coincident-to-center

- [ ] **Step 3: Implement in `crates/app/src/main.rs`**

- `constraints_for_selection`: insert BEFORE the `(first_line, second_line)` match (that match would otherwise offer H/V for a line+point selection):
```rust
// Mixed two-selection combos (order of click must not matter).
if self.selected.len() == 2 {
    let point_sel = self.selected.iter().find_map(|s| match s {
        Selection::Point(id) => Some(*id),
        _ => None,
    });
    if let (Some(p), Some(l)) = (point_sel, first_line) {
        return vec![model::SketchConstraint::Midpoint { point: p, line: l }];
    }
    let round = self.selected.iter().find_map(|s| match s {
        Selection::Circle(id) | Selection::Arc(id) => Some(*id),
        _ => None,
    });
    if let (Some(p), Some(r)) = (point_sel, round) {
        let center = self
            .sketch
            .entities
            .iter()
            .find_map(|e| match *e {
                model::SketchEntity::Circle { id, center, .. }
                | model::SketchEntity::Arc { id, center, .. } if *id == r => Some(center),
                _ => None,
            })
            .expect("round selection resolves to its entity");
        return vec![model::SketchConstraint::Coincident { a: p, b: center }];
    }
}
```
- `sel_label`: replace the `n if n >= 2` catch-all with a `2 =>` arm first:
```rust
2 => match (self.selected[0], self.selected[1]) {
    (Selection::Point(_), Selection::Point(_)) => "two points — Coincident or Distance",
    (Selection::Point(_), Selection::Line(_)) | (Selection::Line(_), Selection::Point(_)) => {
        "point + line — Midpoint"
    }
    (Selection::Point(_), Selection::Circle(_))
    | (Selection::Circle(_), Selection::Point(_))
    | (Selection::Point(_), Selection::Arc(_))
    | (Selection::Arc(_), Selection::Point(_)) => "point + circle — center coincid",
    _ => "multiple selected — box or click to change",
},
n if n >= 2 => "multiple selected — box or click to change",
```
(`Selection` is Copy — match by value.)
- Apply path (new method near `delete_selected`):
```rust
/// Apply a constraint from the panel; a refused one surfaces as a
/// Warning on the status line instead of vanishing. Returns success —
/// the caller re-solves only then (a failed solve's own hint must not
/// clobber the refusal message).
fn apply_constraint(&mut self, c: model::SketchConstraint) -> bool {
    match self.sketch.add_constraint(c) {
        Ok(_) => true,
        Err(e) => {
            self.status_hint =
                Some((StatusSeverity::Warning, format!("can't apply: {e}")));
            false
        }
    }
}
```
- Panel button handler: replace
`let _ = self.sketch.add_constraint(c); re_solve_needed = true;`
with `re_solve_needed = self.apply_constraint(c);`
- **Button label** (the panel's label match lacks a Midpoint arm — without
it an offered Midpoint hits `_ => continue` and renders no button):
```rust
model::SketchConstraint::Midpoint { .. } => "midpoint".to_string(),
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs` → PASS

- [ ] **Step 5: Reviewer-check sweep (review-focus pin)**

```bash
grep -n "add_constraint" crates/app/src/main.rs | grep -v "fn apply_constraint\|apply_constraint(c)\|tests"
```
Expected: no remaining unguarded panel apply sites (the drawing-time
`add_point_snapped` auto-coincident and the Dimension helper are separate
paths with their own handling — verify each remaining hit has explicit
error handling or is a test).

- [ ] **Step 6: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: panel Midpoint and Center offers with surfaced refusals"
```

---

### Task 3: Validation, review, merge

- [ ] **Step 1:** `cargo test --workspace`; `cargo clippy --workspace 2>&1 | grep -c "^warning"` = 0.
- [ ] **Step 2:** Fresh whole-branch reviewer subagent; one fix pass.
- [ ] **Step 3:** Merge to `main` locally (standing rule); close the thread, move the Board card to Done. Push only on explicit ask.
- [ ] **Step 4:** Manual acceptance (user): ctrl-click a point + a line → Midpoint button applies and tracks; point + circle → center coincid; origin + line → yellow refusal message.
