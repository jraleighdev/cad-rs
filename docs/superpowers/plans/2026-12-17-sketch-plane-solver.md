# cad-rs Milestone 3 Implementation Plan (Sketch on a plane + SolveSpace solver)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (the partner chose Native execution for milestone 1–2; confirm before starting). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sketch lines and circles on the XY workplane, driven by dimensions solved live through the SolveSpace constraint solver (libslvs FFI).

**Architecture:** New crates: `crates/solver` (vendored libslvs C++ sources compiled with the `cc` crate behind a safe Rust wrapper) and `crates/model` (pure-Rust sketch data model that converts to solver input and back). `crates/app` gains a sketch mode: camera snaps to the plane, pointer clicks create entities via plane unprojection, an egui panel edits dimensions, and the sketch renders as colored overlay lines each re-solve.

**Tech Stack:** vendored SolveSpace solver sources (GPLv3 — whole app is GPLv3 by the spec's license decision), Eigen3 headers (brew install eigen), `cc` crate, existing eframe/wgpu/OCCT stack unchanged.

**Spec:** `docs/superpowers/specs/2026-12-17-cad-rs-design.md` (Milestone 3; license decisions; "Decided in review")

## Global Constraints

- Units are millimeters; `f64` at kernel/solver boundaries, `f32` only at the GPU boundary.
- `unsafe` lives only inside `crates/kernel` and `crates/solver`; `crates/app` and `crates/model` contain neither, and neither links C++ directly.
- Constraint set for this milestone: **coincident (point-to-point), distance (point-to-point), diameter (circle)** — the full geometric set (parallel, tangent, …) is milestone 6 per the spec; do not pull it forward.
- No drag-to-solve this milestone (milestone 6). Dimension edits are numeric panel edits.
- All vendored SolveSpace sources keep their copyright headers; add `third_party/`-adjacent LICENSE note in the vendored directory README.
- Every commit compiles (`cargo check`) and passes `cargo test` at workspace root; clippy `-D warnings` clean at the gate.

## Review Focus

- **Under- and over-constrained systems** — a person removing a dimension or adding a conflicting one expects a status the UI shows (e.g. "inconsistent"), not a silent wrong geometry or a panic. Test in Task 2 (inconsistent system returns an error status).
- **Solver non-convergence on first solve** — freshly drawn entities (free params) must solve as OKAY with 0 constraints, never panic or hang. Test in Task 1.
- **Click-to-plane precision at window edges** — unprojection must stay exact across the full viewport rect, not just near center. Test in Task 3 (corners of the rect).
- **Sketch points coincident in position but distinct in identity** — two points at the same coordinates must remain two entities until a coincident constraint merges them visually; position dedup (like the edge overlay) must not collapse them. Test in Task 2.
- **Empty sketch renders** — sketch mode with no entities draws only the plane grid; no panic. Verified in Task 4 (manual, matches Task 1–2 empty-system tests).

---

### Task 1: Vendor libslvs and the `solver` crate with a round-trip test

**Files:**
- Create: `third_party/libslvs/` (vendored: `constrainteq.cpp`, `entity.cpp`, `expr.cpp`, `system.cpp`, `util.cpp`, `platform/` sources needed, `lib.cpp`, headers `dsc.h`, `expr.h`, `handle.h`, `param.h`, `solvespace.h`, `platform/platform.h`, `include/slvs.h`, plus `README.md` noting upstream commit hash and GPLv3)
- Create: `crates/solver/Cargo.toml`, `crates/solver/build.rs`, `crates/solver/src/lib.rs` (safe wrapper + `#[cxx]` or `extern "C"` bridge), `crates/solver/INCLUDE_LICENSE.md`
- Modify: root `Cargo.toml` (workspace member + `[workspace.dependencies]` if shared)

**Interfaces:**
- Consumes: nothing.
- Produces: `pub struct System` with `add_param(h: u32, val: f64)`, `add_point_2d(h: u32, workplane: u32, u: u32, v: u32)`, `add_point_3d(h: u32, x: u32, y: u32, z: u32)`, `add_normal_3d(h: u32, qw: u32, qx: u32, qy: u32, qz: u32)`, `add_workplane(h: u32, origin: u32, normal: u32)`, `add_line_segment(h: u32, workplane: u32, pta: u32, ptb: u32)`, `add_circle(h: u32, workplane: u32, center: u32, radius_param: u32)`, `add_constraint_coincident(h: u32, workplane: u32, pta: u32, ptb: u32)`, `add_constraint_distance(h: u32, workplane: u32, pta: u32, ptb: u32, value: f64)`, `add_constraint_diameter(h: u32, circle: u32, value: f64)`, `mark_dragged(param: u32)`, `solve(group: u32) -> SolveStatus` where `pub enum SolveStatus { SolvedOk { dof: u32 }, Inconsistent, DidntConverge, TooManyUnknowns, RedundantOk }`, and `param_value(h: u32) -> f64`.

- [ ] **Step 1: Vendor the solver sources**

Download the pinned files from solvespace/solvespace@master (record the commit hash in `third_party/libslvs/README.md`). Compile set mirrors OrcaSlicer's SLVS recipe: `lib.cpp`, `constrainteq.cpp`, `entity.cpp`, `expr.cpp`, `system.cpp`, `util.cpp`, `platform/platformbase.cpp` (plus whatever `platform/` translation unit `platform.h` needs when `LIBRARY` is defined — take `arenautil.cpp` if `platformbase.cpp` pulls the GUI allocator).

- [ ] **Step 2: Write the failing test**

```rust
// crates/solver/src/lib.rs, #[cfg(test)]
// Build: workplane 1 (origin param 1,2,3; normal params 4-7), two 2D points,
// no constraints. solve(group) == SolvedOk; param_value(u of ptA) unchanged.
#[test] fn free_system_solves_okay() { /* points at (10,20) and (30,40) → OKAY, values unchanged */ }

#[test] fn distance_constraint_moves_points() {
    // Two points, distance constraint val=10 between them, initial (0,0)/(50,0).
    // After solve: param_value distance satisfies |pB-pA| == 10 within 1e-6.
}
```

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test -p solver`
Expected: FAIL (wrapper does not exist / bridge missing).

- [ ] **Step 4: Implement the bridge**

`build.rs`: compile the vendored sources with `cc`, `-DLIBRARY`, include dirs for the vendored headers and Eigen3 (probe `$HOME/.linuxbrew/include/eigen3` and `/usr/include/eigen3`; fail loudly with install instructions if missing). `lib.rs`: plain-Rust `System` buffers; `solve()` copies into `Slvs_System` (C ABI via `slvs.h` `extern "C"` declarations), calls `Slvs_Solve`, maps `sys.result` to `SolveStatus`, reads back param values.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p solver`
Expected: PASS (2 tests).

- [ ] **Step 6: Commit**

```bash
git add third_party crates/solver Cargo.toml Cargo.lock
git commit -m "solver: vendored libslvs behind a safe Rust System API"
```

### Task 2: `model` crate — sketch data model wired to the solver

**Files:**
- Create: `crates/model/Cargo.toml`, `crates/model/src/lib.rs`, `crates/model/src/sketch.rs`
- Modify: root `Cargo.toml` (member)
- Test: `crates/model/src/sketch.rs` (inline `#[cfg(test)]`) + `crates/model/tests/roundtrip.rs`

**Interfaces:**
- Consumes: `solver::{System, SolveStatus}` (Task 1).
- Produces: `pub struct Sketch` with `points: Vec<Point2>` (`Point2 { id: u32, u_param: u32, v_param: u32 }`), `entities: Vec<SketchEntity>` (`enum SketchEntity { Line { id, p1: u32, p2: u32 }, Circle { id, center: u32, radius_param: u32 } }`), `constraints: Vec<SketchConstraint>` (`enum SketchConstraint { Coincident { a: u32, b: u32 }, Distance { a: u32, b: u32, value: f64 }, Diameter { circle: u32, value: f64 } }`), `params: BTreeMap<u32, f64>`; constructors `Sketch::new()` (creates the workplane group: workplane entity + origin point params), `Sketch::add_point(u: f64, v: f64) -> u32`, `Sketch::add_line(p1: u32, p2: u32) -> u32`, `Sketch::add_circle(center: u32, radius: f64) -> u32`, `Sketch::add_constraint(...) -> Result<u32, SketchError>`, `Sketch::point_pos(id) -> (f64, f64)` (solved), `Sketch::set_dimension(index, value)`, and `Sketch::solve(&mut self) -> SolveStatus` (converts to `solver::System`, solves group 1, writes values back). Circle rendering geometry: `Sketch::circle_center_radius(id) -> ((f64,f64), f64)`.

- [ ] **Step 1: Write the failing tests**

```rust
// roundtrip.rs
#[test] fn dimension_moves_line_endpoint() {
    // Sketch: points A(0,0), B(50,0), line A-B, distance(A,B)=30.
    // solve() → SolvedOk; |B - A| == 30 within 1e-6.
}
#[test] fn coincident_merges_position() {
    // A(0,0), B(30,30), coincident(A,B), distance(origin?,A)=40 → after solve both read same pos.
}
#[test] fn diameter_solves_circle() {
    // Circle at center C(10,10), diameter 25 → circle_center_radius().1 == 12.5.
}
#[test] fn inconsistent_reports_error() {
    // distance(A,B)=30 then distance(A,B)=40 → solve() returns an error status, no panic.
}
#[test] fn distinct_points_same_position_stay_distinct() {
    // Two points at same coords, no constraint → solve OKAY, both keep ids, equal positions.
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model`
Expected: FAIL (crate is empty).

- [ ] **Step 3: Implement the sketch model**

Plain data + conversion; handle allocation of ids (params and entities each monotonic counters starting above the workplane's reserved ids). `solve()` mirrors the DOC.txt flow: params with current values → entities → constraints → `System::solve(1)` → write solved values back into `self.params`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p model`
Expected: PASS (5 tests).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/model
git commit -m "model: sketch data model with live solve through libslvs"
```

### Task 3: Plane frame and click-to-plane unprojection

**Files:**
- Modify: `crates/app/src/camera.rs` (add `view_ray`), `crates/app/src/main.rs` (app state: `Mode` enum `Orbit | Sketch`, plane helpers)
- Test: `crates/app/src/camera.rs` (extend `#[cfg(test)]`)

**Interfaces:**
- Consumes: `Camera` (existing).
- Produces: `Camera::view_ray(&self, ndc: glam::Vec2) -> (glam::Vec3, glam::Vec3)` (origin on near plane, normalized direction); `fn ray_plane_z0(origin: glam::Vec3, dir: glam::Vec3) -> Option<glam::Vec2>` (intersect with z=0 plane → (x,y) mm); `Mode` enum in `main.rs`; in Sketch mode the camera is set to look straight down at the plane center (target (0,0), yaw 0, pitch 89.999° clamped, radius fixed by test).

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn unproject_center_hits_origin() { /* look straight down, NDC (0,0) ray hits (0,0,0) */ }
#[test] fn unproject_corners_consistent() { /* NDC (±1,±1) rays hit plane at symmetric x,y within 1e-3 */ }
#[test] fn ray_parallel_to_plane_returns_none() { /* horizontal camera → None */ }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app camera`
Expected: FAIL (no `view_ray`).

- [ ] **Step 3: Implement `view_ray` and the plane intersect**

Unproject NDC near/far via `view_proj.inverse()`, derive direction; plane hit from `t = -origin.z / dir.z` with `dir.z != 0` guard.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app camera`
Expected: PASS (6 camera tests total).

- [ ] **Step 5: Commit**

```bash
git add crates/app
git commit -m "app: plane unprojection and sketch mode camera"
```

### Task 4: Sketch mode — drawing tools and overlay rendering

**Files:**
- Modify: `crates/app/src/main.rs`, `crates/app/src/viewport.rs`, `crates/app/Cargo.toml` (add `model`)
- Test: `crates/app/src/main.rs` (tool state machine, inline tests where feasible)

**Interfaces:**
- Consumes: `model::Sketch` (Task 2), unprojection (Task 3).
- Produces: `enum Tool { None, Line { start: Option<(f64, f64)> }, Circle { center: Option<(f64, f64)> } }`; sketch toolbar buttons (Line, Circle, Clear) in the UI; clicks in Sketch mode call `Sketch::add_point/add_line/add_circle` and `solve()`; overlay: `Viewport::set_scene` gains a third channel — `pub fn set_sketch(&mut self, segments: Vec<[f32; 3]>)` — rendered with a new cyan sketch-line pipeline (`fs_sketch`) sharing the uniform bind group; the solved sketch converts to world segments via plane basis (u→x, v→y) each frame after a solve.

- [ ] **Step 1: Add the sketch pipeline and `set_sketch` channel** (viewport: second line pipeline, sketch buffer, draw after grid)
- [ ] **Step 2: Wire the toolbar and tools in `main.rs`** (buttons select tool; clicks unproject → model; every mutation calls `solve()`; solved positions → world segments → `set_sketch`)
- [ ] **Step 3: Verify by running**

Run: `cargo test` then `cargo run -p app`
Expected: suite green; in the window, sketch mode shows the plane grid; Line tool click-click creates a line that renders cyan; Circle tool click-click creates a circle; no panic with an empty sketch (Review Focus). (Manual check.)

- [ ] **Step 4: Commit**

```bash
git add crates/app Cargo.lock
git commit -m "app: sketch tools with solver-driven overlay rendering"
```

### Task 5: Dimension panel with live solve, and the milestone gate

**Files:**
- Modify: `crates/app/src/main.rs` (right-side egui panel listing constraints, editable values), `crates/model/src/sketch.rs` (if panel needs helpers)
- Test: `crates/model/tests/roundtrip.rs` (extend)

**Interfaces:**
- Consumes: everything above.
- Produces: right panel in Sketch mode: one row per constraint (`Distance` → numeric `egui::DragValue`, `Diameter` → numeric, `Coincident` → label only); editing a value calls `Sketch::set_dimension` + `solve()` immediately; a status line shows the last `SolveStatus` ("Under-constrained (dof N)", "Inconsistent", "OK"). Delete button per constraint row.

- [ ] **Step 1: Write the failing test for set_dimension**

```rust
#[test] fn edit_dimension_resolves() {
    // Line with distance 50; set_dimension → 30; solve; |B-A| == 30.
}
```

- [ ] **Step 2: Run test to verify it fails, implement `set_dimension`, verify passes** (`cargo test -p model` → FAIL then PASS)
- [ ] **Step 3: Build the panel in `main.rs`** (status line from the last `SolveStatus`; delete = remove constraint + re-solve)
- [ ] **Step 4: Verify by running**

Run: `cargo run -p app`, draw a line, add a Distance dimension from the panel (a "Dimension selected" button after clicking two points, or per-selection flow — implement the smallest flow that works: select a line by clicking it, press "Add Distance", type value), drag the number, watch the line change live; break it (over-constrain) and see "Inconsistent" in the status line. (Manual check.)

- [ ] **Step 5: Milestone gate**

Run: `cargo test && cargo clippy -- -D warnings`
Expected: PASS, no warnings.

```bash
git add crates/app crates/model
git commit -m "app+model: dimension panel with live solve — milestone 3 done"
```
