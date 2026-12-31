# UX — Catppuccin Mocha Colors Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Re-skin the whole app in Catppuccin Mocha from one theme module: GPU shader channels, viewport background, egui panels/widgets, severity palette, and the properties-panel dimension color.

**Architecture:** New `crates/app/src/theme.rs` holds the Mocha tokens (`Color32` + `[f32; 3]` shader fractions), the egui-visuals application, and the severity mapping; every other color literal in the app traces to it. The shader keeps inline literals (wgsl can't see Rust consts) with the token named in a comment.

**Tech Stack:** Rust, egui/eframe, wgpu shader (WGSL).

**Spec:** `docs/superpowers/specs/2026-12-31-app-colors-catppuccin-design.md` (approved 2026-12-31 in the Inbox)

## Global Constraints

- Every color literal in `crates/app` must trace to a `theme.rs` token — no hand-picked strays.
- Severity hue mapping stands (the requester-decided green/yellow/red).
- Behavior tests are color-blind; only the two pin tests are added.

## Review Focus

1. **A stray off-palette literal survives** — e.g. another `Color32::from_rgb` or shader `vec4` missed by the sweep. *(Pinned: Task 1's Reviewer-check step greps for every literal and maps it to a token.)*
2. **Severity palette meaning drifts** — the hue mapping (green/yellow/red) is the requester's decision. *(Pinned: Task 1, `severity_colors_map_to_catppuccin_tokens`.)*
3. **egui visuals applied too late or not at all** — stock panels on first frame. *(Pinned: Task 1, `apply_egui_sets_panel_fill_to_mantle`; wired at `eframe::run_native` creation hook.)*
4. **Shader fractions drift from the hex tokens** — a commentless mismatch. *(Pinned by reviewer: each shader literal's comment names the token; fractions recomputed from hex/255.)*

---

### Task 1: theme module + full wiring

**Files:**
- Create: `crates/app/src/theme.rs`
- Modify: `crates/app/src/main.rs`, `crates/app/src/viewport.rs`

**Interfaces:**
- Consumes: existing `StatusSeverity` (main.rs), the SHADER literals (viewport.rs), `eframe::run_native`'s creation hook.
- Produces: `theme::{BASE, MANTLE, CRUST, SURFACE0, SURFACE1, SURFACE2, OVERLAY0, TEXT, SUBTEXT0, BLUE, LAVENDER, SAPPHIRE, GREEN, YELLOW, PEACH, MAUVE, RED}: egui::Color32`; `theme::apply_egui(ctx: &egui::Context)`; `theme::severity_color(sev) -> egui::Color32`.

- [ ] **Step 1: Write the failing tests** (in `theme.rs`'s `#[cfg(test)]`)

```rust
#[test]
fn severity_colors_map_to_catppuccin_tokens() {
    assert_eq!(severity_color(StatusSeverity::Info), TEXT);
    assert_eq!(severity_color(StatusSeverity::Success), GREEN);
    assert_eq!(severity_color(StatusSeverity::Warning), YELLOW);
    assert_eq!(severity_color(StatusSeverity::Error), RED);
}

#[test]
fn apply_egui_sets_panel_fill_to_mantle() {
    let mut ctx = egui::Context::default();
    apply_egui(&mut ctx);
    assert_eq!(ctx.style().visuals.panel_fill, MANTLE);
}
```
(`StatusSeverity` needs to be visible to theme.rs — move the enum into
theme.rs or re-export; keeping it in main.rs and passing the mapping as
`theme::severity_color(sev)` called from main.rs works if theme takes the
enum. Decision: **move `StatusSeverity` into theme.rs** — it is a
presentation concept, and main.rs imports it back.)

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app --bin cad-rs severity apply_egui`
Expected: FAIL — `unresolved import theme` (module doesn't exist)

- [ ] **Step 3: Implement `crates/app/src/theme.rs`**

Tokens (hex → `Color32::from_rgb`):
```text
BASE #1e1e2e, MANTLE #181825, CRUST #11111b, SURFACE0 #313244,
SURFACE1 #45475a, SURFACE2 #585b70, OVERLAY0 #6c7086, TEXT #cdd6f4,
SUBTEXT0 #a6adc8, BLUE #89b4fa, LAVENDER #b4befe, SAPPHIRE #74c7ec,
GREEN #a6e3a1, YELLOW #f9e2af, PEACH #fab387, MAUVE #cba6f7, RED #f38ba8
```
Plus the shader-fraction table (hex/255, in a `///` comment per triple):
```text
BASE      → [0.118, 0.118, 0.180]   SAPPHIRE → [0.455, 0.780, 0.925]
SURFACE0  → [0.192, 0.196, 0.267]   PEACH    → [0.980, 0.702, 0.529]
SURFACE1  → [0.271, 0.278, 0.353]   YELLOW   → [0.976, 0.886, 0.686]
SURFACE2  → [0.345, 0.357, 0.439]   MAUVE    → [0.796, 0.651, 0.969]
OVERLAY0  → [0.424, 0.439, 0.525]   LAVENDER → [0.706, 0.745, 0.996]
```
- `apply_egui(ctx)`: `Visuals { panel_fill: MANTLE, window_fill: MANTLE, extreme_bg_color: CRUST, faint_bg_color: SURFACE0, panel_fill hover via widgets: widget fills inactive `SURFACE0`, hovered `SURFACE1`, active `SURFACE1` — via `ctx.style_mut(|s| s.visuals.…)`; `override_text_color: Some(TEXT)`; weak text `SUBTEXT0`; `selection.bg_fill = BLUE gamma 50% alpha`. Keep rounding/fonts untouched.
- `severity_color(sev)`: Info → TEXT, Success → GREEN, Warning → YELLOW, Error → RED.
- Move `StatusSeverity` here (pub), `main.rs` imports it from theme.

- [ ] **Step 4: Wire everything**

- `main.rs`: `mod theme;`; creation hook applies it:
```rust
Box::new(|cc| {
    theme::apply_egui(&cc.egui_ctx);
    Ok(Box::new(ViewApp::default()))
}),
```
- `severity_color` in main.rs → delegate to `theme::severity_color` (or delete and call directly at the one call site).
- Panel bg (`rect_filled(…, from_rgb(24,24,28))`) → `theme::MANTLE`.
- `DIMENSION_COLOR` (properties panel) → `theme::MAUVE`.
- `viewport.rs`: `pub const BACKGROUND: egui::Color32 = crate::theme::BASE;`
- SHADER fragment updates (each with a `// <token>` comment):
```text
fs_mesh base:  SURFACE2  [0.345, 0.357, 0.439]
fs_line:       SURFACE1  [0.271, 0.278, 0.353]
fs_sketch:     SAPPHIRE  [0.455, 0.780, 0.925]
fs_highlight:  PEACH     [0.980, 0.702, 0.529]
fs_hover:      YELLOW    [0.976, 0.886, 0.686]
fs_dimension:  MAUVE     [0.796, 0.651, 0.969]
fs_dimension_highlight: LAVENDER [0.706, 0.745, 0.996]
fs_plane:      SURFACE0  [0.192, 0.196, 0.267] (keep 0.5 alpha)
fs_plane_edge: OVERLAY0  [0.424, 0.439, 0.525]
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p app --bin cad-rs && cargo clippy --workspace 2>&1 | grep -c "^warning"` → tests PASS, 0 warnings.

- [ ] **Step 6: Stray-literal sweep (review-focus pin)**

```bash
grep -rn "from_rgb(" crates/app/src --include="*.rs" | grep -v theme.rs
grep -rn "vec4<f32>([0-9]" crates/app/src/viewport.rs
```
Expected: only the theme-referenced call sites remain (every hit must be
a `theme::` constant); the shader hits are the 9 token-commented
fragments. Any stray gets tokenized.

- [ ] **Step 7: Commit**

```bash
git add crates/app/src/theme.rs crates/app/src/main.rs crates/app/src/viewport.rs
git commit -m "theme: Catppuccin Mocha across shader, panels, severity, labels"
```

---

### Task 2: Validation, review, merge

- [ ] **Step 1:** `cargo test --workspace` (GPU flakes → serial rerun `-- --test-threads=1`); `cargo clippy --workspace 2>&1 | grep -c "^warning"` = 0.
- [ ] **Step 2:** Fresh whole-branch reviewer subagent; one fix pass.
- [ ] **Step 3:** Merge to `main` locally (standing rule); no bead for this one — close the thread and move the Board card to Done. Push only on explicit ask.
- [ ] **Step 4:** Manual acceptance (user): open the app — dark Mocha workspace, sapphire sketch lines, peach selection, mauve dimensions, dark readable panels, green/yellow/red status messages.
