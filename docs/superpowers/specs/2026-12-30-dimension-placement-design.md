# Dimension placement (offset + witness lines) — design

Date: 2026-12-30
Status: approved (requester, 2026-12-30 — after builder check and four interaction calls)
Board thread: "Point-to-point dimensions build" (msg_01MB4MFS43QQH9MV9C53EEBM0D)
Follows: 2026-12-22-point-to-point-dimensions (in-canvas dimension rendering, shipped).

## Intent and why

A dimension currently draws its connector directly between the measured
points, covering the geometry it measures (requester screenshot: the
violet connector and its "25.4" label sit exactly on the cyan line). The
user should be able to position the dimension away from the points — the
standard CAD affordance: thin **witness lines** from each measured point
out to an offset **dimension line**, arrowheads where they land, and the
label riding the dimension line. The user drags the dimension line to
place it; the offset persists in the part file.

## Goals

- Every `Distance` dimension (point-to-point and line-length) renders as:
  witness line from A to the offset foot, witness line from B to its
  foot, dimension line between the feet with arrowheads, and the value
  label just beyond the dimension line's midpoint.
- The user drags the dimension line (grab it or its label within the
  existing 8 mm pick radius) perpendicular to the measurement; the offset
  follows the cursor live while dragging and stays where dropped.
- The offset is signed (either side of the measured line) and stored on
  the constraint, so it round-trips through `.cadrs` and the dimension
  follows its geometry when the sketch re-solves (the offset stays
  perpendicular to the measured direction as it rotates).
- New dimensions start off the line: a small automatic offset, so the
  problem the request fixes doesn't reappear on creation.

## Non-goals (this change)

- Diameter dimensions keep their radius-line rendering; their placement
  story (inside/outside the circle) is different and not the line the
  requester pointed at. Same pattern later if wanted.
- No panel offset field (the requester picked drag-only over drag+field).
- No in-canvas dimension *editing* (changing the measured value stays in
  the panel).
- No model/solver behavior change: the offset is display-only — it never
  affects solving; the solver still sees plain values.

## Anti-goals (would make this a failure)

- Dragging a dimension moving the geometry (or re-solving at all).
- Point dragging broken by the new grab (drag-to-solve must keep working
  everywhere it works today).
- An offset that survives as the wrong side after the line rotates (the
  offset must be perpendicular to the current measured direction, not a
  world-space position).
- Old part files failing to load, or rendering differently after this
  change (offset defaults to 0 = today's on-the-line rendering).

## Constraints

- `SketchConstraint::Distance` gains `offset: f64` with
  `#[serde(default)]` — the same ride-on-the-constraint pattern as the
  variable tag (constraint indices shift on delete, so placement cannot
  live in an external map). Part version stays 1.
- The offset direction is derived at render time: unit normal of
  (b − a) in plane coordinates (rotate the measured direction 90°).
  Signed distance from the measured line; the foot of each witness line
  is A + n·o and B + n·o respectively.
- Canvas interaction reuses the existing state machine: press →
  `pointer_move` → `pointer_release` (the point-drag and box-select
  states live there). A new drag state `dimension_dragging:
  Option<u32>` (constraint index) rides beside them.
- The overlay upload gate must open while a dimension drag moves
  (per-frame re-upload), like the Dimension tool's rubber band.
- Rendering colors/labels: the witness/dimension geometry joins the
  violet dimension channel; the label keeps its violet projection.

## Approaches considered

1. **Offset on the constraint, canvas drag (chosen).** One signed number
   stored where the value already lives; drag computes the offset as the
   perpendicular projection of the cursor. Round-trips free, follows
   rotating geometry by construction.
2. **Offset in an external app-side map.** Rejected: app state is lost on
   reload (the offset would silently reset), and the constraint already
   carries per-dimension display data (`var`).
3. **Free two-handle placement (drag each witness foot independently).**
   Rejected: rotated witness lines are how you dimension angles — a
   different feature; perpendicular-only keeps the affordance simple and
   matches the parallel dimension line every CAD app draws.
4. **Panel offset field.** Rejected by the requester (picked drag-only).

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- `SketchConstraint::Distance { a, b, value, var, #[serde(default)]
  offset: f64 }` — signed perpendicular distance from the measured line
  to the dimension line, in mm. `0.0` (or absent in old files) renders
  exactly as today.
- `set_dimension_offset(&mut self, index: u32, offset: f64) ->
  Result<(), SketchError>` — parallel to `set_dimension`; non-Distance
  constraint → `Err(UnknownConstraint)`.
- Solver mapping and `set_dimension` ignore `offset` (display-only).

**Rendering — `crates/app/src/main.rs` (`sketch_segments`, `dimension_labels`)**

- Direction `d = normalize(b − a)`; normal `n = (−d.y, d.x)` (rotate 90°,
  consistent left-hand side for positive offsets).
- **Offset 0 renders exactly as today**: plain connector between the two
  points, label at the connector midpoint — no witness lines, no
  arrowheads, no label push. This is what keeps the old-files promise
  literal (old files carry offset 0). Non-zero offsets get the full
  treatment below.
- Witness lines: A → A + n·o (overshoot 2 mm past the foot, standard),
  B → B + n·o.
- Dimension line: (A + n·o) → (B + n·o), with arrowheads at both ends
  (two short strokes per end angled ~30° inward, ~4 mm).
- Degenerate measured line (a and b coincide within 1e-6): no witness or
  dimension line (no direction); label renders at the point.
- Label anchor: midpoint of the dimension line, pushed a further 4 mm
  along n, so the text sits clear of the line.
- The Dimension tool's rubber-band preview (violet) is unchanged.
- Hover highlight: a dedicated `dimension_highlight` pipeline + buffer
  (lighter violet), mirroring the dimension channel — the highlight
  channel cannot be reused (the dimension pipeline draws last, opaque,
  so it would repaint over anything the highlight channel drew).

**Interaction — `crates/app/src/main.rs`**

- `ViewApp.dimension_dragging: Option<u32>` (constraint index), cleared
  by the same tool-state clearers (`arm_tool`, `cancel_tool`,
  `new_part`) and by `open_from_path` (which also clears the existing
  drag states).
- Grab (press): entity/point picks come **first**; a dimension grab is
  the fallback when nothing else is within 8 mm. This keeps old files
  (offset 0, dimension line coincident with the geometry) selectable
  exactly as today — and for off-line dimensions (the normal case) no
  entity is near the dimension line, so the grab just works. Pick shape:
  point-to-segment distance from the press to the dimension line
  (`dist_point_segment` exists), not perpendicular-to-infinite-line.
- **The label is a grab target too**: the projected label anchor in
  screen pixels is checked alongside the line — a press within ~12 px of
  the anchor grabs the dimension (pixel radius because the label lives
  in screen space; the line stays in plane-mm). Whichever hits first.
- Grab suppresses box-select and the drop click: a press that grabs a
  dimension does not start a rubber band, and the drag marks
  `drag_moved` so the release neither selects nor clears.
- Drag (`pointer_move` while grabbing — the move gate checks
  `dimension_dragging` too): `offset = dot(cursor − A, n)` using the
  constraint's current points; set it via `set_dimension_offset`, mark
  `sketch_dirty` (which alone re-opens the upload gate — no extra gate
  clause), mark `part_dirty` (document change). No `re_solve` —
  display-only.
- Release: clear `dimension_dragging`.
- Hover: a separate dimension-hover check (contained — it does not
  extend `hover_target`/`Selection`, so `try_select` and box-select
  machinery are untouched); a hovered dimension line renders through the
  `dimension_highlight` pipeline.

**Panel offer** — the two-point Distance offer (and the "dist" button)
carries the default offset 12.0, so panel-created dimensions also start
off the line, same as tool-created ones.

**Compile fallout (bead 1 enumerates)** — `Distance` gains a field:
the destructure in the panel row (`Distance { a: pa, b: pb, value, var }`)
needs `..`; constructions at `add_distance_dimension`,
`constraints_for_selection`'s two-point offer, `add_dimension_to_selection`,
and every fixture in `crates/model/tests/{part_file,roundtrip,variables}.rs`
gain `offset: 0.0` (tests) / `12.0` (user-created dimensions).

**Persistence**

- The offset serializes with the constraint (serde); old files default
  to 0.0 and render as today. `add_distance_dimension` sets a default
  offset of **12.0 mm** on the +normal side, so new dimensions start off
  the line.

## Tasks and beads (the break-up)

1. **Bead — Model + rendering:** `offset` field + `set_dimension_offset`
   + serde round-trip (old files load with offset 0); witness-line /
   dimension-line / arrowhead geometry in `sketch_segments`; label anchor
   past the line; degenerate guard; default offset on
   `add_distance_dimension`.
2. **Bead — Interaction:** grab/priority over point-drag, live offset
   while dragging (projection pinned by test), release, hover highlight,
   upload gate, `part_dirty`/no-`re_solve` semantics.

## Left to the builder

- Exact arrowhead geometry (angle/length) — small and visual.
- Exact default offset value (12 mm) and label clearance (4 mm).
- Test placement per existing patterns (model serde tests in
  `crates/model/tests/`, interaction tests in `main.rs`'s module).

## Validation (acceptance)

1. Create a point-to-point dimension — it starts off the measured line
   with witness lines and arrowheads; the label sits clear of the line.
2. Drag the dimension line to the other side — it follows the cursor,
   lands where dropped, geometry untouched.
3. Save and reload — the placement survives; an old (pre-offset) file
   loads and renders exactly as it did before this change.
4. Edit the dimension's value in the panel — geometry re-solves, the
   dimension line stays perpendicular at the same offset.
5. Drag a point — point drag-to-solve still works; a press near the
   dimension line grabs the dimension, not the point beneath it.
