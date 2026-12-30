# Point-to-point dimensions — design (short)

Date: 2026-12-22
Status: approved (short design, no further review)
Board card: "Sketch Dimensions - Improvements" (crd_01MAGP689FYW4ZZF2HFXMKKT4F)

## Intent and why

You should be able to add a distance dimension between any two sketch
points — including points belonging to different entities (a line's
endpoint and a circle's center, say). Today "Add Dimension" only works on
a selected item (line/arc/circle) and ignores points entirely.

## What already exists (no model or solver work)

- `SketchConstraint::Distance { a, b, value }` takes any two point ids and
  solves (`crates/model/src/sketch.rs` ~76, solver mapping ~563). Points
  from different entities are just point ids.
- Line endpoints, circle centers, arc centers/ends are all real sketch
  points, clickable within the existing 8 mm pick radius
  (`hover_target`/`nearby_point`, `crates/app/src/main.rs` ~895).
- The Dimensions panel lists and edits any `Distance` constraint
  (`set_dimension` ~334 in the model, panel editing ~1397 in the app), so
  a new point-to-point dimension is editable with zero panel changes.
- Ctrl+click two points already works; the panel offers *Coincident* for
  that pair (~1067) — just not *Distance*.

So this is a UI-only change in `crates/app/src/main.rs`.

## Goals

- Dimension tool: arm "Dimension" from the toolbar/menu, click point A,
  click point B — a Distance dimension at the current measured size lands,
  and the tool disarms (one-shot like Line).
- Selection path: Ctrl+click two points; the panel offers Distance next to
  Coincident, and Add Dimension works on a two-point selection.
- Both paths share one helper: measure, add the constraint, re-solve.

## Non-goals (this change)

- No other dimension types between points (angle, point-to-line) —
  Distance only.
- No auto-adding of points: the tool dimensions *existing* sketch points.
  A click away from any point is ignored with a status hint.
- No solver or model changes.

### Amendment 2026-12-30 (requester, via plan review)

The original non-goal "no in-canvas dimension rendering" is overridden:
dimensions must render in the canvas — a connector line between what the
dimension measures plus the value label — or the user cannot see what a
dimension is connected to. This applies to all dimensions (line-length
Distance, Diameter, and the new point-to-point Distance), in both modes
(the overlay draws in both).

## Anti-goals (would make this a failure)

- A dimension silently created between the wrong points (e.g. snapping to
  a different point than the one highlighted).
- The two-point selection path breaking the existing Coincident offer.
- Dragging a dimensioned point not solving live like other dimensioned
  geometry (it already does via `Distance`; nothing to break).

## Approaches considered

1. **Both flows over one shared helper (chosen).** `Tool::Dimension` for
   the everyday click-click flow, plus the selection path extended. The
   helper (`add_distance_dimension(a: u32, b: u32)`) is the only shared
   code; each flow is a thin shell.
2. **Selection path only.** Rejected: a few lines smaller, but forces
   Ctrl+select and replaces the entity selection — the friction this
   request exists to remove.
3. **Dimension tool only.** Rejected: leaves the panel's two-point
   selection inconsistent (Coincident offered, Distance not).
4. **Generic "pick two things" dimension tool that also accepts
   lines/curves.** Rejected for now: every extra accepted target multiplies
   the point-resolution rules; the request asks for points. Extend later if
   wanted.

## Design (decided)

**Shared helper — `crates/app/src/main.rs`**

- `fn add_distance_dimension(&mut self, a: u32, b: u32)`: measure current
  distance via `point_pos`, `add_constraint(SketchConstraint::Distance {
  a, b, value })`, `re_solve()`, set a status line ("Distance added:
  <value>").

**Dimension tool**

- `Tool::Dimension` variant in `enum Tool` (~line 29); armed from the
  toolbar/menu next to Line/Circle (`arm_tool` ~482, `sketch_menu_action`
  ~1182).
- In `click()` (~548): first click captures `nearby_point(pos, &[])` into
  `sketch_last_point` (reusing the existing "first point" slot); if no
  point is near, a status hint and stay armed. Second click: if
  `nearby_point` finds a different point, call the helper and disarm; same
  point twice is ignored with a hint. Escape disarms (existing Escape
  handling).
- Toolbar/menu entry labeled "Dimension"; status line while armed: "click
  two points to dimension".

**Selection path**

- `constraints_for_selection` (~1067): the two-points arm returns
  `vec![Coincident, Distance { a, b, value: measured }]` — Distance at the
  current measured size, same convention the other offers use.
- `add_dimension_to_selection` (~1116): when the selection is exactly two
  `Selection::Point`s, build the same `Distance` (bypasses the single-item
  `match`). The existing "Add Dimension" button (~1505) then works for
  two-point selections with no UI change.

**Points that can be dimensioned**

- Any point in `sketch.points` plus the origin — i.e. exactly what
  `nearby_point` already snaps to. Line endpoints, circle/arc centers, arc
  ends all qualify for free.

## Left to the builder

- Whether the first-click capture reuses `sketch_last_point` or a small
  dedicated field (dedicated avoids odd interactions with polygon/arc
  staging; builder's call, keep it small).
- Exact status-line wording.
- Test placement follows existing `#[cfg(test)]` patterns: a model test is
  unnecessary (Distance is tested); app tests for (a) the tool adding a
  cross-entity Distance and disarming, (b) the two-point selection
  offering/adding Distance, (c) same-point-twice ignored.

## Validation (acceptance)

1. Arm Dimension, click a line's endpoint, then a different line's
   endpoint — a Distance dimension appears in the Dimensions panel at the
   current measured size; the tool disarms.
2. Same but second point = a circle's center — works identically.
3. Edit the value in the Dimensions panel — the geometry re-solves.
4. Ctrl+click two points — the panel offers Coincident and Distance;
   Add Dimension (or the Distance offer) adds it.
5. Clicking empty space with the tool armed gives a hint and the tool
   stays armed; Escape disarms.
6. Dragging one of the two points re-solves live against the dimension.
