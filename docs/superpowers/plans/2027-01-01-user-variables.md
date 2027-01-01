# User Variables Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Variables can be created standalone from the panel's Variables table (a "+" button), and part files whose dimensions bind to unknown variable names are rejected at load.

**Architecture:** No model type changes — `Variable { name, value }` and `Part.variables` already exist. Task 1 tightens `Part::validate` (name-set membership check over every feature sketch's dimension bindings). Task 2 adds the panel "+" button backed by a small `ViewApp` helper.

**Tech Stack:** Rust workspace (`crates/model`, `crates/app`), egui/efui panel code, serde_json part files.

**Spec:** `docs/superpowers/specs/2027-01-01-user-variables-design.md`

## Global Constraints

- New variables default to value `1.0` (dimensions clamp at 0.01; 0 would be out of range the moment the variable is bound).
- Name generation: `format!("var{n}")`, first free `n` ≥ 1 (reuse after delete is expected).
- The add path marks the part dirty.
- No expressions/equations, no units, no new binding UI (non-goals in the spec).
- clippy `--workspace` default targets: 0 warnings (3 pre-existing test-only warnings under `--all-targets` are allowed).

## Review Focus

1. A dangling binding silently surviving load — a file with `Distance { var: Some("width") }` but no `width` in `variables` must fail `Part::load` with `Invalid` naming the variable. (Pinned: `dimension_bound_to_unknown_variable_rejected` in model/tests/part_validation.rs.)
2. Add over an existing `var1` — must create `var2`, not collide or fail. (Pinned: `add_variable_skips_taken_names`.)
3. Add, delete, add again — `var1` is free again and reused; no `var2` gap left behind. (Pinned: same test, second `add_variable` after `delete_variable`.)
4. The "+" button clicking twice in one frame — both adds must land with distinct names (the panel defers mutations with `applies`/`deletes` vectors; the button must defer the same way or handle the double click). (Pinned: `add_variable_button_renders_e2e` clicks "+" once; the unit test covers two successive calls.)
5. Old part files without `variables` (serde default, empty table) whose dims are all unbound — must still load. (Pinned: the existing roundtrip/blank-part tests keep passing.)

---

### Task 1: Reject dangling variable bindings at load

**Files:**
- Modify: `crates/model/src/part.rs` (`Part::validate`)
- Test: `crates/model/tests/part_validation.rs`

**Interfaces:**
- Consumes: `Part { variables: Vec<Variable> }`, `PartFeature.sketches: Vec<SketchData>`, `SketchData.constraints: Vec<SketchConstraint>` (all existing, public).
- Produces: `Part::validate` gains the binding check; error text: `dimension bound to unknown variable '{name}'`.

- [ ] **Step 1: Write the failing tests** in `crates/model/tests/part_validation.rs`, following the file's existing JSON-literal construction pattern:

```rust
#[test]
fn dimension_bound_to_unknown_variable_rejected() {
    // Part JSON: one variable "width"; a Distance dim bound to "height".
    // expect: Part::load err, message contains "height" and "unknown variable".
}

#[test]
fn binding_to_declared_variable_accepted() {
    // Same file, dim bound to "width": Part::load ok.
}

#[test]
fn standalone_variable_without_bindings_accepted() {
    // variables = ["spare"], dims unbound: Part::load ok.
}
```

- [ ] **Step 2: Run the model tests to verify they fail**

Run: `cargo test -p model --test part_validation`
Expected: the two new negative/positive tests FAIL (unknown-variable case currently accepted; the acceptance cases pass already — that is fine, they pin the positive side).

- [ ] **Step 3: Implement in `Part::validate`**

Collect `self.variables` names into a `HashSet<&str>`, then for every feature sketch, for every `SketchConstraint::Distance { var: Some(name), .. } | Diameter { var: Some(name), .. }`, if the name is not in the set return `PartFileError::Invalid(format!("dimension bound to unknown variable '{name}'"))`.

- [ ] **Step 4: Run the full model suite**

Run: `cargo test -p model`
Expected: PASS (existing tests confirm old files without `variables` still load).

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/part.rs crates/model/tests/part_validation.rs
git commit -m "model: reject dimension bindings to unknown variables at load"
```

---

### Task 2: Panel "+" creates a standalone variable

**Files:**
- Modify: `crates/app/src/main.rs` (`ViewApp` helper near `apply_variable`; panel table at ~2441)
- Test: `crates/app/src/main.rs` `tests` module (next to the existing variables tests)

**Interfaces:**
- Consumes: `self.variables: Vec<model::Variable>`, `self.part_dirty`, the panel's deferred-mutation pattern (`applies`/`deletes` vectors).
- Produces: `fn next_variable_name(&self) -> String` (`var{n}`, first free `n` ≥ 1) and `fn add_variable(&mut self) -> String` (pushes `Variable { name: next_variable_name(), value: 1.0 }`, sets `part_dirty = true`, returns the name). The panel's "+" button calls `add_variable` through the deferred `adds: Vec<()>`-style collection used by `applies`/`deletes` — same frame, two clicks both land with distinct names.

- [ ] **Step 1: Write the failing unit tests** next to the existing variables tests:

```rust
#[test]
fn add_variable_creates_standalone_row() {
    // add_variable() on a fresh app: variables.len()==1, name "var1",
    // value 1.0, part_dirty true.
}

#[test]
fn add_variable_skips_taken_names() {
    // Push Variable{name:"var1"} manually; add_variable() -> "var2".
    // Push "var3" too; add_variable() -> "var2" (first free, not max+1 gap logic —
    // var2 still free here). Then delete "var2"; add_variable() -> "var2" again.
}
```

- [ ] **Step 2: Run the app tests to verify they fail**

Run: `cargo test -p app --bin cad-rs add_variable`
Expected: FAIL (method not defined).

- [ ] **Step 3: Implement `next_variable_name` and `add_variable`**

One `for` loop over `n in 1..` checking `variables.iter().any(|v| v.name == format!("var{n}"))`.

- [ ] **Step 4: Write the failing e2e** (GPU harness, pattern of `panel_midpoint_button_applies_e2e`; `.with_accessibility_check(false)` if widgets are unnamed):

```rust
#[test]
fn add_variable_button_renders_e2e() {
    // ViewApp::default(); enter_sketch(); click "+"; assert one variable row
    // exists with value 1.0 (assert on app state, not on visuals).
}
```

- [ ] **Step 5: Run the e2e to verify it fails**

Run: `cargo test -p app --bin cad-rs add_variable_button`
Expected: FAIL (no button yet).

- [ ] **Step 6: Implement the button** in the panel under the variables rows, after the `deletes` loop: an `adds` counter collected in the same deferred pattern (`if ui.button("+").clicked() { adds += 1 }`, then `for _ in 0..adds { self.add_variable(); }`).

- [ ] **Step 7: Run the full app suite**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS, including the new three.

- [ ] **Step 8: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: \"+\" button creates standalone user variables"
```

---

### Task 3: Whole-workspace validation

- [ ] **Step 1:** `cargo test --workspace` — expected: all pass (245 + new).
- [ ] **Step 2:** `cargo clippy --workspace` — expected: 0 `warning:` lines on default targets.
- [ ] **Step 3:** Fresh reviewer over the whole branch (`git diff main...HEAD`), one fix pass, then merge to `main` locally (standing rule), close the thread and move the card.
