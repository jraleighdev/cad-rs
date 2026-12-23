# Part File Support — Design

Date: 2026-12-21 · Status: draft for approval

## Intent

A part must be saveable and re-openable. Parts are stored as JSON files
(`.cadrs`) — human-readable for easy debugging, stable on disk so changes
diff cleanly in git (the owner tracks part files in a separate repo).

## Why

Without persistence, every part dies with the process. The owner chose a
text format over a binary one specifically so files can be inspected and
version-controlled.

## Goals

- Save the current part to a `.cadrs` file and load it back, with the
  sketch fully intact (plane, points, entities, constraints) and still
  solvable after load.
- File → Save / Save As / Open in the menu, using native dialogs (rfd).
- The on-disk schema is the versioned **part document**: `part → features
  → sketches`, so the future engine slice (multiple features, extrude
  operations) fits into the same format without a breaking change.

## Non-goals (this slice)

- No multi-feature/multi-sketch authoring in the UI (engine slice later);
  the app writes exactly one feature containing the current sketch.
- No autosave, backup, or recent-files list.
- STL export is untouched.

## Constraints

- Format: JSON, pretty-printed, 2-space indent (`serde_json::to_string_pretty`).
- Extension: `.cadrs`, one file per part; `cadrs_version: 1` field first
  for forward compatibility.
- Diff-friendliness: fixed field order (struct order), no
  timestamps/paths in the file, `params` persisted as the solver's
  id→value map (BTreeMap → sorted keys, stable output).
- Loading tolerates unknown fields (permissive serde default) so files
  saved by newer versions still open.
- Binary assets (images etc.), when they come later, are referenced by
  relative path beside the `.cadrs` file — never embedded in the JSON —
  keeping files text-only and git-diffable.

## Approaches

1. **Persist the solver's raw state** (chosen) — save `points` (id +
   param refs), `entities`, `constraints`, `params` map, and plane as
   they live in `model::Sketch`. Tradeoff: the file shows solver ids and
   param refs rather than finished coordinates, but roundtrip is exact
   and trivial — the loaded sketch re-solves identically, and no
   reconstruction logic can go wrong.
2. Persist solved coordinates + constraints and rebuild the solver
   state on load. Tradeoff: prettier file, but reconstruction of the
   id/param mapping is solver-coupled work with real failure modes, for
   no debugging benefit the raw map doesn't already give.

## Decided

- JSON over YAML (owner pick, on my recommendation: serde_json is solid;
  serde_yaml is archived).
- Part-document schema over a plain sketch file (owner pick).
- Shape of the file:

```json
{
  "cadrs_version": 1,
  "name": "bracket",
  "features": [
    {
      "name": "Feature 1",
      "sketches": [
        {
          "plane": "XY",
          "points": [ { "id": 1, "u_param": 10, "v_param": 11 } ],
          "params": { "10": 0.0, "11": 0.0 },
          "entities": [ { "line": { "id": 200, "p1": 1, "p2": 2 } } ],
          "constraints": [ { "distance": { "a": 1, "b": 2, "value": 50.0 } } ]
        }
      ]
    }
  ]
}
```

- Serialization lives in the `model` crate: `model/src/part.rs` defines
  `Part`/`PartFeature` (serde), `Sketch` gets serde derives; `Part`
  offers `save(path)` / `load(path)` and `Part::from_sketch(name,
  &sketch)` + `first_sketch()`.
- App wiring: File menu gains New, Open…, Save, Save As…; `ViewApp`
  keeps the current file path and a dirty flag; loading replaces the
  current sketch (one-sketch model for now) and re-solves.

## Left to the builder

- Exact id/field naming in the JSON (as sketched above unless serde
  conventions suggest better).
- Menu/dialog plumbing details in `app/src/main.rs` following the
  existing `export_stl_dialog` pattern.
