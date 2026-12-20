# App Layout — Shell First

Date: 2026-12-20 · Status: draft for approval

## Intent

Give cad-rs a real CAD-app layout: menu bar, context-aware toolbar, left
Feature Tree panel, center viewport, right properties panel. The shell is
built first over the current single-sketch model; the document model
(part → features → sketches → solid operations) is a follow-up the shell
is shaped to receive.

## Why

Today the UI is one crammed toolbar row plus a floating Dimensions window
over the viewport. The owner drew a target layout: File/Edit/Sketch menus,
a toolbar that shows tools useful to the current view, a Feature Tree
(a part can have multiple sketches), and context-dependent tool/property
windows on the right.

## Goals

- Three-panel layout: left Feature Tree, center viewport, right properties.
- Context-aware toolbar: the tools shown match the current mode
  (3D/orbit vs Sketch) and selection.
- Menu bar gains Edit and Sketch menus.
- The floating "Dimensions" window is replaced by the right properties panel.
- The sketching flow (tools, constraints, solving, drag-to-move) keeps
  working unchanged.

## Non-goals (this slice)

- No document model: the part has one feature containing the current sketch.
- No extrude / solid operations from sketches.
- No user preferences persistence for panel layout.

## Approaches

1. **Shell first, then engine** (chosen) — build the layout over the
   current model; the tree shows Feature 1 → Sketch 1 as a placeholder.
   Tradeoff: the tree is placeholder until the model work lands, but the
   app shape is visible in days and each step is testable.
2. Engine first — document model + extrude before any layout change.
   Tradeoff: long invisible stretch, cramped UI stays meanwhile.
3. Both at once — model + layout together. Tradeoff: big-bang, no
   checkpoint, hard to test.

## Decided

- Feature semantics (for the follow-up engine work): a feature turns its
  sketch(es) into solid geometry (extrude first), like Fusion/Onshape.
- Build order: shell first (approach A), chosen by the owner.
- Panels: egui `SidePanel::left("Feature Tree")`, `SidePanel::right`
  (properties), top menu + toolbar; viewport fills the rest.
- Toolbar content: mode toggle always; Line/Circle tools, plane picker,
  Clear only in Sketch mode; status indicator always.
- Properties panel content: what the Dimensions window shows today
  (constraint list with editable dimensions, selection actions, solve
  status).
- Feature tree content (placeholder): "Part" → "Feature 1" → "Sketch 1";
  selecting Sketch 1 enters sketch mode on it.

## Left to the builder

- Exact panel widths and styling within egui defaults.
- What the Edit and Sketch menus contain beyond obvious items
  (Edit: Undo placeholder, Delete selected; Sketch: Line, Circle,
  Clear — kept consistent with the toolbar).
- Test placement: extend the existing kittest tests for the new
  panel/toolbar structure.
