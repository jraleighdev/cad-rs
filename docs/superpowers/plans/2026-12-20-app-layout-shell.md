# App Layout Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the three-panel CAD shell — menu bar (File/Edit/Sketch), context-aware toolbar, left Feature Tree, right properties panel — over the current single-sketch model.

**Architecture:** Pure UI restructuring inside `crates/app/src/main.rs`: the existing hand-rolled toolbar row and floating Dimensions window become egui panels (`TopBottomPanel` for menu+toolbar, `SidePanel::left` for the tree, `SidePanel::right` for properties). All app logic (Mode/Tool/Selection, sketching, solving, camera) is untouched; each panel is one private helper method on `ViewApp` called from `ui()` in order.

**Tech Stack:** eframe/egui 0.38, egui_kittest for UI tests (existing pattern; `E2E=1` gates the wgpu-backed harness).

**Spec:** `docs/superpowers/specs/2026-12-20-app-layout-design.md`

## Global Constraints

- No document model, no extrude, no preferences persistence in this slice (spec Non-goals).
- All existing tests must keep passing; the sketching flow (tools, constraints, solving, drag) is unchanged.
- The UI must render and be testable without wgpu/GPU (existing pattern in `main.rs` `ui()`: all chrome first, render state last).
- Toolbar content: mode toggle always; Line/Circle tools, plane picker (XY/YZ/XZ), Clear only in Sketch mode; solve-status label always.
- Feature tree placeholder: "Part" → "Feature 1" → "Sketch 1"; clicking "Sketch 1" enters sketch mode.

## Review Focus

- **Label ambiguity:** the new "Sketch" menu and the existing mode-toggle button labelled "Sketch" collide for kittest `get_by_label`. Menu entries must use distinct labels where tests need them ("Sketch" menu items: "Line", "Circle", "Clear sketch"); pin with the Task 5 ambiguity test.
- **No-GPU path:** panels must draw with `frame.wgpu_render_state() == None`; the no-GPU early-return stays last. Pin: existing kittest harness (wgpu off) still passes in Task 5.
- **Viewport click routing:** viewport click surface must be the remaining rect after panels (egui handles this via `available_rect_before_wrap`); a click in the center still reaches the sketch. Pin: Task 5's click-routing test.
- **Sketch flow regression:** selection, constraints, dimensions edits survive the move from floating window to side panel. Pin: existing unit tests (unchanged) + Task 3's properties test.

---

### Task 1: Menu bar — File, Edit, Sketch

**Files:**
- Modify: `crates/app/src/main.rs` (replace the `File` menu_button block in `ui()`)

**Interfaces:**
- Consumes: existing `export_stl_dialog()`, `delete_selected()`, `Tool` enum, `cancel_tool()`/Clear reset logic.
- Produces: `fn menu_bar(&mut self, ui: &mut egui::Ui)` — called first from `ui()`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn menu_bar_has_edit_and_sketch_menus() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let edit_items = edit_menu_items(); // returns Vec<&'static str>: ["Delete selected"]
    assert_eq!(edit_items, vec!["Delete selected"]);
    let sketch_items = sketch_menu_items(); // ["Line", "Circle", "Clear sketch"]
    assert_eq!(sketch_items, vec!["Line", "Circle", "Clear sketch"]);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cad-rs --lib menu_bar_has_edit_and_sketch_menus`
Expected: FAIL (functions don't exist)

- [ ] **Step 3: Implement `menu_bar` in `crates/app/src/main.rs`**

Three `ui.menu_button` blocks: File ("Export STL…", "Quit" — unchanged), Edit ("Delete selected" → `delete_selected()`, disabled when `selected.is_empty()`), Sketch ("Line", "Circle", "Clear sketch" — same actions as the toolbar buttons). Extract the three into `menu_bar(&mut self, ui)` called from `ui()`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cad-rs --lib menu_bar_has_edit_and_sketch_menus`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: menu bar with File, Edit, Sketch menus"
```

---

### Task 2: Context-aware toolbar

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `Mode`, `Tool`, `status_text()`, `select_plane()`, existing tool-button reset logic.
- Produces: `fn toolbar(&mut self, ui: &mut egui::Ui)` — called after `menu_bar` from `ui()`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn toolbar_is_context_aware() {
    let mut app = ViewApp::default();
    // Sketch mode: tool buttons offered.
    assert_eq!(toolbar_tools(app.mode), vec!["Line", "Circle", "Clear"]);
    // Orbit (3D) mode: no sketch tools.
    app.mode = Mode::Orbit;
    assert!(toolbar_tools(app.mode).is_empty());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cad-rs --lib toolbar_is_context_aware`
Expected: FAIL (function doesn't exist)

- [ ] **Step 3: Implement `toolbar` in `crates/app/src/main.rs`**

Move the existing horizontal toolbar row into `fn toolbar(&mut self, ui: &mut egui::Ui)`: mode toggle always; the `if self.mode == Mode::Sketch` block (Line/Circle buttons, plane picker, Clear) keeps its current guard — that guard IS the context-awareness. Status label stays in the toolbar (always visible).

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cad-rs --lib toolbar_is_context_aware`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: context-aware toolbar (sketch tools in sketch mode only)"
```

---

### Task 3: Right properties panel (replaces floating Dimensions window)

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: the entire body of the current `egui::Window::new("Dimensions")` block (constraint list, DragValue edits, selection-action buttons, solve-status text, `re_solve_needed` handling).
- Produces: `fn properties_panel(&mut self, ctx: &egui::Context)` — called after `toolbar` from `ui()`; returns nothing, re-solve side-effect handled internally as today.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn properties_panel_heading_is_dimensions() {
    // The panel's title text, rendered as a fixed right panel (not a window).
    assert_eq!(properties_panel_title(), "Dimensions");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cad-rs --lib properties_panel_heading_is_dimensions`
Expected: FAIL (function doesn't exist)

- [ ] **Step 3: Implement `properties_panel` in `crates/app/src/main.rs`**

Replace `egui::Window::new("Dimensions").anchor(...).show(...)` with
`egui::SidePanel::right("Properties").resizable(true).default_width(220.0).show(ctx, |ui| { ui.heading("Dimensions"); ... })` — body unchanged (drag it verbatim from the Window closure). Sketch mode only, same as today.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cad-rs --lib properties_panel_heading_is_dimensions`
Expected: PASS, plus all pre-existing tests still pass (`cargo test -p cad-rs`)

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: properties panel replaces floating Dimensions window"
```

---

### Task 4: Left Feature Tree panel (placeholder)

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `enter_sketch()`, `select_plane()`, `self.sketch.plane`.
- Produces: `fn feature_tree_panel(&mut self, ctx: &egui::Context)` — called after `properties_panel` from `ui()`. Tree rows: "Part", "Feature 1" (indented), "Sketch 1" (indented, under Feature 1). Clicking "Sketch 1": if `self.sketch.plane` differs, `select_plane(current plane)` is a no-op path — simply call `enter_sketch()`. The row shows a selected highlight when `self.mode == Mode::Sketch`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn feature_tree_shows_part_feature_sketch() {
    let rows = feature_tree_rows();
    assert_eq!(rows, vec!["Part", "Feature 1", "Sketch 1"]);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p cad-rs --lib feature_tree_shows_part_feature_sketch`
Expected: FAIL (function doesn't exist)

- [ ] **Step 3: Implement `feature_tree_panel` in `crates/app/src/main.rs`**

`feature_tree_rows()` returns the static row labels (["Part", "Feature 1", "Sketch 1"]) and drives both the test and the panel render loop. The panel: `egui::SidePanel::left("Feature Tree").resizable(true).default_width(160.0).show(ctx, |ui| { ui.heading("Part"); ... })` — selectable labels per `feature_tree_rows`; clicking "Sketch 1" calls `self.enter_sketch()`. Panel shown in both modes (the tree is the part's index, not a sketch-mode-only tool).

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p cad-rs --lib feature_tree_shows_part_feature_sketch`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: Feature Tree side panel (placeholder: Part > Feature 1 > Sketch 1)"
```

---

### Task 5: Shell integration + kittest verification

**Files:**
- Modify: `crates/app/src/main.rs` (`ui()` orchestration + test module)

**Interfaces:**
- Consumes: `menu_bar`, `toolbar`, `properties_panel`, `feature_tree_panel` from Tasks 1–4.
- Produces: final `ui()` call order: `menu_bar` → `toolbar` → `properties_panel` → `feature_tree_panel` → viewport click surface → camera/input handling → overlay/grid → wgpu paint (unchanged tail).

- [ ] **Step 1: Write the failing kittest test** (same gated pattern as `line_tool_clicks_create_line_e2e`)

```rust
#[test]
fn shell_panels_render_and_tree_click_enters_sketch_e2e() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(1024.0, 768.0))
        .wgpu()
        .build_eframe(|_cc| ViewApp::default());
    harness.run();
    // Tree rows are reachable.
    harness.get_by_label("Sketch 1").click();
    harness.run();
    assert!(matches!(harness.state().mode, Mode::Sketch));
    // Toolbar is context-aware: Line tool exists now.
    harness.get_by_label("Line").click();
    harness.run();
    assert_eq!(harness.state().tool, Tool::Line);
}
```

- [ ] **Step 2: Run test to verify it fails/wires correctly**

Run: `E2E=1 cargo test -p cad-rs --lib shell_panels_render_and_tree_click_enters_sketch_e2e`
Expected: PASS once `ui()` calls the four panel helpers in order; if `get_by_label("Line")` is ambiguous (Sketch menu vs toolbar), disambiguate by scoping the query to the toolbar or renaming the menu item.

- [ ] **Step 3: Full suite regression**

Run: `E2E=1 cargo test -p cad-rs && cargo clippy -p cad-rs`
Expected: all PASS, no new warnings

- [ ] **Step 4: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: three-panel shell wired; kittest verifies panels and context toolbar"
```
