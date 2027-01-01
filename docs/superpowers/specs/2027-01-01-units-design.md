# Variables - Units — Design

Date: 2027-01-01
Status: approved (Inbox thread msg_01MB7CKDS3BY5EYZ0705NRMNSK, "Approved")

## Intent and why

Dimension and variable values are bare numbers with no unit story: the
whole app is implicitly millimeters, labels render "25.0" with no unit,
and there is no way to express a count (how many items) as opposed to a
length. The user wants: a per-document default measurement unit
(distinct from a bare integer), explicit unit suffixes on entry, and a
unitless "UL" for counts — groundwork the equations slice will consume.

## Current state (what was read)

- Storage: everything internal is mm. `Distance`/`Diameter` carry plain
  f64 values; sketch coordinates, snap radii, dash lengths — all mm.
- Labels: `dimension_labels` (app main.rs ~2152) renders
  `format!("{value:.1}")`, `⌀{value:.1}`, `R{:.1}` — no unit suffix.
- Entry: dimension name box number path (`bind_by_name`, ~1184) parses
  plain f64 ("inf"/"NaN" take the name path; non-finite must never reach
  the solver); panel value cells are `DragValue` on the raw mm f64.
- Per-document store: `Part` (variables already added there, serde
  default). Per-app store: `Settings` (show_points only).
- Part name has no in-app editor; the side panel (both modes) hosts the
  Variables table under a "Variables" heading.

## Goals

- Per-part default unit: `Part.unit: Unit` (`Mm` | `In`), serde default
  `Mm` — old files load untouched. Storage stays mm internally; only
  entry and display scale (In = ×25.4).
- Unit labels: dimension labels show the part's unit ("25.0 mm" /
  "1.0 in"), including ⌀ and R.
- Suffix-aware value entry everywhere a value is typed: bare = the
  part's unit; explicit suffix overrides ("2cm", "1in", "50mm").
- Unitless counts: a variable value typed "4 ul" (or "4ul") is a count —
  shown with no suffix. `Variable` gains a unitless flag (serde default
  false). A dimension can never be unitless: "4ul" on a dimension is a
  yellow refusal.
- The default unit is settable in-app: an mm/in dropdown next to the
  "Variables" heading in the side panel.

## Non-goals

- Equations (Variables - Equations card consumes this groundwork).
- Other unit families (temperature, angles) or more length units — only
  mm, in for the default; cm accepted as an entry suffix only.
- Per-dimension unit override — a dimension is always in the part's unit.

## Approach (chosen)

Approach B from the thread: per-document default unit + suffix parsing +
unit labels + UL counts. Rejected: suffix-only (A) — no "default
measurement" for bare numbers; per-app setting (C) — wrong when two open
parts use different units. The user picked B and added UL for counts.

## Details

- `Unit` lives in the model crate next to `Variable`; `IN_TO_MM = 25.4`.
- Suffix parsing is one shared model function:
  `parse_measure(text, default_unit) -> Result<Measure, String>` where
  `Measure` distinguishes length (mm f64, from bare/mm/cm/in) from
  unitless (UL). Callers refuse the variant they can't take (dimension →
  UL refused; variable → any accepted). Parsing is case-insensitive,
  whitespace-tolerant; an unknown suffix or junk is a refusal with a
  message that names the input.
- Display conversion is one shared model function: mm f64 + part unit →
  display text ("25.0", "1.0" scaled) — the app appends the suffix.
- Panel DragValues (dimension and variable value cells) get egui
  custom formatter/parser so they edit in the document's unit; a
  unitless variable's cell edits the bare count.
- The dropdown marks the part dirty on change; changing the unit
  rescales display and entry only — stored mm values are never rewritten.
- Labels: the label text gains a space + unit suffix ("mm"/"in");
  unitless variables render their value with no suffix. Dimension labels
  always show a unit (a dimension can't be unitless).

## What's left to the builder

Test placement follows the house pattern: model parsing/conversion tests
near the variables tests (new `crates/model/tests/units.rs`), app entry
tests next to the existing `bind_by_name` tests, label tests next to
`dimension_labels_list_text_and_anchors`, e2e for the dropdown next to
the variables-table e2e.
