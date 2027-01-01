# Per-variable Units Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Each user variable carries its own unit — a per-row dropdown (def/mm/in/ul) in the Variables table that governs that row's display and entry, with storage staying mm.

**Architecture:** `Variable` gains `unit: Option<Unit>` (serde default `None` = follows the part; the existing `unitless` flag keeps winning as "ul", so old files load untouched). One model accessor `Variable::resolved_unit()` folds the two fields into a single `VarUnit` the app matches on; the row dropdown defers through the panel's established pattern.

**Tech Stack:** Rust workspace (`crates/model`, `crates/app`), egui panel.

**Spec:** `docs/superpowers/specs/2027-01-01-variable-units-design.md`

## Global Constraints

- Storage stays mm internally; a pinned row re-labels and re-scales entry only — changing a row's unit never rewrites the stored value.
- `Variable.unit: Option<Unit>` serde-defaults to `None`; `unitless: bool` stays in the file format and keeps winning as "ul"; old files load unchanged.
- The row dropdown choices write: def → `None`/false; mm/in → `Some(u)`/false; ul → `None`/true; only a real change marks the part dirty.
- Display: Default → part's unit via `format_value`; Length(u) → that unit via `format_value`; Count → bare integer. Entry mirrors display; explicit typed suffixes always override.
- clippy `--workspace` default targets: 0 warnings (3 pre-existing test-only warnings under `--all-targets` are allowed).

## Review Focus

1. Pinned-row display ignores the part's unit — a variable pinned to "in" on an mm part shows "2.0", not "50.8 mm". (Pinned: `pinned_variable_display_ignores_part_unit` in Task 2.)
2. Bare entry on a pinned row scales by THAT row's unit, not the part's — "2" on an in-pinned row stores 50.8 even on an mm part. (Pinned: `pinned_variable_entry_uses_row_unit` in Task 2.)
3. Old files with only `unitless: true` still count — the new field must not shadow or lose the flag. (Pinned: `old_unitless_file_still_counts` in Task 1.)
4. Switching a row def → mm → ul leaves the stored value untouched; only labels change. (Pinned: `set_variable_unit_does_not_touch_values` in Task 2.)
5. The dropdown and the value cell agree within a frame — clicking "in" then editing the value in the same session resolves through the same accessor. (Pinned: e2e in Task 2 clicks "in" and asserts the row's stored unit; the display agreement itself is pinned by `pinned_variable_display_ignores_part_unit`.)

---

### Task 1: Model — `Variable.unit` and `resolved_unit`

**Files:**
- Modify: `crates/model/src/part.rs` (`Variable.unit`), `crates/model/src/units.rs` (`VarUnit`, accessor lives on `Variable` → part.rs)
- Test: `crates/model/tests/units.rs`

**Interfaces:**
- Consumes: existing `Variable`, `Unit`.
- Produces (Task 2 relies on exactly these): `Variable.unit: Option<Unit>` (serde default `None`); `enum VarUnit { Default, Length(Unit), Count }`; `Variable::resolved_unit(&self) -> VarUnit` (`unitless → Count`; `Some(u) → Length(u)`; else `Default`).

- [ ] **Step 1: Write the failing tests** in `crates/model/tests/units.rs`:

```rust
#[test]
fn resolved_unit_folds_the_two_fields() {
    // unitless -> Count; Some(In) -> Length(In); None -> Default.
    // (unitless wins over Some(Mm) — invariant.)
}

#[test]
fn variable_unit_field_roundtrips() {
    // Part::from_sketch + variables = [{name, value, unitless: false, unit: Some(In)}]
    // save/load -> unit still Some(In).
}

#[test]
fn old_unitless_file_still_counts() {
    // JSON with only "unitless": true (no "unit") -> resolved_unit() == Count.
}

#[test]
fn old_variable_without_either_loads_default() {
    // JSON with neither key -> resolved_unit() == Default.
}
```

- [ ] **Step 2: Run the model tests to verify they fail**

Run: `cargo test -p model --test units`
Expected: FAIL (no field / no accessor).

- [ ] **Step 3: Implement** — field + `VarUnit` + `resolved_unit` (three-arm match; `unitless` checked first). Fix any struct literals the new field breaks (mechanical `unit: None`).

- [ ] **Step 4: Run the full model suite**

Run: `cargo test -p model`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/part.rs crates/model/src/units.rs crates/model/tests/units.rs crates/app/src/main.rs
git commit -m "model: per-variable unit field + resolved_unit accessor"
```

---

### Task 2: App — row dropdown, per-row display and entry

**Files:**
- Modify: `crates/app/src/main.rs` (variables row; `cell_text`/`parse_cell` call sites; `set_variable_unit` replaces `set_variable_unitless`)
- Test: `crates/app/src/main.rs` `tests` module

**Interfaces:**
- Consumes: `Variable::resolved_unit`, `VarUnit`, `parse_measure`, `format_value` (Task 1).
- Produces: `fn set_variable_unit(&mut self, name: &str, unit: Option<Unit>, unitless: bool)` (writes both fields; dirty only on a real change); row dropdown buttons labeled `def` `mm` `in` `ul` with `.selected()`.

- [ ] **Step 1: Write the failing tests** next to the variables tests:

```rust
#[test]
fn pinned_variable_display_ignores_part_unit() {
    // Variable pinned Some(In), value 50.8, part unit Mm:
    // cell_text via resolved_unit shows "2.0"; part-unit dropdown change
    // does not alter it.
}

#[test]
fn pinned_variable_entry_uses_row_unit() {
    // parse_cell("2", Default part unit, row pinned In) -> (50.8, false);
    // parse_cell("2", row pinned Mm) -> (2.0, false);
    // parse_cell("2", row Count) -> (2.0, true); ("1in", Count) -> (25.4, false).
}

#[test]
fn set_variable_unit_does_not_touch_values() {
    // Row value 50.0: def->mm->ul cycles; stored value stays 50.0;
    // unitless true only in the ul state; part dirty on each real change.
}
```

The pinned display/entry tests pin the wiring through `resolved_unit` — implement `cell_text`/`parse_cell` to take the resolved `VarUnit` instead of `(unit, unitless)` (callers pass `row.resolved_unit()`; dimension cells pass a synthesized `VarUnit::Length(self.unit)`).

- [ ] **Step 2: Run the app tests to verify they fail**

Run: `cargo test -p app --bin cad-rs pinned_variable set_variable_unit`
Expected: FAIL.

- [ ] **Step 3: Implement** — `set_variable_unit` (supersedes `set_variable_unitless`); the row dropdown buttons (deferred like `adds`: collect choices, consume after the rows loop); `cell_text(value, VarUnit)` / `parse_cell(text, VarUnit, allow_ul)`:

```text
cell_text: Default -> format_value(mm, part_unit)  [caller passes part unit inside VarUnit? No —
  Default needs the part's unit: cell_text(value, var_unit, part_unit); Length(u) -> format_value(value, u);
  Count -> "{:.0}"]
parse_cell: Default -> parse_measure(text, part_unit); Length(u) -> parse_measure(text, u);
  Count -> today's count-row logic (bare stays count, explicit suffix overrides)
```

The per-frame `RefCell` side-channel still records unitless-ness from the parser; consumption calls `set_variable_unit(name, current_unit, flag)`.

- [ ] **Step 4: Run the app tests to verify they pass**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS — including the pre-existing cell tests updated to the new signatures (behavior for def rows and count rows unchanged).

- [ ] **Step 5: Write the failing dropdown e2e** (GPU harness, pattern of `unit_dropdown_sets_the_part_unit_e2e`):

```rust
#[test]
fn variable_row_unit_dropdown_e2e() {
    // One variable row; click its "in" button; run; the row's unit is
    // Some(In) and part_dirty; (click "ul"; run; unitless true).
}```

- [ ] **Step 6: Run the e2e to verify it fails**

Run: `cargo test -p app --bin cad-rs variable_row_unit`
Expected: FAIL (no row buttons).

- [ ] **Step 7: Implement the dropdown** and run the full app suite:

Run: `cargo test -p app --bin cad-rs`
Expected: PASS.

- [ ] **Step 8: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: per-variable unit dropdown, row-unit display and entry"
```

---

### Task 3: Whole-workspace validation

- [ ] **Step 1:** `cargo test --workspace` — expected: all pass (277 + new).
- [ ] **Step 2:** `cargo clippy --workspace` — expected: 0 `warning:` lines on default targets.
- [ ] **Step 3:** Fresh reviewer over the whole branch (`git diff main...HEAD`) with the plan's Review Focus verbatim, one fix pass, then merge to `main` locally (standing rule), close the thread and the bead, move the card.
