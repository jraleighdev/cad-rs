# cad-rs Milestones 1–2 Implementation Plan (GUI skeleton + OCCT kernel bridge)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A desktop app window with an orbitable 3D viewport that renders an OCCT box (shaded, with edges) and exports it to STL.

**Architecture:** Cargo workspace with two crates: `crates/app` (eframe/egui shell + wgpu viewport + camera) and `crates/kernel` (safe wrappers over `opencascade-rs`). The app renders a `Mesh`; the kernel produces `Mesh`es from OCCT shapes. Later milestones add `model` and `solver` crates alongside.

**Tech Stack:** Rust stable, `eframe` (egui + wgpu backend), `glam`, `opencascade` 0.2 (builds OCCT 7.x from bundled submodule or links system OCCT), CMake + C++ toolchain.

**Spec:** `docs/superpowers/specs/2026-12-17-cad-rs-design.md` (Milestones 1 and 2; decisions in "Decided in review")

## Global Constraints

- Units are millimeters everywhere; `f64` at the kernel boundary, `f32` only at the GPU boundary.
- Platform: Linux first; no OS-specific code in `app`.
- The `app` crate must contain no OCCT types and no `unsafe`; `unsafe` lives only inside `crates/kernel`.
- Dependencies: `egui`/`eframe`/`glam` pinned to the latest stable from crates.io at execution time; `opencascade = "0.2"` with system OCCT preferred (`default-features = false`), bundled OCCT only when no system install exists.
- Every commit compiles (`cargo check`) and passes `cargo test` at workspace root.
- License: GPLv3 (SolveSpace solver arrives in a later milestone; add LICENSE in Task 6).

## Review Focus

- **Non-finite or negative dimensions to `kernel::make_box`** — a person typing `w = -1.0` or NaN expects a `KernelError`, not a kernel panic or a degenerate shape. Test in Task 4.
- **Zoom at the limits** — scrolling the wheel repeatedly must clamp to `[MIN_ZOOM, MAX_ZOOM]` and never divide by zero in the projection. Test in Task 2.
- **Window resize** — the cube must keep its aspect ratio at any window size; no stretch, no clipped viewport. Verified in Task 3 (manual) with the camera math test covering aspect handling.
- **STL export to an invalid path** — expects a `KernelError`, not a panic; an existing file may be overwritten. Test in Task 6.
- **Empty scene on first frame** — before any model loads, the viewport shows the grid and clear color, not garbage or a crash. Verified in Task 3.

---

### Task 1: Workspace and app shell

**Files:**
- Create: `Cargo.toml` (workspace root), `crates/app/Cargo.toml`, `crates/app/src/main.rs`
- Create: `.gitignore` (extend existing), `LICENSE` deferred to Task 6

**Interfaces:**
- Produces: binary `cad-rs` (`crates/app`) that opens an eframe window with one full-size egui panel titled `viewport`; a `ViewApp` struct in `crates/app/src/main.rs` that Task 3 extends.

- [ ] **Step 1: Create the workspace**

Root `Cargo.toml` with `[workspace] members = ["crates/app"]`, `resolver = "2"`, and shared `[workspace.dependencies]` for `eframe`, `glam` (pin versions current on crates.io).

- [ ] **Step 2: Write `crates/app/src/main.rs`**

`eframe::run_native` with `NativeOptions { renderer: eframe::Renderer::Wgpu, ..Default::default() }`; the app struct draws one `egui::CentralPanel` whose frame paints only a background color for now. Window title `cad-rs`.

- [ ] **Step 3: Verify it runs**

Run: `cargo run -p app`
Expected: a window titled `cad-rs` opens with a dark central panel; closing it exits cleanly. (Manual check.)

- [ ] **Step 4: Commit**

```bash
git add Cargo.toml Cargo.lock crates/app .gitignore
git commit -m "app: eframe shell with wgpu renderer"
```

### Task 2: Camera math (orbit, pan, zoom)

**Files:**
- Create: `crates/app/src/camera.rs`
- Test: `crates/app/src/camera.rs` (inline `#[cfg(test)]` module)

**Interfaces:**
- Consumes: nothing.
- Produces: `pub struct Camera { pub target: glam::Vec3, pub radius: f32, pub yaw: f32, pub pitch: f32 }` with `pub fn view(&self) -> glam::Mat4`, `pub fn projection(&self, aspect: f32) -> glam::Mat4`, `pub fn orbit(&mut self, d_yaw: f32, d_pitch: f32)`, `pub fn pan(&mut self, d_x: f32, d_y: f32)`, `pub fn zoom(&mut self, factor: f32)`. `MIN_ZOOM_RADIUS = 0.5`, `MAX_ZOOM_RADIUS = 2000.0`; `pitch` clamped to `(-89°, 89°)`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn zoom_clamps() { // zoom out 100× → radius == MAX_ZOOM_RADIUS
#[test] fn pitch_clamps() { // huge pitch input stays < 90°
#[test] fn view_looks_at_target() { // target transformed by inverse view is origin
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app camera`
Expected: FAIL (module does not exist).

- [ ] **Step 3: Implement `Camera`**

`view()` = `Mat4::look_at_rh(orbit_position, target, Vec3::Y)`; orbit position from spherical `(radius, yaw, pitch)`; `projection` = `perspective_rh_gl(45°, aspect, 0.01, 10_000)`; `pan` moves `target` in the camera's right/up plane scaled by `radius`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app camera`
Expected: PASS (3 tests).

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/camera.rs
git commit -m "app: orbit/pan/zoom camera with clamps"
```

### Task 3: Kernel crate skeleton with `Mesh`, and the 3D viewport render pass

**Files:**
- Create: `crates/kernel/Cargo.toml` (empty dependencies), `crates/kernel/src/lib.rs`, `crates/kernel/src/mesh.rs` — pure data, no OCCT yet
- Create: `crates/app/src/viewport.rs`
- Modify: `crates/app/src/main.rs`, `crates/app/Cargo.toml` (add `bytemuck`, `kernel` dependency), root `Cargo.toml` (add `crates/kernel` member)

**Interfaces:**
- Consumes: `Camera` (Task 2).
- Produces: `kernel::Mesh { pub positions: Vec<[f32; 3]>, pub normals: Vec<[f32; 3]>, pub indices: Vec<u32> }` with `pub fn bounds(&self) -> (glam::Vec3, glam::Vec3)`; `app::viewport::Viewport { pub fn new(device, target_format) -> Self, pub fn paint(&mut self, camera, mesh: Option<&kernel::Mesh>, edges: Option<&[[f32; 3]]>, egui_response) }` drawn via `egui_wgpu::CallbackTrait` inside the central panel.

- [ ] **Step 1: Write the failing test for `Mesh::bounds`**

```rust
#[test] fn bounds_of_triangle() { // 3 known vertices → min/max corner
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p kernel`
Expected: FAIL.

- [ ] **Step 3: Implement `kernel::Mesh` and `Viewport`**

`Mesh::bounds` folds min/max over positions. `Viewport` is a wgpu render pipeline (phong-ish directional light, one uniform buffer for view-proj, one mesh GPU buffer pair) implementing `egui_wgpu::CallbackTrait`; it also draws a 1m ground grid as line list and clears depth each paint. Rotation/drag input in `main.rs` wires mouse drag → `Camera::orbit`, middle-drag/right-drag → `pan`, scroll → `zoom`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 5: Verify by running**

Run: `cargo run -p app`
Expected: window shows a ground grid; drag orbits the camera, scroll zooms with clamping, resize keeps proportions; no panic with no mesh loaded (Review Focus: empty scene). (Manual check.)

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml crates/app crates/kernel
git commit -m "app: wgpu viewport with grid, orbit/pan/zoom wired; kernel::Mesh"
```

### Task 4: Kernel crate with system OCCT and `make_box`

**Files:**
- Create: `crates/kernel/Cargo.toml`, `crates/kernel/src/lib.rs`, `crates/kernel/src/shape.rs`, `crates/kernel/src/ops.rs`
- Modify: root `Cargo.toml` (member already added in Task 3; nothing to change unless Task 3 skipped it)
- Test: `crates/kernel/tests/box_ops.rs`

**Interfaces:**
- Consumes: `opencascade` 0.2 crate (system OCCT when available).
- Produces: `pub struct Shape` (wrapper, not `Clone`-free — `Shape: Clone`), `pub enum KernelError { InvalidDims, Kernel(String) }`, `pub fn make_box(width: f64, height: f64, depth: f64) -> Result<Shape, KernelError>` — corner at origin, extends +X+Y+Z.

- [ ] **Step 1: Install/verify OCCT**

Run: `apt list --installed 2>/dev/null | grep -i occt` — if nothing, `sudo apt-get install -y libocct-ocaf-dev libocct-foundation-dev libocct-modeling-dev libocct-data-exchange-dev cmake g++` and retry; if apt has no OCCT packages, fall back to the crate's `builtin` feature (slow build) and note it in the commit message.

- [ ] **Step 2: Write the failing tests**

```rust
#[test] fn box_volume_and_bbox() { // make_box(10,20,30): volume == 6000 within 1e-6
#[test] fn negative_dims_rejected() { // make_box(-1, 20, 30) → KernelError::InvalidDims
#[test] fn nan_dims_rejected() { // make_box(f64::NAN, 20, 30) → KernelError::InvalidDims
```

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test -p kernel`
Expected: FAIL (crate empty or compile error).

- [ ] **Step 4: Implement `Shape`, `KernelError`, `make_box`**

`Shape` wraps the `opencascade` crate's shape type; volume via its volume API. Reject `w <= 0 || h <= 0 || d <= 0 || !w.is_finite() || ...` before touching OCCT. The body adapts to the vendored crate's docs (`cargo doc -p opencascade --open`); only this glue may differ from the pinned signatures.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p kernel`
Expected: PASS (3 tests).

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/kernel
git commit -m "kernel: OCCT bridge with make_box and dimension validation"
```

### Task 5: Tessellation and rendering the OCCT box

**Files:**
- Modify: `crates/kernel/src/ops.rs`, `crates/app/src/main.rs`
- Test: `crates/kernel/tests/box_ops.rs` (extend)

**Interfaces:**
- Consumes: `Shape` (Task 4), `kernel::Mesh` (Task 3).
- Produces: `pub struct Tessellation { pub mesh: kernel::Mesh, pub edges: Vec<[f32; 3]> /* line-strip positions */ }`, `pub fn tessellate(shape: &Shape, linear_deflection: f64) -> Result<Tessellation, KernelError>`; `main.rs` builds `make_box(50, 50, 25)` once, tessellates, passes `mesh` and `edges` into `Viewport::paint`.

- [ ] **Step 1: Write the failing test**

```rust
#[test] fn box_tessellation_triangle_count() { // deflection 0.1 → exactly 12 triangles
#[test] fn box_tessellation_corners_present() { // all 8 (0/50, 0/50, 0/25) corners appear in positions
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p kernel`
Expected: FAIL (no `tessellate`).

- [ ] **Step 3: Implement `tessellate`**

OCCT `BRepMesh_IncrementalMesh` (via the vendored crate's mesh API) with the given deflection; face triangulations → `positions/normals/indices`; `Poly_PolygonOnTriangulation` per edge → deduplicated line positions for overlays.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p kernel`
Expected: PASS (5 tests total in the file).

- [ ] **Step 5: Render it**

`main.rs`: build the box at startup, draw mesh + edges + grid. Run: `cargo run -p app` — Expected: a shaded 50×50×25 mm box with dark edges over a grid; orbit/zoom work; resize keeps aspect (Review Focus: resize). (Manual check.)

- [ ] **Step 6: Commit**

```bash
git add crates/kernel crates/app
git commit -m "kernel+app: tessellate OCCT box and render in viewport"
```

### Task 6: STL export, LICENSE, milestone gate

**Files:**
- Modify: `crates/kernel/src/ops.rs`, `crates/app/src/main.rs` (add "File → Export STL" menu + rfd file dialog), root `LICENSE`
- Test: `crates/kernel/tests/box_ops.rs` (extend)

**Interfaces:**
- Consumes: `Shape` (Task 4).
- Produces: `pub fn export_stl(shape: &Shape, path: &std::path::Path) -> Result<(), KernelError>`; app menu item that exports the current shape.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn stl_file_written() { // export_stl → path exists, non-empty, starts with "solid"
#[test] fn stl_bad_path_is_error() { // export to /nonexistent-dir/x.stl → KernelError
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p kernel`
Expected: FAIL (no `export_stl`).

- [ ] **Step 3: Implement `export_stl` and the menu**

Binary STL via the vendored crate's export API (fallback: write our own binary STL from the tessellation if the crate lacks it — 12 floats/tri, little-endian, per the STL spec). App menu uses `rfd::FileDialog`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test` (workspace)
Expected: PASS (all).

- [ ] **Step 5: Verify by running**

Run: `cargo run -p app`, File → Export STL to a chosen path, load the file in an STL viewer or `head -c 80 <file>`. Expected: valid binary STL that loads. (Manual check.)

- [ ] **Step 6: LICENSE and commit**

Write GPLv3 LICENSE (standard text). Run: `cargo test && cargo clippy -- -D warnings`
Expected: PASS, no warnings.

```bash
git add crates/app crates/kernel LICENSE
git commit -m "kernel+app: STL export, GPLv3 license — milestone 1-2 done"
```
