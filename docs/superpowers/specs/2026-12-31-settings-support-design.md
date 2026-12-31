# Settings support — design (short)

Date: 2026-12-31
Status: approved (short design approved in the Inbox 2026-12-31)
Board card: "Sketch - Settings support" (crd_01MB70EY39DJ1E83QBR8TWFDFN)

## Intent and why

The app has no user-settings infrastructure: every preference is either a
hardcoded default or a runtime-only flag. The app needs a settings file
persisted across restarts, with the first setting being **View → Show
points** — a toggle for the per-point markers in the sketch view, in the
View menu next to "Show planes".

## Goals

- `crates/app/src/settings.rs`: `Settings { show_points: bool }` — serde
  JSON, defaults-on (today's behavior), `load_from(path)` (missing or
  malformed file → defaults, never a crash), `save_to(path)`.
- File: `$HOME/.config/cad-rs/settings.json`, created on first save; the
  path builder reads HOME and is injectable for tests.
- The app loads settings at startup and into `ViewApp` (the app-level
  constructor takes settings; `ViewApp::default()` used by tests stays
  defaults-on).
- View menu gains "Show points" beside "Show planes"; toggling flips the
  flag and saves the settings file immediately.
- Rendering: the toggle hides the per-point markers only. The **origin
  marker always stays** (the sketch anchor), and snapping/selection keep
  working — hidden points are skappable, just not drawn.

## Non-goals (this change)

- No settings UI beyond the one View-menu checkbox.
- `show_planes` stays a plain runtime flag (not persisted) unless the
  requester asks.
- No theme/window-geometry persistence.

## Anti-goals (would make this a failure)

- A malformed or missing settings file blocking app startup.
- A hidden point becoming unskappable or unselectable.

## Approaches considered

1. **Own JSON file (chosen).** Same serialization stack as part files,
   tiny struct, tolerant load, injectable path for tests.
2. **eframe's `Storage`** — rejected: tied to app persistence keys and
   not exercisable headlessly in the harness; more machinery than a
   two-field file needs.
3. **Persist all View flags generically** — rejected: YAGNI; one typed
   field now, more fields are one line each later.

## Design (decided)

**`crates/app/src/settings.rs` (new)**

- `#[derive(Serialize, Deserialize)] pub struct Settings { pub
  show_points: bool }` with `impl Default` (show_points = true) and
  `#[serde(default)]` on fields so future files with missing keys load.
- `pub fn load_from(path: &Path) -> Settings` — read + parse; any failure
  (Io/Json) → `Default` + stderr note.
- `pub fn save_to(&self, path: &Path) -> std::io::Result<()>` — create
  parent dirs, write pretty JSON.
- `pub fn default_path() -> Option<PathBuf>` — HOME + `.config/cad-rs/
  settings.json`; None when HOME is unset (caller falls back to
  defaults).

**`crates/app/src/main.rs`**

- `ViewApp` gains `show_points: bool` (default true).
- `ViewApp::from_settings(settings: Settings)` — same as `Default` with
  the settings' values.
- View menu: `ui.checkbox(&mut self.show_points, "Show points")`; when the
  value changed this frame (egui checkbox response `changed()`), save
  settings to the default path (failure → stderr note, flag stays).
- `main()`: `Settings::load_from(default_path)` → `from_settings`.
- `sketch_segments`: point-marker loop skips non-origin points when
  `!show_points` (origin marker unconditional).

## Left to the builder

- Exact save-failure handling wording (stderr note; non-fatal).
- Whether `changed()` detection uses egui's response or a previous-value
  compare (either; keep it small).

## Tests

- `settings.rs`: roundtrip save/load; missing file → defaults; malformed
  file → defaults; `default_path` ends with the expected suffix.
- App: marker rendering respects the flag (sketch_segments emits point
  markers when on, skips them when off — origin marker always present);
  direct unit tests, no GPU.
- E2E (GPU harness, mirrors the Show-planes test): View menu → "Show
  points" toggles the flag both ways.

## Validation (acceptance)

1. Toggle "Show points" off — markers vanish (origin stays); sketching
   and snapping still work; restart the app — the toggle persisted.
2. Corrupt the settings file — the app starts with defaults, no crash.
3. Full suite green, clippy 0; fresh branch review + one fix pass; merge
   to main per the standing rule.
