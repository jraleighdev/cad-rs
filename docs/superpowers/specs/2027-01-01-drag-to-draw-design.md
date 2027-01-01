# Drag-to-draw + attach-on-press — Design

Date: 2027-01-01
Status: approved (grill-me interview, thread msg_01MB78NQPMVNMWPJEX3BHQYHKK;
4 decisions settled on recommended answers, "Approved" confirms shared
understanding)

## Intent and why

User testing of constraints-manual-apply surfaced that geometry cannot
be attached or drag-drawn:

1. Dragging with the Rectangle tool armed draws nothing (the tool only
   receives click events; a real drag is swallowed by box-select and
   egui's no-click-after-move). Verified live: 0 points, 0 entities.
2. Starting a line at an existing rectangle corner is impossible: the
   press grabs the point (move-gesture wins) and the release leaves
   `drag_moved` up, so the click never reaches the tool.
3. The same press-grab swallow breaks rectangle-onto-rectangle
   attachment in the real UI (an earlier probe said it worked, but it
   drove the test-only `sketch_click` path, bypassing pointer_press).

## The rule (what was agreed)

While the **Rectangle or Line tool is armed, pressing anywhere means
"draw from here"**:

- Press on **empty space** → starts the shape there. A **drag**
  (press → move → release) draws it: a rectangle (first corner →
  opposite corner, live preview), or one **line segment** (start →
  end, snapping at both ends). Two separate clicks keep working exactly
  as today; a press-release without movement is still a click, so no
  zero-size shapes.
- Press on an **existing point** → snaps and attaches: the line starts
  at that point, the rectangle's first corner is that shared point.
  Dragging from it draws and attaches; clicking elsewhere completes.
- **Trade-offs accepted:** while a tool is armed you cannot move points
  (disarm with Esc or tool switch to move), and box-select is
  unavailable. With no tool armed, selecting, box-select, point-drag
  and resize behave exactly as today.

Non-goals: Arc, Polygon and the Point tool keep today's behavior (the
rule extends to them in a later pass if it feels right); no changes to
constraints, the solver, or the properties panel.

## Current state (what was read)

- `pointer_press_at` (app main.rs ~1454): grabs the nearest point
  (≤ 8 mm) for dragging; dimension-drag fallback; `box_select` when
  nothing grabbed; sets `drag_moved` from any of the three.
- `pointer_release` (~1567): finishes box-select (drag_moved gate),
  resets `dragging`/`dimension_dragging`; a point-grab release leaves
  `drag_moved` true — that is what swallows the following click.
- Click dispatch (~3343): `viewport.clicked() && !drag_moved` →
  `self.click(pos, ctrl)` → tool handlers (`sketch_click`).
- `Tool::Rectangle` (~884): first click stores `sketch_last_point`;
  second click creates the far corner via `add_point_snapped` (skipping
  the rectangle's own fresh corners), 4 lines + 2H/2V, one-shot disarm.
- `Tool::Line`: places/chains points via `add_point_snapped`.
- `add_point_snapped`/`nearby_point`: 8 mm snap incl. origin; skip list
  supported.
- Overlay re-renders per cursor move in tool chains (rubber band).

## Approach (chosen)

One gesture-arbitration change in the app layer, no model changes:

- `pointer_press_at`, tool armed (Rectangle | Line):
  - press on an existing point → attach-start (Rectangle:
    `sketch_last_point = Some(point)`; Line: same), `drag_moved = true`
    (suppresses box-select, grab, and the following click).
  - press on empty space → `tool_drag_start = Some(pos)`; no
    box_select; `drag_moved` stays false (so a no-move release still
    routes the click, preserving click-click).
- `pointer_move` with `tool_drag_start` → tool preview (rectangle
  rubber band / line segment), `drag_moved = true` on real movement.
- `pointer_release` with `tool_drag_start`: movement happened →
  complete the shape (rectangle via the same completion path the second
  click uses; line: start + `add_point_snapped(end)`), clear state,
  suppress the click. No movement → clear `tool_drag_start`, let the
  click route.
- Attach-start with no movement (press on a point, release): the shape
  start is already placed (first corner / chain start); the click stays
  suppressed; the next click/drag completes.
- The rectangle completion block is extracted into one helper shared by
  the click path and the drag path.

## What's left to the builder

RED tests: drag-rectangle draws 4 points/4 lines/2H+2V and disarms;
drag-line draws one segment; press-on-corner + click elsewhere attaches
(line and rectangle: no duplicate point); click-click unchanged;
press-release without movement places a corner without completing;
box-select still works with no tool armed. Preview rendering is
asserted only if the existing overlay tests make it cheap.
