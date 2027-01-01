# Sketch — constraints manual apply — design (short)

Date: 2026-12-31
Status: approved (short design approved in the Inbox 2026-12-31)
Board card: "Sketch - Contraints manual apply" (crd_01MB734KKCJST30QBERXXMTYFV)

## Intent and why

A user should be able to select geometry and apply a constraint to it from
the properties panel. Two of the three requested candidates already exist:
the panel offers **Coincident + Distance for two ctrl-clicked points**
(shipped with the dimensions slice, `constraints_for_selection`). The new
work: **Midpoint** (point + line) and **Center point** (point + circle/arc),
plus surfacing refusals that today vanish silently.

## Goals

- **Midpoint:** selecting a point and a line (either order) offers
  `SketchConstraint::Midpoint { point, line }` in the panel — the same
  solver-enforced tracking the drawing-time snap creates.
- **Center point:** selecting a point and a circle or arc (either order)
  offers a `Coincident` between the point and the shape's **center point**
  (the center is already a real sketch point registered by
  `add_circle`/`add_arc` — no new constraint type, solves natively).
- Selection-order normalization: point-first regardless of click order.
- Status labels describe the combos: "two points — Coincident or
  Distance", "point + line — Midpoint", "point + circle — center coincid".
- **Refusals surface:** applying a constraint whose `add_constraint`
  validation fails (e.g. Midpoint to the origin) shows a yellow
  status-line Warning instead of being silently swallowed.

## Non-goals (this change)

- No new constraint types (center = Coincident to the existing center
  point).
- No toolbar/keyboard changes — the panel stays the apply surface,
  matching the existing H/V/Add-Distance pattern.
- No deduping of identical constraints (the solver reports redundancy).

## Anti-goals (would make this a failure)

- A silent refusal (an applied constraint that fails validation with no
  user feedback).
- Breaking the existing two-point Coincident/Distance offers or the
  single-entity arms.

## Approaches considered

1. **Extend `constraints_for_selection` arms (chosen).** The panel's
   offer-builder already works this way for points/lines/arcs; two new
   normalized arms + label updates is the smallest change.
2. **A toolbar constraint picker with target-picking clicks.** Rejected:
   new tool state machine, conflicts with the one-shot tools; the panel
   pattern already handles multi-select.
3. **New `CenterPoint` constraint type mapping to a solver center call.**
   Rejected: the center is a real point — `Coincident` already expresses
   it and the solver supports it; a new type adds a variant, a solver
   mapping, and a match arm for zero behavioral gain.

## Constraints

- `add_constraint` validation is the authority (type checks included —
  a Midpoint line must be a Line; the origin is refused as a Midpoint
  point). The panel must not bypass it, and its errors must surface.
- The failed-solve write-back guard (a rejected value keeps the sketch's
  shape) applies to the re_solve after apply, as everywhere.

## Design (decided)

**`crates/app/src/main.rs`**

- `constraints_for_selection`: before the existing arms, build a
  **normalized view** of the selection (points first, then lines, then
  round shapes). New arms:
  - `[Point(a), Line(l)]` → `Midpoint { point: a, line: l }`;
  - `[Point(a), Circle(id)]` / `[Point(a), Arc(id)]` →
    `Coincident { a, b: <center point id> }` (center id read from the
    entity; existing two-point arm untouched — it already matches
    `[Point, Point]`).
- `sel_label`: the three combo strings.
- Apply path: the panel's button handler calls a new
  `apply_constraint(c) -> bool` that wraps `add_constraint`, sets
  `status_hint = Some((Warning, msg))` on `Err`, returns success; the
  panel re_solves only on success.
- Center id lookup: for `Circle { center, .. }` / `Arc { center, .. }`
  the entity's own center field — no new model API.

## Left to the builder

- Whether the normalization lives in a small `sorted_selection()` helper
  or inline matching (keep it small; tests pin behavior).
- Exact label wording (the three strings above are the spec).

## Tests

- Unit: `constraints_for_selection` offers Midpoint for
  `[Point, Line]` and `[Line, Point]` (order-normalized) with correct
  fields; offers center-Coincident for `[Point, Circle]`/`[Circle, Point]`
  and `[Point, Arc]`, with the entity's center id.
- Unit: applying the offered Midpoint solves with the point tracked at
  the line's midpoint.
- Unit: refusal surfaces — `apply_constraint` on an invalid constraint
  (Midpoint with the origin as point) leaves no constraint, sets the
  Warning hint.
- E2E (GPU harness, mirrors the panel-button pattern): two points
  selected → click the panel's "coincid" button → constraint added and
  solved.

## Validation (acceptance)

1. Ctrl-click a point and a line → panel shows "point + line — Midpoint";
   the Midpoint button appears; clicking applies, solve runs, dragging a
   line endpoint moves the point with the midpoint.
2. Ctrl-click a point and a circle → center-Coincident applies; the point
   snaps to the circle's center on solve.
3. Select the origin + a line → Midpoint apply → yellow status message,
   no constraint added.
4. Existing two-point and single-entity offers unchanged; full suite
   green; clippy 0; fresh branch review + one fix pass; merge to main per
   the standing rule.
