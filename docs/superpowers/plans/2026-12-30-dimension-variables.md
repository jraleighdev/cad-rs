# Dimension variables implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dimensions (`Distance`, `Diameter`) can be bound to named variables stored on the part; a Variables table in the right panel lists and drives them; everything round-trips through `.cadrs`.

**Architecture:** The binding tag (`var: Option<String>`) rides on the constraint itself (indices shift on delete); the variable table is a new `#[serde(default)]` field on `Part` mirrored into app state as `variables: Vec<Variable>` (the app still builds its `Part` fresh at save). All propagation lives in the app through `set_dimension` + `re_solve`; the solver is untouched.

**Tech Stack:** Rust, serde, egui (workspace crates `model` and `app`).

**Spec:** `docs/superpowers/specs/2026-12-22-variables-for-dimensions-design.md` (approved). Beads: `cad-rs-2fd` (Task 1) → `cad-rs-soe` (Task 2) + `cad-rs-bhm` (Task 3).

## Global Constraints

- Solver untouched: the solver mapping (`crates/model/src/sketch.rs` ~563) keeps reading plain `f64` values and ignores `var`.
- Old files load unchanged: `#[serde(default)]` on `var` and on `Part::variables`; `PART_VERSION` stays 1.
- `SketchConstraint` loses `Copy` (it gains a `String` field) — every deref/match-by-value site must be fixed in Task 1.
- One propagation per user action, no edit wars: value edits flow app → variable → all bound dimensions via `set_dimension`, then a single `re_solve`.
- No undo system exists; unbind is instant and irreversible (spec recommendation).
- Names are unique, trimmed, non-empty.
- Multi-sketch: propagation operates on the live `self.sketch` only; helpers must be written so the multi-sketch future is a loop change (`apply_variable` returns what it touched).

## Review Focus

Failure modes the spec implies that no task's happy path exercises — each is pinned by the named test:

1. **Stale bindings after rename** — renaming to a taken or blank name must be refused whole (no partial rewrite leaving table and tags disagreeing). → `rename_variable_refuses_taken_and_blank_names` (Task 2).
2. **Delete variable breaks dimensions** — deleting must unbind, dimensions keep their last numeric value as plain fixed dimensions. → `deleting_variable_unbinds_keeping_values` (Task 2).
3. **Edit war / solve loop** — editing a bound dimension's number updates the variable and its sibling bound dimensions in one user action. → `editing_bound_dimension_updates_variable_and_siblings` (Task 3).
4. **Old part files failing to load** — a pre-variables `.cadrs` loads with an empty table and `var: None`. → `old_part_file_without_variables_loads` (Task 1).
5. **Blank-vs-Clear variable loss** — "Blank part" wipes the table, sketch "Clear" keeps it. → `blank_part_wipes_variables_clear_keeps_them` (Task 2).

---

### Task 1: Model — variables storage and tags (bead `cad-rs-2fd`)

**Files:**
- Modify: `crates/model/src/sketch.rs` (constraint variants, helpers)
- Modify: `crates/model/src/part.rs` (`Variable`, `Part::variables`)
- Modify: `crates/app/src/main.rs` (compile fixes only — `Copy` drop fallout)
- Test: `crates/model/tests/variables.rs` (new)

**Interfaces:**
- Consumes: existing `SketchConstraint`, `Part`, `SketchError::UnknownConstraint`.
- Produces (Tasks 2–3 use exactly these):
  - `model::Variable { pub name: String, pub value: f64 }` — `Serialize, Deserialize, Clone, Debug, PartialEq`.
  - `Part.variables: Vec<Variable>` with `#[serde(default)]`.
  - `SketchConstraint::Distance { a, b, value, var: Option<String> }` and `Diameter { circle, value, var: Option<String> }`, `var` with `#[serde(default)]`; `Copy` removed from the derive list.
  - `Sketch::bind_dimension(&mut self, index: u32, var: Option<String>) -> Result<(), SketchError>` — sets or clears the tag; value untouched; non-dimension constraint → `Err(UnknownConstraint)`.
  - `Sketch::dimension_var(&self, index: u32) -> Option<&str>`.

- [ ] **Step 1: Write the failing tests** (`crates/model/tests/variables.rs`)

```rust
// pinned behaviors:
// - serde round-trip: a Sketch with Distance{var: Some("width")} serializes
//   (via SketchData) and deserializes with the tag intact; JSON contains
//   "var":"width"; a JSON without the var field deserializes to None.
// - Part JSON without a "variables" key loads with variables == []
//   (serde default; reuse part_file.rs's JSON-building pattern).
// - bind_dimension sets/clears the tag and never touches value:
//   bind_dimension(idx, Some("width")), dimension_var(idx) == Some("width"),
//   value unchanged; bind_dimension(idx, None) → dimension_var == None;
//   bind_dimension on a Coincident index → Err(UnknownConstraint).
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model --test variables`
Expected: FAIL (fields/helpers don't exist).

- [ ] **Step 3: Implement**

`part.rs`: add `Variable` and the `#[serde(default)] pub variables: Vec<Variable>` field on `Part` (constructors set `variables: Vec::new()`).

`sketch.rs`: add `var: Option<String>` to the two dimension variants with `#[serde(default)]`; drop `Copy` from `SketchConstraint`'s derives; implement the two helpers following `set_dimension`'s get/match style. The solver mapping at ~563 matches `Distance { a, b, value }` — it keeps matching on value only (`var` ignored). `SketchData`/`Sketch` serde impls need no changes (constraints serialize as-is).

- [ ] **Step 4: Fix the `Copy`-drop fallout in `crates/app/src/main.rs` (compile only, no behavior)**

`match *c` at ~1396 → `match c` with reference patterns; `= *dia else` at ~2633 → `.clone()`; any other site the compiler names. Run `cargo test --workspace` — everything must pass unchanged.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test --workspace`
Expected: PASS (new tests + all existing).

- [ ] **Step 6: Commit**

```bash
git add crates/model/src/sketch.rs crates/model/src/part.rs crates/app/src/main.rs crates/model/tests/variables.rs
git commit -m "model: dimension variables — Part.variables, var tag on dimension constraints"
```

---

### Task 2: App — variables table, state, save/load (bead `cad-rs-soe`)

**Files:**
- Modify: `crates/app/src/main.rs` (state field, helpers, `properties_panel`, `save_to_path`/`open_from_path`/`new_part`)
- Test: `crates/app/src/main.rs` `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: Task 1's `Variable`, `Part.variables`, `bind_dimension`, `dimension_var`.
- Produces (Task 3 uses exactly these):
  - App state field `variables: Vec<model::Variable>` (empty in `ViewApp::default()`).
  - `apply_variable(&mut self, name: &str, value: f64) -> usize` — sets/creates the variable, then `set_dimension(value)` on every constraint in the live sketch whose `dimension_var == Some(name)`, then one `re_solve`; returns how many dimensions were touched.
  - `rename_variable(&mut self, old: &str, new: &str) -> Result<(), String>` — trims; blank or already-taken `new` → `Err` with no changes; else rewrite the table entry and every `var` tag on the live sketch's constraints.
  - `delete_variable(&mut self, name: &str) -> usize` — remove from the table and `bind_dimension(idx, None)` every bound constraint (last values stay); returns unbind count.

- [ ] **Step 1: Write the failing tests** (in `main.rs`'s test module)

```rust
// - apply_variable_propagates_to_all_bound_dimensions: two Distance
//   constraints both bound to "width" (bind_dimension), apply_variable
//   ("width", 40.0) returns 2, both values == 40.0, solve SolvedOk.
// - rename_variable_rewrites_bindings: rename "width"→"plate_w" — both
//   constraints' dimension_var == Some("plate_w"), table holds plate_w;
//   rename_variable("plate_w", "width") after re-binding → Err (taken);
//   rename_variable("plate_w", "   ") → Err (blank).
// - deleting_variable_unbinds_keeping_values: delete_variable("width")
//   returns 2, both dimension_var None, both values unchanged.
// - variables_roundtrip_through_part_file: app with variables ["width":40]
//   and a bound dim → save_to_path(tmp); fresh app open_from_path →
//   variables preserved and the constraint's var tag preserved.
// - blank_part_wipes_variables_clear_keeps_them: new_part() → variables
//   empty; setting variables then the sketch-clear action → variables kept.
//   (Review Focus #5.)
// - variables_table_renders: run one ui() pass (existing egui test
//   pattern) with a variable — no panic; table section present.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL (field/helpers/section don't exist).

- [ ] **Step 3: Implement**

State: `variables: Vec<model::Variable>` in `ViewApp` + `default()`. Helpers as in Interfaces (propagation via `set_dimension` + single `re_solve`; treat a bound dim in the *live* sketch only — the spec's multi-sketch rule).

`properties_panel`: a "Variables" section under the heading, always visible in both modes — rows via the panel's existing look: name (`egui::TextEdit::singleline`, commit on change), value (`egui::DragValue` → `apply_variable`), bound-dimension count (informational), `X` delete → `delete_variable`. Every helper sets `self.part_dirty = true` on change (variable-table edits are part-document changes, spec's Persistence section). "Clear" action untouched (keeps the table); `new_part` clears `variables`.

Save/load: `save_to_path` builds the `Part` as today then sets `part.variables = self.variables.clone()` before saving; `open_from_path` takes `part.variables.clone()` before `into_first_sketch()` (which consumes the part).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: variables table in the right panel with propagation, rename, delete, save/load"
```

---

### Task 3: App — value-box binding (bead `cad-rs-bhm`)

**Files:**
- Modify: `crates/app/src/main.rs` (dimension rows in `properties_panel`, helpers)
- Test: `crates/app/src/main.rs` `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: Task 1's `bind_dimension`/`dimension_var`; Task 2's `variables` state and `apply_variable`.
- Produces:
  - `bind_by_name(&mut self, idx: u32, typed: &str) -> Result<(), String>` — trims; empty → `Err` (no change, status hint); a number → instant unbind (`bind_dimension(idx, None)`) + `set_dimension(number)` + re-solve; a name → if not in the table, create it with the dimension's current value, else apply the variable's current value to this dimension; then `bind_dimension(idx, Some(name))` + re-solve.
  - Bound dimension rows route their numeric DragValue through `apply_variable` when `dimension_var(idx)` is `Some`, plain `set_dimension` otherwise.

- [ ] **Step 1: Write the failing tests**

```rust
// - typing_name_creates_and_binds: bind_by_name(idx, "width") on a
//   Distance → table gains {"width", dim's current value},
//   dimension_var == Some("width").
// - typing_existing_name_binds_and_applies_its_value: variable "width"=40;
//   dim at 10 → bind_by_name(idx2, "width") sets dim's value 40.0.
// - typing_number_unbinds_and_sets: bind_by_name(idx, "55") → var None,
//   value 55.0.
// - typing_blank_refused: bind_by_name(idx, "  ") → Err, tag and value
//   unchanged, status hint set (Review Focus: no silent state change).
// - editing_bound_dimension_updates_variable_and_siblings (Review Focus
//   #3): two dims bound to "width"; edit one dim's number 40→25 →
//   variable == 25 and the sibling dim == 25, solve SolvedOk.
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs`
Expected: FAIL.

- [ ] **Step 3: Implement**

In the `Distance`/`Diameter` arms of `properties_panel` (~1397/~1412): next to the DragValue, a narrow `egui::TextEdit::singleline` showing the bound name or hint text "value"; on change (or enter/lost-focus commit), call `bind_by_name`. The numeric DragValue's `.changed()` arm routes through `apply_variable` when bound, else `set_dimension` as today. `bind_by_name` sets `self.part_dirty = true` on every accepted change. Exact widget composition per spec ("text+DragValue pair" chosen).

- [ ] **Step 4: Run full regression**

Run: `E2E=1 cargo test --workspace`
Expected: PASS. Then `cargo clippy --workspace` — expected: zero `warning:` lines (grep the count, exit code alone lies).

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: type-a-name-to-bind dimensions to variables via the value box"
```

---

## Validation (acceptance, from the spec — manual pass at the end)

1. Type `width` into a line-length dimension's name field → `width` appears in the Variables table at the dimension's current value; the dimension shows `width`.
2. Bind a second dimension to `width`; edit `width` in the table → both dimensions re-solve to it.
3. Edit one bound dimension's number → the variable and the other bound dimension follow.
4. Rename `width` → `plate_w` → both dimensions show and follow `plate_w`; no stale bindings.
5. Delete the variable → both dimensions stay at their last values as plain fixed dimensions.
6. Save and reload → variables and bindings survive; an old `.cadrs` loads unchanged.
7. Clearing a dimension's name field unbinds it; typing a number keeps it fixed.
