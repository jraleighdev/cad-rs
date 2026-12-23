# cad-rs

A parametric 3D CAD application written in Rust.

This is a **learning project**: I wanted to understand how real CAD software works by
building one. Geometry comes from OCCT (the Open CASCADE kernel behind FreeCAD and many
commercial tools), sketch solving comes from SolveSpace's constraint solver, and the
whole application layer — sketch model, constraints, rendering, UI — is built on top of
them. The code is written by an AI agent (Claude, via [OpenCode](https://opencode.ai))
working with me: I review, steer, and approve every change; the agent implements. If
you've ever wondered what "AI pair programming" looks like on a long-running project,
this repo is that.

## What it does today

- **3D viewport** — orbit/pan/zoom camera (wgpu), light-grey workspace with the three
  origin planes (XY / YZ / XZ), toggleable from a View menu
- **Sketching** — enter sketch mode on any origin plane and draw lines, circles,
  rectangles, polygons, and arcs with live hover previews
- **Constraints** — the full 2D set: coincident (also auto-applied when you draw near an
  existing point), horizontal, vertical, parallel, perpendicular, equal length, angle,
  tangent, distance, diameter — plus **drag-to-solve**: grab any point and the sketch
  re-solves live while you drag
- **Dimensions** — add driven dimensions and edit them in a panel; the solver moves the
  geometry to match
- **Export** — save any solid as STL

## How it's put together

Four crates, strictly layered (mm everywhere at this level; f32 only at the GPU):

```
crates/
  app/     egui UI, wgpu renderer, tools, camera (no OCCT types, no unsafe)
  model/   the sketch data model: entities, constraints, solver mapping
  solver/  safe Rust wrapper over vendored SolveSpace libslvs (GPLv3)
  kernel/  OCCT bridge: solids, tessellation, STL export (unsafe lives here)
```

Flow: the UI edits the **model**, the **model** maps to a constraint **system** that
SolveSpace solves, and finished geometry goes through the **kernel** to become OCCT
shapes that get tessellated for the GPU. Sketching always happens on one of the three
origin planes, in millimeters, with the solver as the single source of truth for where
every point sits.

Key dependencies: OCCT (the Open CASCADE geometry kernel, via `opencascade-sys`),
SolveSpace's `libslvs` constraint solver (vendored under `third_party/`), `egui` +
`wgpu` for UI and rendering, and `glam` for math.

## Building it

Prerequisites: a Rust toolchain (2024 edition), plus CMake and a C++ compiler — the
first build compiles OCCT from bundled sources and takes a while.

```bash
cargo run        # build + launch (first build is slow; subsequent ones aren't)
cargo test       # unit + model tests
E2E=1 cargo test -p app   # adds GPU end-to-end tests (kittest drives the real UI)
```

Linux first. Units are millimeters; floats are f64 everywhere except the GPU boundary.

## Where it's going

The sketching half works; the solid-modeling half is being built next, in order:
extrude a sketch profile into a solid → extrude depth as a live parameter →
booleans (fuse/cut) → fillets → a real feature tree → save/load → STEP import/export.
Issues for each live in [Beads](https://github.com/gastownhall/beads) (`bd ready`).

## License

GPLv3 — SolveSpace's solver is GPLv3, which makes the whole project GPLv3.
