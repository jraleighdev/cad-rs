# Part load validation — design (short)

Date: 2026-12-31
Status: approved (short design, scoping message approved in the Inbox 2026-12-31)
Board card: "Part load validation" (crd_01MB4FX7SPDVE2FHC8NSTZ3E3W)
Bead: cad-rs-pls (follow-up from the part-file review, cad-rs-6zo)

## Intent and why

File > Open today only checks that a `.cadrs` file is valid JSON with the
right `cadrs_version`, then hands the raw data to the sketch. A hand-edited
or corrupted file whose references don't resolve can panic or abort inside
the C solver. The one case hit in practice (empty params map) was patched by
merging workplane params; the wider class — dangling param, point, entity
or constraint references, duplicate ids, stale construction ids, non-finite
params — still loads and explodes later. The boundary must reject what it
cannot prove, with a message that names the offending reference.

## Goals

- `Part::load` validates before constructing anything: a file that fails
  reference integrity returns `PartFileError::Invalid(String)` describing
  the first problem found (e.g. "point 110 references missing param 12").
- `SketchData::validate` (model) checks, per sketch:
  - every point's `u_param`/`v_param` exists in `params`; every entity's
    param handles too (circle radius/dist entity);
  - every entity's referenced point ids exist (line ends, circle center,
    arc center/start/end) and ids are unique;
  - every constraint's referenced point/entity ids exist (per-variant —
    the same rules `add_constraint` enforces for newly added ones, which
    loaded files bypass);
  - every `construction` id references an existing entity;
  - every param value is finite (NaN/inf poisons the solve).
- Version handling peeks before struct parse: `load` parses to
  `serde_json::Value` first, reads `cadrs_version`, rejects non-1 as
  `UnsupportedVersion` *before* field deserialization — so a drifted newer
  file reports the version, not "not valid JSON". A missing version field
  reports version 0.
- App: `open_from_path` load failures surface on the status line (Error
  severity) instead of vanishing into stderr; the app keeps its current
  sketch.

## Non-goals (this change)

- No variable-name uniqueness check (the app enforces it on create/rename;
  a hand-edited duplicate just picks the first).
- No repair or salvage of bad files — reject, don't fix.
- No stricter semantic checks (over-constraint detection stays the
  solver's job at solve time).

## Anti-goals (would make this a failure)

- Valid existing files failing to load (the fixtures, including the
  incident regression file, must keep loading).
- A validation pass that mutates or "fixes up" the file while loading.

## Approaches considered

1. **Boundary validation in `Part::load` (chosen).** `Part::validate` +
   `SketchData::validate` are pure checks; `load` composes them before
   building anything. Errors keep the file context; existing callers are
   untouched.
2. **Validate inside `Sketch::from(SketchData)`.** Rejected: the
   conversion is used by every path (tests, app, round-trips) and cannot
   return errors without touching all callers; also loses which file was
   bad.
3. **Re-derive via `add_*` calls to inherit their validation.** Rejected:
   `add_point`/`add_line`/`add_constraint` mutate and auto-assign params —
   a load must reproduce the file exactly, not re-derive it.

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- `impl SketchData { pub fn validate(&self) -> Result<(), String> }` —
  pure checks per the Goals list; first failure returns its message.
  Param lookups go through `self.params` (the serialized map); the
  workplane group params merged at conversion time are NOT assumed here —
  a sketch file may omit them (the merge happens later), so param
  existence is checked against `params` ∪ the known workplane group
  {1..7}.

**Model — `crates/model/src/part.rs`**

- `PartFileError::Invalid(String)` with Display "invalid part file: {0}".
- `impl Part { pub fn validate(&self) -> Result<(), PartFileError> }` —
  version is checked by `load`; `validate` runs each sketch's validation.
- `load`: read text → parse `serde_json::Value` → read `cadrs_version`
  (missing = 0), reject ≠ `PART_VERSION` → build `Part` from the value →
  `validate()` → return.

**App — `crates/app/src/main.rs`**

- `open_from_path`'s `Err(e)` arm sets `status_hint = Some((Error, msg))`
  and returns; no sketch state changes on failure.

## Left to the builder

- Exact error message wording (name the kind + id; one line).
- Whether `validate` short-circuits at the first problem or collects all
  (first problem is fine — keep it small).

## Validation (acceptance)

1. A file whose point references a missing param fails with
   `Invalid`, naming the point; the app's status line shows it and the
   current sketch stays.
2. Dangling entity/constraint/construction references and duplicate ids
   are each rejected with a named reference.
3. A NaN param is rejected.
4. A version-2 file with a garbage body reports `UnsupportedVersion(2)`,
   not a JSON error; a version-less file reports version 0.
5. Every existing fixture (including `error_incident.cadrs`) loads as
   before; the full suite stays green.
