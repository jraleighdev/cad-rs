# Origin Planes + Light Background Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the line grid with an opaque light-grey background and three semi-transparent 100 mm origin planes (opaque darker edges), toggleable from a new View menu.

**Architecture:** A pure `plane_geometry()` function in `main.rs` produces fill triangles + edge segments for the three origin planes (same pattern as the removed `grid_geometry`). The renderer gains two pipelines (alpha-blended fill, opaque edge) uploaded once via the existing pending-pattern, draws planes after the solid mesh with depth-test/no-depth-write so a part occludes planes, and paints an opaque background rect before the wgpu callback. `ViewApp::show_planes` gates drawing; a View menu checkbox flips it.

**Tech Stack:** Rust, egui 0.38, wgpu (existing custom pipelines in `crates/app/src/viewport.rs`).

**Spec:** `docs/superpowers/specs/2026-12-20-origin-planes-design.md`

## Global Constraints

- `crates/app` stays OCCT-free and unsafe-free.
- f32 at the GPU boundary; geometry in millimeters.
- Clippy `-D warnings` clean; all suites green before every commit.
- Commits push to `origin/main` (user-authorized); no merge to main without user approval — work lands on `main` as direct commits like the rest of this session's features.
- egui 0.38 kittest quirks: menu items exist in the accesskit tree only while the menu is open; ASCII-only labels.

## Review Focus

- **Solid occlusion:** when a solid exists it must hide planes behind it — plane fills draw after the mesh with `depth_compare: LessEqual` and `depth_write_enabled: false`; a regression here paints planes over the part. (Pinned by Task 2's depth-state step; visually re-checked when extrude lands.)
- **Toggle leaves no residue:** with Show planes off, fills and edges both vanish — both draw calls gated on the same flag (Task 3 e2e).
- **Sketch work unaffected:** planes draw before sketch/highlight/hover overlays, so sketch lines stay fully visible; toggling must not disturb line drawing (Task 3 e2e re-runs a line click after toggling).
- **No per-frame re-upload:** plane geometry is constant — uploaded once via a `planes_uploaded` flag, mirroring the old grid's key-guard intent (Task 2 step).
- **Background covers the full surface rect** (the rect after side panels, the same rect the callback uses) — no dark slivers at panel edges (Task 2 uses the existing `rect` parameter).

---

### Task 1: Plane geometry replaces grid geometry (pure functions)

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `model::Plane::{XY, YZ, XZ}` and `Plane::to_world(u, v) -> [f64; 3]`.
- Produces: `fn plane_geometry() -> (Vec<[f32; 3]>, Vec<[f32; 3]>)` — `(fill_triangle_vertices, edge_segment_vertices)`, half-size 50.0 mm, squares centered at the origin, corners CCW in plane UV.
- Removes: `grid_geometry`, `nice_pitch`, the grid block in `update()` (the `(grid_plane, cu, cv, pitch, div)` match, `grid_key` field and its `set_grid` call), tests `grid_geometry_lies_on_plane_and_recenters` and `grid_pitch_scales_with_camera_radius`.

- [ ] **Step 1: Write the failing test** (in the `#[cfg(test)] mod tests`)

```rust
#[test]
fn plane_geometry_produces_three_origin_squares() {
    let (fills, edges) = plane_geometry();
    // 3 planes x 2 triangles x 3 vertices fills; 3 planes x 4 segments edges.
    assert_eq!(fills.len(), 18, "fill vertices");
    assert_eq!(edges.len(), 24, "edge vertices");
    let on_exactly_one_axis = |p: &[f32; 3]| {
        ((p[0].abs() < 1e-4) as u8)
            + ((p[1].abs() < 1e-4) as u8)
            + ((p[2].abs() < 1e-4) as u8)
    };
    for p in fills.iter().chain(edges.iter()) {
        assert_eq!(on_exactly_one_axis(p), 1, "vertex on exactly one origin plane: {p:?}");
        assert!(
            p[0].abs() <= 50.0 && p[1].abs() <= 50.0 && p[2].abs() <= 50.0,
            "vertex outside the 100 mm square: {p:?}"
        );
    }
    // Each plane's edges span the full square on its two in-plane axes.
    assert!(edges.iter().any(|p| (p[0] - 50.0).abs() < 1e-4 && (p[1] - 50.0).abs() < 1e-4), "XY corner hit");
    assert!(edges.iter().any(|p| (p[1] - 50.0).abs() < 1e-4 && (p[2] - 50.0).abs() < 1e-4), "YZ corner hit");
    assert!(edges.iter().any(|p| (p[0] - 50.0).abs() < 1e-4 && (p[2] - 50.0).abs() < 1e-4), "XZ corner hit");
}
```

- [ ] **Step 2: Run to verify it fails** — `cargo test -p app plane_geometry` → FAIL (function not defined)
- [ ] **Step 3: Implement** `plane_geometry` next to where `grid_geometry` was: `const H: f64 = 50.0;` for each plane in `[Plane::XY, Plane::YZ, Plane::XZ]` map UV corners `(-H,-H),(H,-H),(H,H),(-H,H)` through `plane.to_world`, push triangles `(0,1,2)` and `(0,2,3)` to fills and the 4 corner segments to edges, cast to f32.
- [ ] **Step 4: Delete the grid** — `grid_geometry`, `nice_pitch`, the two grid tests, and the grid block in `update()` (leave the renderer's now-empty grid buffers alone; Task 2 removes them).
- [ ] **Step 5: Verify** — `cargo test 2>&1 | grep FAILED` → none; `cargo clippy -- -D warnings 2>&1 | grep -c "^error"` → 0.
- [ ] **Step 6: Commit** — `git add crates/app && git commit -m "app: plane_geometry replaces grid_geometry (three 100mm origin squares)"`

### Task 2: Renderer — background rect + plane pipelines

**Files:**
- Modify: `crates/app/src/viewport.rs`, `crates/app/src/main.rs` (only the `paint` call and a new field)

**Interfaces:**
- Consumes: `plane_geometry()` from Task 1.
- Produces:
  - `Viewport::set_planes(&mut self, fills: Vec<[f32; 3]>, edges: Vec<[f32; 3]>)` — pending upload, consumed by the next `paint`.
  - `Viewport::paint(&mut self, ui, render_state, rect, camera, draw_solid: bool, show_planes: bool)` — one new trailing parameter.
  - `ViewApp.show_planes: bool` (default `true`), passed through; `ViewApp.planes_uploaded: bool` guards a one-time `set_planes` call before `paint`.

- [ ] **Step 1: WGSL** — add to `SHADER`:

```wgsl
@fragment
fn fs_plane(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.82, 0.82, 0.82, 0.5); // translucent fill
}

@fragment
fn fs_plane_edge(_in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.62, 0.62, 0.62, 1.0); // opaque darker edge
}
```

- [ ] **Step 2: Pipelines + buffers** — in `ViewportState`: fields `plane_pipeline`, `plane_edge_pipeline`, `plane_vb`, `plane_count`, `plane_edge_vb`, `plane_edge_count` (start empty like the others). Build:
  - `plane_pipeline`: like `mesh_pipeline`'s descriptor but vertex entry `vs_line` with the 12-byte pos-only layout, fragment `fs_plane`, topology `TriangleList`, `blend: Some(wgpu::BlendState::ALPHA_BLEND)`, `depth_write_enabled: Some(false)`, `depth_compare: Some(LessEqual)`.
  - `plane_edge_pipeline`: `make_line_pipeline(..., "fs_plane_edge", wgpu::CompareFunction::LessEqual)` (occluded by the solid, like solid edges).
- [ ] **Step 3: Upload path** — `pending_planes: Option<(Arc<Vec<[f32; 3]>>, Arc<Vec<[f32; 3]>>)>` on `Viewport`; `set_planes` stores it; `paint` uploads into the four buffers (mirroring `upload_grid`, which this task **deletes** together with `set_grid`, `pending_grid`, `grid_vb`, `grid_count`, and the grid draw in `PaintJob::paint`).
- [ ] **Step 4: Background** — in `Viewport::paint`, before adding the callback: `ui.painter().rect_filled(rect, 0.0, Self::BACKGROUND);` with `const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(0xd8, 0xd8, 0xd8);`
- [ ] **Step 5: Draw order** — `PaintJob` gains `show_planes: bool`; in `PaintJob::paint`, after the mesh+edge draws: fills (`if self.show_planes && state.plane_count > 0`), then plane edges (same guard), both **before** sketch/highlight/hover draws.
- [ ] **Step 6: Wire the app** — `show_planes: true` and `planes_uploaded: false` fields on `ViewApp`; in `update()` before `paint`: `if !self.planes_uploaded { let (f, e) = plane_geometry(); self.viewport.set_planes(f, e); self.planes_uploaded = true; }`; the `paint` call passes `self.show_planes` as the new last argument.
- [ ] **Step 7: Verify** — `cargo clippy -- -D warnings 2>&1 | grep -c "^error"` → 0; `cargo test 2>&1 | grep FAILED` → none; `E2E=1 cargo test -p app 2>&1 | grep -E "test result"` → ok; `timeout 8 ./target/debug/cad-rs` runs without panic.
- [ ] **Step 8: Commit** — `git add crates/app && git commit -m "app: viewport draws translucent origin planes on an opaque light-grey background; grid renderer removed"`

### Task 3: View menu toggle

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `ViewApp.show_planes` from Task 2.
- Produces: `View` menu in `menu_bar` between Sketch and nothing else (third group), checkbox item labeled `Show planes`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn show_planes_defaults_on() {
    let app = ViewApp::default();
    assert!(app.show_planes);
}

// E2E=1 required (GPU + kittest). Menu items exist in the accesskit tree
// only while the menu is open.
#[test]
fn view_menu_toggles_show_planes_e2e() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::Vec2::new(800.0, 600.0))
        .wgpu()
        .build_eframe(|_cc| ViewApp::default());
    assert!(harness.state().show_planes, "starts on");

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Show planes").click();
    harness.run();
    assert!(!harness.state().show_planes, "toggled off");

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Show planes").click();
    harness.run();
    assert!(harness.state().show_planes, "toggled back on");

    // Toggling must not disturb sketch editing: a line still gets drawn.
    harness.get_by_label("Sketch mode").click();
    harness.run();
    harness.get_by_label("Line").click();
    harness.run();
    // ...reuse the click-closure pattern from line_tool_clicks_create_line_e2e
    // at two positions, then:
    assert_eq!(harness.state().sketch.entities.len(), 1, "line still drawable");
}
```

- [ ] **Step 2: Run to verify they fail** — `cargo test -p app show_planes` → unit FAIL (no such assertion path is fine: unit test passes if field exists; the e2e FAILs because no View menu exists). Expect the e2e to fail on `get_by_label("View")`.
- [ ] **Step 3: Implement** — in `menu_bar`, after the Sketch menu block:

```rust
ui.menu_button("View", |ui| {
    ui.checkbox(&mut self.show_planes, "Show planes");
});
```

- [ ] **Step 4: Run to verify they pass** — `cargo test -p app show_planes` → ok (unit + e2e; e2e needs `E2E=1`).
- [ ] **Step 5: Verify all** — `cargo test 2>&1 | grep -cE "test result: ok"` → 9; `cargo test 2>&1 | grep FAILED` → none; `cargo clippy -- -D warnings 2>&1 | grep -c "^error"` → 0; `timeout 8 ./target/debug/cad-rs` runs clean.
- [ ] **Step 6: Commit + push** — `git add crates/app && git commit -m "app: View menu with Show planes toggle (default on)" && git push`
