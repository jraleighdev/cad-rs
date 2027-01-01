# Selection Hitbox improvements — Design

Date: 2027-01-01
Status: approved (Inbox thread msg_01MB7NSGCCG646FSZ5Y7X8PZJN; approach B
picked, confirmed twice with a screenshot showing hover activating far
off the drawn line)

## Intent and why

Picking uses one fixed radius — 8 mm — for everything: points, the
origin, lines, circles, arcs, the point-drag grab, and drawing snap.
The hitbox is a fat invisible band around every edge, far wider than
the drawn line, so in a dense sketch a click meant for one thing lands
on another and hover activates far off the geometry. Accuracy must
scale with what the user *sees*, which is pixels, not millimeters.

## Current state (what was read)

- `hover_target` (app main.rs ~1827): `const HOVER = 8.0` mm for all
  candidates; nearest wins, ties favor points (considered first).
- `pointer_press_at` (~1460): `const GRAB = 8.0` mm for the point-drag
  press; it receives `screen: Option<egui::Pos2>` and the viewport
  `rect`.
- `nearby_point_dist` (~1592): `const SNAP = 8.0` mm — the drawing snap
  (attach) — deliberately stays plane-mm (attaching must stay generous
  at any zoom; non-goal to change it).
- Dimension-label pick (~2252): already picks in **projected screen
  pixels** — the projection machinery this slice reuses exists.
- Camera: orbit (`radius` 0.5–2000, yaw/pitch); the plane is viewed
  tilted, so px-per-mm varies slightly across the plane — measured at
  the cursor, not globally.

## Approach (chosen)

**B — zoom-aware pixel radii.** The pick radius is defined in screen
pixels and converted to plane units at the cursor:

- **Entities (lines/circles/arcs): 6 px.**
- **Points (incl. origin) and the point-drag grab: 10 px** (small
  targets keep generosity; the grab and hover agree so what you hover
  is what you grab).
- **Drawing snap: unchanged at 8 mm.**

Conversion: `px_per_mm` is measured at the cursor by projecting two
plane points 1 mm apart through the same projection the label pick
uses (builder's choice on the exact helper; it must account for the
tilted plane). The dispatch computes the two radii once per frame and
passes them down; `pointer_press_at` already receives `screen` + `rect`
and can compute its own.

Rejected: tiered fixed mm radii (A) — in the user's own sketch two
edges sit closer together than any useful mm radius; zoom-blindness is
the disease. Configurable radii (settings) — nobody asked to tune it.

## Goals

- Hover/select/activate only when the cursor is on (or a hair off) the
  drawn geometry, at any zoom.
- Points stay easier to grab than edges (10 px vs 6 px).
- Drag-grab matches hover (hover a point → press grabs that point).
- Drawing snap (attach) unchanged at 8 mm.

## Non-goals

- Changing the drawing snap radius.
- Box-select, dimension-label picking, or the properties panel.
- A settings knob for the radii.

## What's left to the builder

- The px↔mm helper (pointer: label-pick projection at ~2252).
- Existing mm-based picking tests (hover radius, "click 5 mm off the
  line" etc.) need re-deriving against the pixel radii — assert
  behavior through the shared helper, not constants.
- An e2e or unit pin for the headline case: two edges closer together
  than the old 8 mm radius, cursor between them, nearest wins and a
  click clearly off both edges picks nothing.
