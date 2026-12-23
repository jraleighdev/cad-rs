# Sketch midpoint selection — design

Date: 2026-12-22
Status: awaiting approval
Board card: "Sketch - Mid point" (crd_01MAGNR4769ZTPP7EC88Z16RKP)

## Intent and why

When sketching, a user should be able to attach new geometry to the midpoint
of an existing line. Midpoints are invisible by default; when the cursor
comes within the existing snap radius, the midpoint marker appears and the
click snaps to it, adding a midpoint constraint. This is the standard CAD
affordance (SolidWorks/Onshape show a midpoint marker near line centers) and
it completes the point-snapping story: today only real points and the origin
are snap candidates.

## Goals

- Hovering near a line's midpoint during drawing shows a midpoint marker
  (distinct visual from the endpoint cross — a small triangle).
- Clicking while drawing near a midpoint places the new point there and
  constrains it: `SketchConstraint::Midpoint { point, line }`.
- The constrained point *tracks* the midpoint: move either endpoint of the
  line and the midpoint point follows (solver enforced, not a one-time copy).
- Existing midpoint constraints display in the constraints list (as
  "midpoint"), and deleting the line takes the constraint and its point
  with it, consistent with today's delete semantics.

## Non-goals (this change)

- No midpoint snapping for arcs or circle quadrants/centers — arcs are a
  natural follow-up but touch sweep math (CCW storage convention); keep v1
  to lines.
- No midpoint as a *selection* target: clicking near a midpoint in select
  mode still selects the line (or nothing). Midpoints participate only in
  drawing-time snapping and never appear in select mode.
- No dragging a midpoint marker directly (dragging the constrained point
  already works through the normal point-drag path).

## Anti-goals (would make this a failure)

- A "coincident" hack that pins the new point to the midpoint's *position*
  at creation time: it would silently stop tracking when the line moves.
  The constraint must be midpoint-of-line, solver enforced.
- Making midpoints always visible, or visible in select mode — the request
  is explicitly proximity-revealed and drawing-time only.

## Approaches considered

1. **Virtual midpoint + new constraint (chosen).** The midpoint is computed
   from current geometry, never stored. A new
   `SketchConstraint::Midpoint { point, line }` maps to the vendored
   solver's existing `SLVS_C_AT_MIDPOINT` type (point in `ptA`, line in
   `entityA`, as `Slvs_Midpoint` in `third_party/libslvs/src/lib.cpp`
   builds it). Snap candidates and hover rendering treat it like the
   origin: a virtual point computed on the fly. Tracks correctly, no new
   stored geometry, solver support already exists.
2. **Materialize the midpoint as a real point + Coincident.** Rejected: a
   `Coincident { a, b }` between two *points* pins them together but gives
   the line no pull on the point — moving the line's endpoints leaves the
   "midpoint" point behind. Would need extra machinery to re-anchor and
   would clutter the points list with derived geometry.
3. **Point-on-line + EqualLength to both halves.** Rejected: two
   constraints and two extra points per midpoint; fails
   over/under-constraint edge cases the single native midpoint type
   already handles.

## Constraints

- Solver radius/UX constants stay consistent: the 8 mm snap/hover radius
  used everywhere else (`nearby_point`, `hover_target`, `Tool::Polygon`
  CLOSE) applies to midpoints too.
- The vendored solver's C++ sources already include the midpoint
  equation (`constrainteq.cpp`, `Type::AT_MIDPOINT`); only the safe
  wrapper in `crates/solver/src/lib.rs` needs the new function.
- The model validates constraints on `add_constraint`; a Midpoint variant
  must validate that `point` is a known point and `line` is a known line
  entity, and be added to every exhaustive `match` over
  `SketchConstraint` (constraint dropping, solver mapping, UI labeling).

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- Add variant: `SketchConstraint::Midpoint { point: u32, line: u32 }`.
- `add_constraint` validation: `known(self, point) && known_line(self, line)`.
- Every exhaustive match on `SketchConstraint` gains the new arm:
  constraint-drop bookkeeping (`drop_constraints_referencing` — a Midpoint
  references a point and a line), solver mapping, and UI label "midpoint".
- Not dimensionable (goes in the `set_dimension` fallback).

**Solver — `crates/solver/src/lib.rs`**

- Add `const C_AT_MIDPOINT: i32 = 100018;` and
  `add_constraint_at_midpoint(&mut self, h, workplane, point, line)`
  filling `pt_a: point, entity_a: line` (mirroring `Slvs_Midpoint`'s
  field layout).
- `crates/model`'s solve path maps `SketchConstraint::Midpoint { point,
  line }` to that call with the sketch's workplane.

**App — `crates/app/src/main.rs`**

- Virtual midpoint candidates: when collecting snap/hover candidates,
  for every line entity also consider `((a + b) / 2)` as a candidate at
  distance `|cursor − midpoint|`, tagged as midpoint. Only within the
  8 mm radius. Real points and the origin win ties (they are closer to
  the cursor by definition of nearest-wins).
- Visibility rule: a midpoint marker renders **only** when the cursor is
  within the radius (the same condition that makes it a snap candidate) —
  nothing renders when the cursor is far or when not in a drawing tool.
- Click behavior during drawing: `add_point_snapped` extends to midpoint
  candidates — place the new point at the midpoint, add
  `Midpoint { point, line }` instead of `Coincident`. Skip-list semantics
  (a rectangle's own fresh corners, polygon's last vertex, arc start)
  apply unchanged. Midpoints only exist for committed lines, so a shape
  being drawn can never midpoint-snap to itself.
- Rendering: midpoint marker drawn on the sketch plane as a small
  triangle centered on the midpoint (distinct from the 5 px cross used
  for point hover), via the existing `push_plane_*` helpers.

## Left to the builder

- Exact marker size/shape constants (triangle ~ same visual weight as the
  existing point hover cross; a one-line constant).
- Whether the midpoint candidate list is built in `nearby_point` (snap)
  and `hover_target` (hover) separately or through one shared iterator —
  builder's call, keep it small.
- Test placement follows the existing inline `#[cfg(test)]` pattern in
  `main.rs` (see `auto_coincident_when_drawing_near_existing_point`,
  `snap_draw_to_origin`).

## Validation (acceptance)

1. Draw a line; start drawing a second line near the first's midpoint —
   marker appears only when close; clicking places the start point at the
   midpoint with a Midpoint constraint (visible in the constraints list).
2. Drag an endpoint of the constrained line — the constrained point stays
   at the midpoint (solve keeps it there).
3. Delete the constrained line — the point and Midpoint constraint go with
   it (same semantics as endpoint coincidence).
4. In select mode, clicking exactly on a midpoint never selects a
   phantom point — the line selects, or nothing.
5. Solver reports solved/inconsistent correctly when a Midpoint conflicts
   with other constraints (e.g. midpoint + Horizontal from that point).
