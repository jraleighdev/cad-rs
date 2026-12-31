# Circle/arc dimension rendering and placement — design

Date: 2026-12-30
Status: approved (requester, 2026-12-30 — after builder check and three interaction calls)
Board thread: "Point-to-point dimensions build" (msg_01MB4MFS43QQH9MV9C53EEBM0D)
Follows: 2026-12-30-dimension-placement (offset + witness lines for Distance; shipped).

## Intent and why

Linear dimensions now render off-line with witness lines, arrowheads, and
a draggable, persistent placement. Circle and arc dimensions (the
`Diameter` constraint, offered on circles and arcs alike) still render
the old way: a fixed center→edge radius line along +u with the ⌀ label
inside the circle — it never moves and sits on the geometry (requester
screenshot: the square's 25.0 dims look right; the circle's ⌀26.4 does
not). Circles and arcs should get the same treatment: placed, draggable,
persistent.

## Goals

- **Circles**: the dimension renders as an angled diameter line through
  the circle's center — from one side of the circle to the other, with
  arrowheads ON the circle at both ends — and the ⌀ label just outside
  the circle at the end of the line.
- **Arcs**: the dimension renders as a radius leader — a line from
  outside pointing at the arc, arrowhead on the arc, with the **R**
  label (radius = value/2) beside the arrow, outside the geometry.
- **Drag rotates**: grabbing the dimension line/leader or its label and
  dragging rotates it around the center (the cursor's angle from the
  center). The angle is stored on the constraint and round-trips through
  `.cadrs` like the Distance offset does. For arcs, the attach angle
  clamps into the arc's sweep so the arrow always lands on the arc; the
  clamped angle θ′ drives the whole rendering (attach point, leader,
  arrow, label anchor) — the leader never detaches from the attach
  point.
- Hover highlight and grab priority reuse the placement machinery
  (point picks first, dimension grab as fallback); **hover uses the same
  pick rules as the grab** (line + label) — one rule for every
  dimension, linear included.
- On press, point picks come first; a dimension grab is the fallback.
  Entity selection is a click-time behavior and is suppressed for the
  press that grabbed a dimension (the grab-wins call) — so pressing near
  an arc's arrow rotates the leader rather than selecting the arc, and
  pressing near a circle's center point drags the point (the center is a
  real, draggable point; the dimension line is grabbable along its two
  outer halves and via the label).

## Non-goals (this change)

- No new constraint types: Diameter stays the (only) dimension for
  circles and arcs; the R label is a rendering of value/2, not a new
  radius constraint.
- No distance-from-point-to-circle dimensions.
- No Diameter placement offset field (the angle IS the placement).
- No solver change: the angle is display-only.

## Anti-goals (would make this a failure)

- Dragging a circle/arc dimension moving geometry or re-solving.
- An arc's arrow landing off the arc's sweep (outside the drawn arc).
- Old part files failing to load.
- The label colliding with the geometry it labels (the label must sit
  outside the circle/arc).

## Constraints

- `SketchConstraint::Diameter` gains `angle: f64` (degrees, counterclockwise
  from +u, in the sketch plane) with `#[serde(default)]` — same
  ride-on-the-constraint pattern as `offset`/`var`. `PART_VERSION` stays 1.
- Rendering derives positions at draw time from the current geometry
  (center, radius) and the stored angle, exactly like the Distance
  offset derives from the current b−a — rotation-safe by construction.
- The drag reuses the placement state machine: `dimension_dragging`
  (constraint index), grab fallback after entity/point picks, grab
  suppresses box-select and the drop-click, display-only (sketch_dirty +
  part_dirty, never re_solve). The drag math branches: Distance →
  perpendicular projection (today); Diameter → angle = atan2(cursor −
  center).
- `dimension_feet`-style pick geometry: the Diameter's pick segment is
  its rendered line (through the center for circles; the leader for
  arcs), so the line and label grabs keep working.

## Approaches considered

1. **Angled-through-center for circles, radius leader for arcs (chosen by
   the requester).** One `angle` field drives both; each rendering is a
   small pure function of (center, radius, angle). Consistent placement
   story, drafting-correct arc convention.
2. **One ⌀ rendering for both.** Rejected by the requester: arcs read
   better with R.
3. **Leader with elbow landing.** Rejected: a second visual language
   beside the witness-line dims.
4. **Radius line, only made draggable.** Rejected: keeps the label inside
   the geometry — the problem this feature exists to fix.

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- `SketchConstraint::Diameter { circle, value, #[serde(default)] var:
  Option<String>, #[serde(default)] angle: f64 }` — degrees, CCW from +u
  in the sketch plane.
- `set_dimension_angle(&mut self, index: u32, angle: f64) -> Result<(),
  SketchError>` — parallel to `set_dimension_offset`; non-Diameter →
  `Err(UnknownConstraint)`.
- `set_dimension` and the solver mapping ignore `angle` (display-only).

**Rendering — `crates/app/src/main.rs` (`sketch_segments`, `dimension_labels`)**

- Geometry helper `diameter_target(circle) -> Option<((cu, cv), r)>`
  already resolves circles and arcs (center + radius); reuse. The
  arrowhead strokes — inline in the Distance arm today — get extracted
  into a small `push_arrowhead(segs, tip, direction)` helper used by
  both arms.
- **Circle (angle θ):** attach points at center + r·(cos θ, sin θ) and
  center − r·(cos θ, sin θ); segment between them; arrowheads at both
  attach points pointing outward along the line (two ~4 mm strokes, ~30°
  to the line). Label anchor: attach point + 4 mm further along the line
  direction (outside the circle).
- **Arc (angle θ):** attach point at center + r·(cos θ, sin θ), **clamped
  into the arc's sweep** (the arc's start/end angles from `arc_points`;
  if θ falls outside the sweep, clamp to the nearer sweep end — exact
  ties go to the sweep's end angle). The clamped angle θ′ drives the
  whole rendering. Leader: from center + (r + 10 mm)·(cos θ′, sin θ′)
  down to the attach point; arrowhead at the attach point pointing
  inward. Label anchor: just past the outer end of the leader (+2 mm),
  text `R{value/2:.1}`.
- New constraints start at angle 0.0 (serde default; consistent story).
- Old files (angle 0): the circle line points along +u — same
  information as today's radius line, now placed outside per the
  approved approach. **This intentionally changes how old Diameter dims
  look** (they gain the outside placement); flagged in the approaches.
- Degenerate circle or arc (radius 0): no line, label at the center.
- The panel's constraint list keeps its "⌀" label for all Diameter
  constraints (it names the constraint type; the canvas shows R for
  arcs).
- Compile ripple: all `Diameter { … }` literal sites gain `angle: 0.0`
  (serde defaults cover old files, not struct literals); the arc label
  test's "⌀50.0" becomes "R25.0".

**Interaction — `crates/app/src/main.rs`**

- The grab fallback (`begin_dimension_drag`) extends to Diameter
  constraints: pick segment = the rendered line (through-center line for
  circles, leader for arcs) with the same ≤ 8 mm point-to-segment rule;
  label pick as today (≤ 12 px from the projected anchor). An internal
  tag distinguishes Distance (offset drag) from Diameter (angle drag):
  `dimension_dragging: Option<u32>` stays the state; the constraint
  variant at move time selects the math.
- Drag (pointer_move, dimension branch): Distance → perpendicular
  projection (today); Diameter → `angle = atan2(cursor − center)` in
  degrees, normalized to [0, 360). Display-only (sketch_dirty +
  part_dirty, never re_solve) — same as the offset drag.
- Hover: the same pick rules route the hovered dimension's segments into
  the highlight channel (works for the new Diameter renderings too).

**Persistence**

- The angle serializes with the constraint (serde default 0.0); old
  files load with angle 0 and render per the approved new form.

## Left to the builder

- Exact label-clearance distances (4 mm/2 mm/10 mm) — visual, keep the
  existing constants' style.
- Arc sweep clamping: which end wins on an exact tie — pick one and
  test it.
- Test placement per existing patterns (model serde in
  `crates/model/tests/variables.rs`-style strip-and-reload; rendering and
  interaction in `main.rs`'s module).

## Validation (acceptance)

1. A circle with a Diameter dimension renders a ⌀ line through the
   center with arrows on the circle and the label outside.
2. An arc with a Diameter dimension renders an R leader with the arrow
   on the arc, label outside; the attach point stays inside the arc's
   sweep.
3. Dragging rotates the line/leader around the center; geometry and
   solve status untouched; the angle persists on save/reload.
4. Old files load (angle 0) and render in the new placed form.
5. Grab priority, box-select suppression, hover highlight behave exactly
   as they do for linear dimensions.
