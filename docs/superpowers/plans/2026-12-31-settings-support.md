# Settings Support Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A persisted user-settings file (`$HOME/.config/cad-rs/settings.json`) with the first setting **View → Show points** — a View-menu toggle for the per-point sketch markers, saved on change, loaded at startup.

**Architecture:** A small `settings.rs` module (serde JSON, defaults-on, tolerant load, injectable path) + app wiring: `ViewApp` gains `show_points` and a `from_settings` constructor, the View menu gains the checkbox, the point-marker loop respects it, and the startup hook loads the file.

**Tech Stack:** Rust, serde JSON, egui menus, existing test patterns.

**Spec:** `docs/superpowers/specs/2026-12-31-settings-support-design.md` (approved 2026-12-31 in the Inbox)

## Global Constraints

- A malformed or missing settings file never blocks startup — defaults, stderr note.
- The origin marker is never hidden; hidden points stay skappable and selectable.
- `show_planes` stays runtime-only (spec non-goal).
- `ViewApp::default()` (test constructor) stays defaults-on.

## Review Focus

1. **A malformed settings file blocks startup** — must fall back to defaults. *(Pinned: Task 1, `malformed_file_yields_defaults`.)*
2. **Hidden points become unskappable** — snapping must ignore rendering. *(Pinned: Task 2, `hidden_points_still_snap`.)*
3. **The origin marker disappears with points** — the anchor must always render. *(Pinned: Task 2, `point_markers_respect_flag`.)*
4. **No HOME (no settings path) kills the app** — the caller must fall back to defaults. *(Pinned: Task 1, `default_path_without_home_is_none` + Task 2 startup fallback.)*
5. **A failed settings save reverts or breaks the toggle** — the flag flips, the save fails softly. *(Pinned: Task 2, `failed_save_keeps_toggle`.)*

---

### Task 1: Settings module

**Files:**
- Create: `crates/app/src/settings.rs`
- Modify: `crates/app/src/main.rs` (add `mod settings;`), `crates/app/Cargo.toml` (add `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"` — declared per-crate in this workspace, as model does)

**Interfaces:**
- Consumes: serde (already a dependency via eframe/egui? — serde with `derive` is in the workspace; if `crates/app` lacks a direct serde dependency, add it).
- Produces (Task 2 depends on these):
  - `settings::Settings { pub show_points: bool }`, `Default` → `show_points: true`
  - `Settings::load_from(path: &Path) -> Settings`
  - `Settings::save_to(&self, path: &Path) -> std::io::Result<()>`
  - `Settings::default_path() -> Option<PathBuf>`

- [ ] **Step 1: Write the failing tests** (in `settings.rs` `#[cfg(test)]`)

```rust
#[test]
fn roundtrips_save_load() {
    let path = std::env::temp_dir().join(format!("cadrs-set-{}.json", std::process::id()));
    let s = Settings { show_points: false };
    s.save_to(&path).unwrap();
    assert!(!Settings::load_from(&path).show_points);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn missing_file_yields_defaults() {
    let path = std::env::temp_dir().join("cadrs-set-nonexistent.json");
    let _ = std::fs::remove_file(&path);
    assert!(Settings::load_from(&path).show_points);
}

#[test]
fn malformed_file_yields_defaults() {
    let path = std::env::temp_dir().join(format!("cadrs-set-bad-{}.json", std::process::id()));
    std::fs::write(&path, "not json at all").unwrap();
    assert!(Settings::load_from(&path).show_points);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn future_file_with_missing_keys_loads() {
    let path = std::env::temp_dir().join(format!("cadrs-set-fut-{}.json", std::process::id()));
    std::fs::write(&path, "{}").unwrap();
    assert!(Settings::load_from(&path).show_points);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn default_path_without_home_is_none() {
    // Pure variant: no process-env mutation (tests run in parallel).
    assert!(Settings::default_path_from(None).is_none());
}

#[test]
fn default_path_uses_config_dir() {
    let p = Settings::default_path_from(Some("/home/tester".into())).unwrap();
    assert!(p.ends_with(".config/cad-rs/settings.json"), "got {p:?}");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs settings` (module absent → compile error = RED)

- [ ] **Step 3: Implement `crates/app/src/settings.rs`**

```rust
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_true")]
    pub show_points: bool,
}

fn default_true() -> bool { true }

impl Default for Settings {
    fn default() -> Self { Self { show_points: true } }
}

impl Settings {
    /// Missing or malformed file → defaults (a bad settings file must
    /// never block startup); the reason goes to stderr.
    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
        {
            Some(s) => s,
            None => {
                eprintln!("settings: using defaults (unreadable or missing {path:?})");
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    /// `$HOME/.config/cad-rs/settings.json`; None when HOME is unset
    /// (the caller falls back to defaults).
    pub fn default_path() -> Option<PathBuf> {
        Self::default_path_from(std::env::var("HOME").ok())
    }

    /// The pure core of `default_path` — env-free for tests.
    fn default_path_from(home: Option<String>) -> Option<PathBuf> {
        Some(PathBuf::from(home?).join(".config/cad-rs/settings.json"))
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs settings` → PASS (new tests; existing suite untouched)

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/settings.rs crates/app/src/main.rs crates/app/Cargo.toml
git commit -m "settings: persisted user settings module (defaults-on, tolerant load)"
```

---

### Task 2: App wiring — flag, menu, save, rendering

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `settings::{Settings, Settings::default_path}` (Task 1); the View-menu block, the point-marker loop in `sketch_segments`, `ViewApp::default`'s field list.
- Produces: `ViewApp::from_settings(settings: Settings) -> Self`; `ViewApp.show_points: bool`.

- [ ] **Step 1: Write the failing tests** (in `mod tests`)

```rust
#[test]
fn point_markers_respect_flag() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(10.0, 10.0);
    app.sketch_dirty = true;
    let with_markers = app.sketch_segments(None).normal.len();
    app.show_points = false;
    app.sketch_dirty = true;
    let without = app.sketch_segments(None).normal.len();
    assert!(without < with_markers, "markers suppressed");
    // The origin marker always stays.
    assert!(without > 0, "origin marker still rendered");
    let _ = a;
}

#[test]
fn hidden_points_still_snap() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(10.0, 10.0);
    app.show_points = false;
    assert_eq!(app.nearby_point((10.0, 10.0), &[]), Some(a), "snapping ignores rendering");
}

#[test]
fn from_settings_applies_flag() {
    let app = ViewApp::from_settings(Settings { show_points: false });
    assert!(!app.show_points);
    let app = ViewApp::from_settings(Settings::default());
    assert!(app.show_points);
}

#[test]
fn failed_save_keeps_toggle() {
    // Saving to an unwritable path must not revert the flag or panic.
    let mut app = ViewApp::default();
    app.enter_sketch();
    let before = app.show_points;
    app.show_points = !before;
    let unwritable = std::path::PathBuf::from("/proc/nonexistent/settings.json");
    app.save_settings_to(Some(unwritable));
    assert_eq!(app.show_points, !before, "flag stands regardless of save result");
}

// Real menu interaction through the headless eframe harness (GPU), mirroring
// the Show planes test.
#[test]
fn view_menu_toggles_show_points_e2e() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(800.0, 600.0))
        .wgpu()
        .build_eframe(|_cc| ViewApp::default());
    assert!(harness.state().show_points, "starts on");

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Show points").click();
    harness.run();
    assert!(!harness.state().show_points, "toggled off");

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Show points").click();
    harness.run();
    assert!(harness.state().show_points, "toggled back on");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app point_markers_respect hidden_points_still from_settings_applies failed_save_keeps` (one filter per run)
Expected: FAIL — `no field show_points`, `no method from_settings`, `no method save_settings`

- [ ] **Step 3: Implement in `crates/app/src/main.rs`**

- `ViewApp`: `pub show_points: bool` field; `Default` sets `show_points: true`; constructor:
```rust
/// The production constructor: startup settings drive the flags.
pub fn from_settings(settings: Settings) -> Self {
    let mut app = Self::default();
    app.show_points = settings.show_points;
    app
}
```
- View menu (beside Show planes):
```rust
if ui.checkbox(&mut self.show_points, "Show points").changed() {
    self.save_settings();
}
```
- Save helper (non-fatal; the path is injectable so tests never touch the
user's real settings file):
```rust
/// Persist settings after a change; a failure is a stderr note — the
/// toggle stands regardless.
fn save_settings(&self) {
    self.save_settings_to(Settings::default_path());
}

fn save_settings_to(&self, path: Option<std::path::PathBuf>) {
    let Some(path) = path else { return };
    let s = Settings { show_points: self.show_points };
    if let Err(e) = s.save_to(&path) {
        eprintln!("settings: save failed: {e}");
    }
}
```
- Point-marker loop in `sketch_segments`: guard the loop body with
`if !self.show_points { /* skip non-origin markers; origin block below is
unconditional */ }` — per the recon, the origin is NOT in the loop (it has
its own marker block), so a single `if self.show_points` around the
per-point loop suffices.
- `main()`: build the app from settings inside the creation hook:
```rust
Box::new(|cc| {
    theme::apply_egui(&cc.egui_ctx);
    let settings = match Settings::default_path() {
        Some(path) => Settings::load_from(&path),
        None => Settings::default(),
    };
    Ok(Box::new(ViewApp::from_settings(settings)))
}),
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs` → PASS

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: View→Show points toggle persisted to the settings file"
```

---

### Task 3: Validation, review, merge

- [ ] **Step 1:** `cargo test --workspace`; `cargo clippy --workspace 2>&1 | grep -c "^warning"` = 0.
- [ ] **Step 2:** Fresh whole-branch reviewer subagent; one fix pass.
- [ ] **Step 3:** Merge to `main` locally (standing rule); close the thread, move the Board card to Done. Push only on explicit ask.
- [ ] **Step 4:** Manual acceptance (user): toggle View → Show points off — markers vanish (origin stays), sketching/snapping still work; restart — persisted; corrupt the settings file — app starts with defaults.
