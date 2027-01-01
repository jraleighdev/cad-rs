# Variables - User variables — Design

Date: 2027-01-01
Status: approved (Inbox thread msg_01MB7AWPYAW95K5QC188AFDYZZ, "Approved")

## Intent and why

A variable today can only be born by typing a name into a dimension's
name box. The user wants variables that exist on their own — created and
managed in the Variables table without ever touching a dimension — as
the groundwork for the equations slice (Variables - Equations card),
whose expressions will reference these named numbers.

## Current state (what was read)

- `Variable { name, value }` (`crates/model/src/part.rs`), persisted as
  `Part.variables` (serde default — old files load).
- `crates/app/src/main.rs`:
  - `apply_variable` (1088): set value, push into every bound dimension
    in the live sketch, re-solve once; creates the row if new.
  - `rename_variable` (1116): refuses blank/duplicate, rewrites bindings.
  - `delete_variable` (1145): dims unbind, keep their value.
  - `bind_by_name` (1163): the only creation path — a name typed into a
    dimension's name box creates the variable at the dimension's value.
  - Panel variables table (2441): name box (rename), value DragValue
    (applies), bound count, X (delete). No add button.
  - `save_to_path` copies `self.variables` into the part; `open_from_path`
    clones them back. `new_part` clears; sketch-level Clear keeps them.

## Goals

- Create a standalone user variable from the Variables table (a "+"
  button): first free `var1`, `var2`, … at value 1.0.
- All existing table behavior works unchanged on the new row: rename,
  value edit (applies to bound dims), bound count, delete.
- Part-file validation tightens: a dimension bound to a variable name
  that is not in the file's `variables` table is an invalid file
  (`PartFileError::Invalid`), same spirit as the entity-reference checks.

## Non-goals

- No expressions/equations (Variables - Equations card).
- No units (Variables - Units card).
- No new binding UI — binding stays via the dimension name box.

## Approach (chosen)

Add the creation button in the app panel; model needs no new types.
Rejected: creating via a menu item or command — the table is where
variables live and the panel is the single surface for them.

## Details

- Name generation: `var1`, `var2`, … first integer whose name is not
  taken (`format!("var{n}")`).
- Default value 1.0: dimensions clamp at 0.01, so a variable later bound
  to a dimension must be a sane positive number; 0 would instantly be
  out of range.
- The button marks the part dirty.
- Validation belongs in `Part::validate`: for every feature sketch, every
  `Distance`/`Diameter` constraint's `var: Some(name)` must match a name
  in `Part.variables`. (Standalone variables with no bindings are fine.)

## What's left to the builder

Test placement follows the house pattern: app tests next to the existing
variables tests in `main.rs`; model validation tests in
`crates/model/tests/part_validation.rs`.
