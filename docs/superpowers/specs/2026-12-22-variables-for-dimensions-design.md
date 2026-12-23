# Variables for dimensions — design

Date: 2026-12-22
Status: approved (builder check complete — the check raised five points, all settled below as builder-level calls; nothing needed the requester)
Board card: "Sketch/Part - Variables" (crd_01MAGPA0F0RHRZB1FVS84DMF4V)

## Intent and why

Dimensions should be drivable by named variables that live in the part:
type a variable name into a dimension's value box and the variable
automatically registers in the part; a table in the right-hand panel lists
every variable, and editing a variable re-solves every dimension bound to
it. This is the standard CAD global-variable affordance (Onshape
variables / SolidWorks global variables) for parametrizing a part — one
`width` drives several dimensions across sketches.

## Goals

- Variables are named numbers (`width = 50`) stored in the part document
  (`.cadrs`), shared across all sketches of the part.
- Binding: the dimension's value box in the right panel accepts either a
  number or a variable name. Typing a new name creates the variable and
  binds the dimension; typing an existing name binds to it; typing a
  number unbinds (dimension returns to a plain fixed value). No separate
  "create variable" step — variables come into existence when first
  referenced.
- A Variables table in the right panel lists every variable: name
  (renameable), value (editable), the dimensions that use it, delete.
  Editing a variable's value re-solves all bound dimensions.
- Editing a bound dimension's number updates the variable's value, so all
  other dimensions bound to the same variable follow (that is the point of
  sharing).
- Everything round-trips through the part file; old files load unchanged.

## Non-goals (v1)

- No expressions (`width = height/2`, arithmetic, units) — variables are
  plain numbers.
- No variable-driven anything other than the two dimension constraint
  types (`Distance`, `Diameter`).
- No cross-feature propagation beyond sketches (no extrude-depth-from-
  variable; that can bind later on the same pattern).
- No in-canvas display of variable names (panel-only, like today).

## Anti-goals (would make this a failure)

- A variable binding that survives as a stale name after its dimension is
  deleted or after renaming goes wrong — table and bindings must agree.
- Editing a variable while one of its dimensions is being edited causing
  an edit war or a solve loop — one direction of propagation per user
  action.
- Old part files failing to load (serde regressions).
- Solver behavior changing: the solver still sees plain f64 values.

## Constraints

- `SketchConstraint` variants are exhaustive-matched in the app and carry
  `value: f64` inline (crates/model/src/sketch.rs ~76). The solver mapping
  reads that f64 at solve time (~563); the solver must stay untouched.
- Constraint indices shift on delete (`remove_constraint` ~355 removes by
  index), so a variable binding cannot be stored as an index map — it must
  ride on the constraint itself.
- `Part` (crates/model/src/part.rs ~14) is the versioned document; a new
  field needs `#[serde(default)]` so v1 files load. Part-level storage is
  required: variables are shared across sketches, and `SketchData` is
  per-sketch.
- The right panel (`properties_panel`, crates/app/src/main.rs ~1377)
  already drag-edits dimension values via `set_dimension` (~1408) and
  re-solves; the variables table and the binding UI extend it.
- Multi-sketch: today the app's panel edits `self.sketch` (the active
  sketch). A part-level variable may be bound by dimensions in sketches
  other than the active one — propagation must reach every loaded
  `SketchData`, not just the active sketch. (Today's app keeps one live
  sketch per session; the part file holds the rest. Propagation therefore
  applies to the live sketch now, and the rule must be stated so the
  builder doesn't hard-wire single-sketch assumptions; see Design →
  Propagation.)

## Approaches considered

1. **`var: Option<String>` on the dimension variants (chosen).**
   `Distance` and `Diameter` gain an optional variable name stored on the
   constraint. The embedded `value` remains the solver-facing number and
   the model keeps the variable table on `Part`; sync is explicit and
   small (app pushes values through the existing `set_dimension` path).
   No solver change, no index maps, serde defaults handle old files.
2. **Binding map keyed by stable constraint ids.** Rejected: constraints
   have no ids today; adding an id series to every constraint (plus
   preserving it through add/remove/undo) is large churn for the same
   behavior.
3. **Variables as solver params.** Rejected: couples the C solver and the
   param id space to a UI concept; the solver works fine on resolved
   numbers.
4. **Per-sketch variable tables.** Rejected: the request says "variables
   in part", and the whole value is one `width` driving several sketches.

## Design (decided)

**Model — `crates/model/src/sketch.rs`**

- `SketchConstraint::Distance { a, b, value, #[serde(default)] var:
  Option<String> }` and `SketchConstraint::Diameter { circle, value,
  #[serde(default)] var: Option<String> }`.
  - `var == None` (or absent in old files): plain fixed dimension, exactly
    today's behavior.
  - `var == Some(name)`: the dimension is bound; `value` mirrors the
    variable's current value.
  - The exhaustive matches elsewhere (panel labels ~1397/1427, solver
    mapping ~563, `set_dimension` ~335) gain the new field; the solver
    mapping ignores `var`.
- Small helpers on `Sketch`:
  - `bind_dimension(&mut self, index: u32, var: Option<String>)` — set or
    clear the tag (value untouched; caller decides the value).
  - `dimension_var(&self, index: u32) -> Option<&str>`.
- `set_dimension` unchanged: it writes `value` only; variable sync is the
  app's job (below) so the model stays free of part knowledge.

**Model — `crates/model/src/part.rs`**

- `Part` gains `#[serde(default)] pub variables: Vec<Variable>`,
  `Variable { pub name: String, pub value: f64 }`. A `Vec` (not a map)
  keeps table order and makes rename an in-place edit. Names are unique —
  creation and rename must enforce it (trim, non-empty).
- `SketchData` untouched: the `var` tag travels inside constraints.

**App — binding via the value box (crates/app/src/main.rs)**

- Each `Distance`/`Diameter` row in the panel gets, next to its numeric
  DragValue, a small name field: shows the bound name or the placeholder
  "value"; typing a name binds (creating the variable on first use,
  registering it in the part's table); typing a name that already exists
  binds to that variable (duplicates are normal — many dimensions share
  one variable); clearing unbinds. Only empty names are refused (status
  hint). Exact widget composition (one text field parsing names vs
  text+DragValue pair) is the builder's call — behavior above is fixed.
- Editing a bound dimension's numeric value: write the number into the
  variable (update `Part.variables`), then `set_dimension` on *every*
  constraint in the live sketch bound to that name, then re-solve — one
  propagation per user action, no loops.

**App — variables table (properties_panel)**

- A "Variables" section under the heading (always visible in both modes,
  consistent with the panel today): rows of name (editable), value
  (DragValue), the count/list of bound dimensions (informational), delete
  button. Deleting a variable unbinds its dimensions (tag → None, embedded
  value stays at its last value — dimensions don't break).
- Editing a variable's value: same propagation as above.
- Renaming: rewrite `var` on every bound constraint in the live sketch;
  uniqueness enforced.

**App state (settled in the builder check — no `self.part` exists today)**

- The app builds the `Part` fresh at save time (`save_to_path`, ~750) and
  keeps only the first sketch at load (~763). The app gains a plain
  `variables: Vec<Variable>` field on its state: save attaches it to the
  written `Part`, load keeps the loaded part's variables, and a blank
  part starts with an empty table. This deliberately does not rework
  save/load into holding a whole `Part` — that rework belongs to the
  multi-sketch future.
- "Clear" (sketch-level clear) keeps the variable table; "Blank part"
  (new_part) wipes it.
- Unused variables are kept, not garbage-collected: a variable stays in
  the table after its last binding disappears (dimension deleted, name
  cleared), and is removed only by the table's delete button. Standard
  CAD behavior (Onshape/SolidWorks keep unused variables), and zero
  lifecycle hooking.
- Variables bound only in sketches the app never loads (a multi-sketch
  file loads its first sketch; the rest are dropped by today's
  save/load) show as zero-binding rows in the table and ride along in
  the file. Multi-sketch save/load preservation is out of scope —
  pre-existing behavior this feature must not take on.

**Propagation rule (stated for the builder)**

- All propagation functions live in the app and operate on the live
  `self.sketch` plus `self.part.variables`. Today only one sketch is live
  at a time; when the app gains multi-sketch editing, the same functions
  must iterate every live sketch. Do not hard-wire "the part has one
  sketch" — write `apply_variable(name, value) -> touched sketch list` so
  the multi-sketch case is a loop change, not a redesign.

**Persistence (corrected in the builder check)**

- There is no undo system in the app today — the only back-out is gesture
  cancel (polygon/arc truncation, ~502); nothing here invents one. The
  var tag serializes with its constraint (serde persistence is free), and
  variable-table edits are part-document changes following the existing
  part-dirty flag. Instant unbind stands as recommended with no Ctrl+Z
  backstop.

## Tasks and beads (the break-up)

1. **Bead — Model: variables storage and tags.** `Part.variables` +
   `Variable`; `var: Option<String>` on the two dimension variants with
   serde defaults; `bind_dimension`/`dimension_var` helpers; fix every
   exhaustive match; serde round-trip tests (old file without the fields
   loads; new file round-trips bound and unbound dimensions).
2. **Bead — App: variables table.** The "Variables" section in
   `properties_panel`: list/create/rename/delete/edit-value, propagation
   to bound dimensions + re-solve, delete-unbinds. Depends on bead 1.
3. **Bead — App: value-box binding.** The name field on dimension rows:
   type-a-name-to-create-and-bind, clear-to-unbind, number-edit on a bound
   dimension updates the variable and its siblings. Depends on bead 1;
   independent of bead 2's table except for status hints.

## Left to the builder

- Exact widget composition for the value box (text parsing vs
  text+DragValue pair).
- Exact visual form of the table (egui Grid vs rows) matching the panel's
  current look.
- Whether unbind-on-typing-a-number is instant or asks for confirmation
  (recommend instant — there is no undo system to fall back on, but an
  unbind is trivially redone).
- Test placement following existing `#[cfg(test)]` patterns (model tests in
  `crates/model/tests/`, app tests in `main.rs`'s test module).

## Validation (acceptance)

1. Type `width` into a line-length dimension's name field — `width`
   appears in the Variables table at the dimension's current value; the
   dimension shows `width`.
2. Add a second dimension, bind it to `width` too; edit `width` in the
   table to a new number — both dimensions re-solve to it.
3. Edit one bound dimension's number — the variable and the other bound
   dimension follow.
4. Rename `width` to `plate_w` in the table — both dimensions show and
   follow `plate_w`; no stale bindings.
5. Delete the variable — both dimensions stay at their last values as
   plain fixed dimensions.
6. Save and reload the part — variables and bindings survive; an old
   (pre-variables) `.cadrs` file loads unchanged.
7. Clearing a dimension's name field unbinds it; typing a number keeps it
   fixed.
