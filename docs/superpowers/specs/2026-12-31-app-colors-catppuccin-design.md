# UX — App colors (Catppuccin Mocha) — design (short)

Date: 2026-12-31
Status: approved (mapping table approved in the Inbox 2026-12-31)
Board card: "UX - App colors" (crd_01MB6Z6MADFFBK30GE0S71T6YZ)

## Intent and why

Give the app a coherent, deliberate color system: Catppuccin **Mocha** (the
darkest flavor — the requester's "darker palette"), applied to every color
touchpoint: the GPU shader channels, the viewport background, the status
severity palette, the properties-panel labels, and egui's panel/widget
theme. Today the colors are scattered literals — a light-grey viewport
background against a stock-dark panel theme — with no shared source.

## Goals

- One theme module (`crates/app/src/theme.rs`) holding the Mocha tokens
  used, with both `Color32` and `[f32; 3]` forms where the shader needs
  them.
- GPU channels (`crates/app/src/viewport.rs` SHADER) recolored:
  mesh surface `surface2`, mesh edges `overlay0`, sketch lines `sapphire`,
  selection highlight `peach`, hover `yellow`, dimensions `mauve`
  (hovered `lavender`), plane fill `surface0` translucent, plane edges
  `overlay0`.
- Viewport background (viewport.rs `BACKGROUND`): Mocha `base` #1e1e2e.
- egui Visuals set once at startup: panels `mantle` #181825, window/extreme
  backgrounds darker, widget fills `surface0`/`surface1`, text `text`
  #cdd6f4, weak text `subtext0`, selection `blue` #89b4fa translucent.
- Severity palette keeps its hue mapping (the requester-decided
  green/yellow/red), shades become Catppuccin: success/info `green`
  #a6e3a1 (info neutral: `text`), warning `yellow` #f9e2af, error `red`
  #f38ba8.
- Properties-panel dimension color (DIMENSION_COLOR) → `mauve`.

## Non-goals (this change)

- No theme switcher, no light (Latte) variant, no user config.
- No layout/spacing/icon changes — colors only.
- No changes to what each color *means* (severity hue mapping stands).

## Anti-goals (would make this a failure)

- Any hand-picked off-palette color left behind (every literal must trace
  to a Mocha token in `theme.rs`).
- Contrast failures: text unreadable against panels, sketch lines lost
  against the viewport background.

## Constraints

- The shader reads `[f32; 3]` linear-component literals inline (wgsl has
  no access to Rust consts) — the theme module documents the exact
  fractions next to each hex, and the two stay in sync by review.
- egui visuals must be set before the first frame (app startup, before
  any panel code runs).

## Design (decided)

**`crates/app/src/theme.rs` (new)** — Mocha constants:

- `BASE #1e1e2e`, `MANTLE #181825`, `CRUST #11111b`, `SURFACE0 #313244`,
  `SURFACE1 #45475a`, `SURFACE2 #585b70`, `OVERLAY0 #6c7086`, `TEXT
  #cdd6f4`, `SUBTEXT0 #a6adc8`, `BLUE #89b4fa`, `LAVENDER #b4befe`,
  `SAPPHIRE #74c7ec`, `GREEN #a6e3a1`, `YELLOW #f9e2af`, `PEACH #fab387`,
  `MAUVE #cba6f7`, `RED #f38ba8`.
- `fn apply_egui(egui: &mut egui::Context)` — panels `MANTLE`, extreme bg
  `CRUST`, widget fills `SURFACE0`/hover `SURFACE1`, text `TEXT`, weak
  `SUBTEXT0`, selection `BLUE` at ~50% alpha.
- `fn severity_color(sev) -> Color32` moves here from main.rs (mapping:
  Info → TEXT, Success → GREEN, Warning → YELLOW, Error → RED).

**`crates/app/src/viewport.rs`** — `BACKGROUND = theme::BASE`; SHADER
fragment colors re-derived from the tokens (linear sRGB fractions of each
hex; comments name the token per fragment).

**`crates/app/src/main.rs`** — severity_color delegates to `theme` (or is
replaced by it); panel bg literal (24,24,28) → `theme::MANTLE`;
DIMENSION_COLOR → `theme::MAUVE`; `apply_egui` called at startup.

## Left to the builder

- Exact widget-visual mapping within the tokens above (hovered/active
  shades, rounding unchanged).
- Whether DIMENSION_COLOR and the dimension-channel shader share one
  constant via theme (they should — same mauve).

## Tests

- Pin `severity_color` mapping (each severity → its token).
- Pin egui `panel_fill` == MANTLE after `apply_egui`.
- Kittest/behavior tests are color-blind (accessibility tree) — no other
  test churn expected.

## Validation (acceptance)

1. `cargo test` green; clippy 0.
2. Every color literal in the app traces to `theme.rs` (reviewer check).
3. User opens the app: dark Mocha workspace, sketch lines sapphire,
   selection peach, dimensions mauve, panels dark with readable text,
   status messages green/yellow/red.
