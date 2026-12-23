# Sketch construction geometry — design (short)

Date: 2026-12-22
Status: approved (short design, no further review)
Board card: "Sketch - Construction geometry" (crd_01MAGNY4SEAJRTKA564VCTHAZ4)

## Intent and why

Any sketch entity can be flagged as construction geometry: it stays in the
sketch, solves, and can be constrained and dimensioned like any other
entity, but it is never part of the closed profile that an extrusion turns
into a solid. This is the standard CAD affordance (SolidWorks/Onshape
construction mode) for reference/datum lines drawn on a sketch.

## Goals

- Toggle any entity (line, circle, arc) to/from construction: select it,
  press `Q` (Onshape's convention, same select-then-act pattern as Delete).
- Construction entities render thinner and dashed — clearly distinct from
  profile geometry.
- Construction entities solve normally: drag, constraints, dimensions all
  work unchanged.
- Model records the flag durably (round-trips through the part file).

## Non-goals (this change)

- No separate construction drawing mode — one toggle on selection covers
  every entity type.
- No solver changes; construction is a UI/ownership flag, not a solver concept.
- No auto-toggle rules (e.g. no "convert to construction on hover").

## Anti-goals (would make this a failure)

- Construction entities silently changing solve behavior or being
  unsolvable/undimensionable.
- A construction entity getting into the extrude profile — the whole point
  of the flag is that the wire detection skips it.

## Approaches considered

1. **Parallel id-set in the sketch (chosen).** `Sketch` gains a
   `construction: BTreeSet<u32>` of entity ids. Smallest change: no new
   variant fields, every existing exhaustive `match` on `SketchEntity`
   is untouched, the solver never sees it, and old saved files load fine
   with an empty set (`#[serde(default)]`).
2. **`construction: bool` field on each `SketchEntity` variant.** Rejected:
   touches every variant, every exhaustive match must swallow the new
   field, and serde defaults must be added per-variant; strictly more churn
   for the same behavior.
3. **Separate `construction_entities` vec duplicating geometry.** Rejected:
   two sources of truth for one line; deletion, solving and serialization
   all get double bookkeeping.

## Constraints

- `Sketch` is serialized (`Serialize`/`Deserialize`, `crates/model/src/sketch.rs`):
  the new field needs `#[serde(default)]` so old part files load.
- Entity deletion must keep the set honest — every removal path:
  `remove_entity` (line 368) and the undo/truncation snapshot path in
  `crates/app/src/main.rs` (~line 502) that calls
  `drop_constraints_referencing`.
- Entity ids in the set always reference existing entities (deletion
  cleanup is the only writer apart from the toggle).

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- `Sketch` gains `#[serde(default)] pub construction: std::collections::BTreeSet<u32>`.
- Tiny helper `toggle_construction(&mut self, entity_id: u32)` (insert or
  remove; caller passes a real entity id).
- `remove_entity`: after retaining entities, drop stale ids from the set
  (`self.construction.retain(|id| entities still contain id)`), covering
  cascaded removals.
- Solver mapping and constraint validation untouched.

**App — `crates/app/src/main.rs`**

- Toggle: in the input handler next to the Delete shortcut (~line 1721),
  when `Q` is pressed and the selection contains exactly entity selections
  (`Line/Circle/Arc`), toggle each selected entity; points and the origin
  ignore it. Status line reports it.
- Rendering: the entity draw path distinguishes construction entities —
  thinner stroke, dashed (fixed dash length in plane units; the segment
  list is flat line segments, so a dashed line is the same segments split
  into alternating pieces). Construction entities keep their normal hover
  highlight and remain selectable.
- The truncation/snapshot path (~line 502) prunes the set alongside its
  existing entity/constraint bookkeeping.

**Extrude (future, for the record)**

- Bead `cad-rs-ol4` (closed-wire detection for extrusion) must exclude
  entities whose ids are in `construction`. That's the enforcement point
  of "not part of the profile"; nothing to build now.

## Left to the builder

- Exact dash length / stroke width constants (one-line, match the existing
  visual weight of sketch lines).
- Whether the toggle lives as a model helper or direct set manipulation in
  the app — keep it small.
- Test placement follows the existing `#[cfg(test)]` patterns: model test
  for toggle + deletion cleanup + serde round-trip with a non-empty set;
  app test for the `Q` toggle behavior.

## Validation (acceptance)

1. Draw a line, select it, press `Q` — it renders thin/dashed; press `Q`
   again — back to normal.
2. Constrain and dimension a construction line; drag an endpoint — it
   solves like any other entity.
3. Delete a construction line — no stale ids remain in the set (deletion
   of a neighboring entity afterwards doesn't trip over it).
4. Save and reload a part with construction entities — the flag survives
   (serde round-trip).
5. A construction line never appears in closed-wire detection (test lands
   with cad-rs-ol4; the set is the filter).
