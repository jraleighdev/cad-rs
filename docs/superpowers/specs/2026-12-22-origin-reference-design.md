# Sketch/Part Origin Reference — Design

Date: 2026-12-22 · Status: approved for planning

## Intent and why

The user has no reference to ground a part to. The solver already anchors
an origin point at the world center and supports constraints *to* it
(`ORIGIN_POINT` is accepted by `add_constraint`), but in the UI that origin
is invisible and unclickable — sketch geometry cannot be pinned to it. The
origin planes (XY/YZ/XZ squares) render behind View > Show planes, but they
are a toggleable backdrop, not a working reference.

## Goals

- Sketch mode: the workplane origin renders as a distinct point marker
  (visually different from drawn points) and participates in hover,
  selection, drag-to-solve, and draw-time snapping exactly like a drawn
  point, so `Coincident`/`Distance` constraints can anchor geometry to the
  part's world center.
- Orbit (3D) mode: a small origin marker (cross) is always visible at the
  world center, independent of the Show planes toggle.
- The origin cannot be deleted or dragged off-center; the solver already
  keeps it fixed (`remove_entity` retains it).

## Non-goals

- No new solver geometry or model changes — this is a UI-surface slice.
- No ground grid, no axis lines in orbit mode, no origin in the feature
  tree panel.
- Show planes toggle behavior is unchanged.

## Constraints

- `Selection::Point(u32)` already covers the origin id (100) with no enum
  change.
- `point_pos(ORIGIN_POINT)` already reads the origin's solved position.
- Existing origin-plane squares keep rendering as today.

## Approaches

1. **Pseudo-point surfaces (chosen)** — render and hit-test the origin by
   treating `ORIGIN_POINT` as an extra point in the paths that already loop
   `sketch.points` (markers, hover, press-drag pick, snap anchor). The
   solver's origin stays the single source of truth.
   Tradeoff: every consumer of "the sketch's points" must decide whether
   the origin is included; miss one and the origin behaves inconsistently
   there.
2. **Real origin point per sketch** — insert an actual `Point2` at the
   origin on sketch creation, force-coincident with the solver origin.
   Tradeoff: two sources of truth for the same location; serialization
   grows a point that isn't the user's; delete/remove paths must protect
   it everywhere.
3. **Visual-only marker** — draw the origin but keep it unpickable.
   Tradeoff: cheapest, but doesn't let the user ground anything — fails
   the why.

## Decided

Approach 1, with both surfaces the owner asked for: selectable/snap-to
origin in the sketch, and an always-on origin marker in orbit mode.

## Left to the builder

- Exact marker styling (distinct color, same size class as drawn points).
- Orbit-mode marker size; it must stay legible at the default camera
  radius (150 mm).
- Whether drag-to-solve on the origin is offered (it is fixed by the
  solver; dragging it should no-op rather than fighting the solve).
- Kittest/test seams for hover/select on the origin.
