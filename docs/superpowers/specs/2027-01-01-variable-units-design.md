# Variables - Unit per variable — Design

Date: 2027-01-01
Status: approved (Inbox thread msg_01MB7F8TYX7ARRDYKE1EXSE21C, "Approved")

## Intent and why

A variable today is either a length (displayed in the part's unit) or a
count (`unitless: bool`, bare integer). There is no way to pin one
variable to inches on an mm part. The user wants each user variable to
carry its own unit type, selectable per row — groundwork the equations
slice will consume (bead `cad-rs-5dj`).

## Current state (what was read)

- `Variable { name, value, unitless: bool }` (`crates/model/src/part.rs`),
  serde default on `unitless`; old files load.
- `crates/model/src/units.rs`: `Unit { Mm, In }` (`suffix()`),
  `parse_measure(text, default)`, `format_value(mm, unit)`, `IN_TO_MM`.
- `crates/app/src/main.rs`:
  - Variables row: name box, DragValue value cell (formatter
    `cell_text(value, unit, unitless)` — integer for unitless, doc-unit
    otherwise; parser `parse_cell(text, unit, true, unitless_row)` —
    bare on a count row stays an unscaled count), "N dim" label, X.
  - The cell parser records unitless-ness via a per-frame
    `RefCell<Vec<(String, bool)>>` consumed by
    `set_variable_unitless(name, flag)` after the rows loop.
  - `apply_variable` pushes the raw stored value into bound dimensions.
  - `add_variable` creates `var{n}` at 1.0.

## Goals

- Per-row unit dropdown in the Variables table with four choices:
  **def** (follows the part's unit), **mm**, **in**, **ul**.
- A variable pinned to a length unit shows and reads that unit
  regardless of the part's unit ("2" on an in-pinned row = 50.8 mm
  stored); **ul** keeps integer counts. An explicit typed suffix still
  overrides at entry time.
- Display and entry follow the row's resolved unit; storage stays mm.

## Non-goals

- New unit families (still mm/in + counts).
- No conversion of stored values when a row's unit changes — it
  re-labels and re-scales entry only (like the part dropdown; changing
  "in" → "mm" on a pinned row re-displays the same stored mm).
- The part-level default-unit control stays where it is until the
  Document settings work (`cad-rs-v8g`) moves it.

## Approach (chosen)

Per-row `Option<Unit>` on `Variable`; the existing `unitless` flag stays
in the file format and keeps winning as "ul", so old files load
untouched and no migration is needed. Rejected: replacing `unitless`
with a single enum field — would need a custom deserializer for the old
`unitless` key; two fields with one clear accessor is smaller.

## Details

- `Variable.unit: Option<Unit>` (`#[serde(default)]`, `None` = default).
  Invariant: `unitless == true` ⇒ treated as "ul" regardless of `unit`.
- One accessor in the model: `Variable::resolved_unit(&self) -> VarUnit`
  where `VarUnit { Default, Length(Unit), Count }` — the app matches on
  this instead of reading two fields (consumed by display, entry, and
  the equations slice later).
- Row dropdown: an `egui::ComboBox` per row (`selected_text` shows the
  current choice; items def/mm/in/ul), deferred through the panel's
  pattern calling `set_variable_unit(name, choice)` (changed 2027-01-01
  from four buttons per the user's space feedback):
  - def → `unit: None, unitless: false`
  - mm/in → `unit: Some(u), unitless: false`
  - ul → `unit: None, unitless: true`
  Only a real change marks the part dirty.
- Display (`cell_text`) and entry (`parse_cell`) resolve the row's unit
  via the accessor: Default → part's unit (today's behavior exactly);
  Length(u) → that unit (bare = that unit; suffix overrides); Count →
  integer display, bare stays an unscaled count (explicit length
  suffixes convert, as built in the units slice).
- `set_variable_unitless` is superseded by `set_variable_unit`; the
  per-frame `RefCell` side-channel now records the parsed flag and the
  same consumption loop applies it (parser output is still just the
  unitless-ness — the row's unit choice governs scaling).
- `add_variable` stays def/mm (unit None, unitless false).

## What's left to the builder

Model tests next to `crates/model/tests/units.rs`; app tests next to the
variables tests; e2e for the row dropdown next to
`unit_dropdown_sets_the_part_unit_e2e`.
