# cad-rs — 3D Parametric CAD in Rust: Design

Date: 2026-12-17
Status: draft, pending partner approval

## Intent and why

cad-rs is a 3D parametric CAD application the partner is building **for
themselves and for learning**. The goal is not just to have a CAD tool but
to understand how a parametric CAD is put together: the geometry kernel
interface, the parametric feature tree and recompute engine, the sketcher
and its constraint solver, and the 3D GUI.

Success looks like: the partner can sketch on a workplane, add
constraints and dimensions, extrude and modify solids, change a
dimension, and watch the model regenerate — all in a GUI app they built.

## Approach (decided)

**OCCT kernel + SolveSpace constraint solver + own parametric layer + own GUI.**

The partner picked this explicitly by reference:

- **Open CASCADE Technology (OCCT)** — <https://github.com/Open-Cascade-SAS/OCCT> —
  does solid geometry: BRep data model, booleans, fillets/chamfers,
  extrudes/revolves, tessellation for rendering, STEP/STL import/export.
  Accessed from Rust via the `opencascade-rs` / `opencascade-sys` crates
  (<https://github.com/bschwind/opencascade-rs>), which build OCCT from
  source.
- **SolveSpace** — <https://github.com/solvespace/solvespace> — supplies
  the sketch constraint solver: its Jacobian/Newton solver with symbolic
  expression differentiation (the `src/solver` + `src/expr` part of the
  codebase), independent of its GUI or kernel. Integrated by FFI to the
  C++ solver first; a Rust port is a possible later learning exercise.
- **cad-rs itself** owns everything else: the document/feature-tree data
  model, the parametric recompute engine, the sketcher UI, and the GUI.

### Approaches considered and rejected

- **Pure Rust kernel** (e.g. `truck`, or from scratch): maximum learning
  but robust booleans/fillets in pure Rust are research-grade; would not
  yield a usable app in reasonable time. Rejected by the partner's goal
  of also *using* the tool.
- **Wholesale FFI of SolveSpace** (embed its whole sketch+solve layer):
  fastest to a working app but the learning becomes glue code, and it
  drags in SolveSpace's kernel instead of OCCT. Rejected.

## License constraints

- SolveSpace is **GPLv3**. Linking (FFI) or porting its solver makes
  cad-rs a GPLv3 project. The partner accepts this.
- OCCT is LGPL-2.1 (with exception); fine for a GPL app and for dynamic
  use. `opencascade-rs` is MIT.
- No proprietary kernel code; everything else is ours to license as
  GPLv3 alongside.

## Goals

1. A desktop GUI app (Linux first) for sketch-based part design.
2. Sketch on a workplane: lines, circles, arcs; dimensions and
   constraints solved by the SolveSpace solver.
3. Part operations: extrude, revolve, boolean (union/difference/intersect),
   fillet/chamfer, hole.
4. Parametric feature tree: features reference sketches and earlier
   features; editing any parameter regenerates the model.
5. 3D viewport: orbit/pan/zoom, shaded solid with visible edges,
   selection of faces/edges for sketches and operations.
6. Export STL (3D printing) and STEP (interchange); import STEP/STL at
   least for viewing.

## Non-goals (for v1)

- Assembly-level modeling (multiple parts, mates).
- Sheet metal, surface modeling, wireframe.
- Multi-document tabs, undo beyond full history replay (see Open
  questions — undo can come from the immutable document log).
- Windows/macOS builds (Linux first; wgpu and OCCT are portable, keep it
  honest but don't test on other OSes).
- A scripting/CLI interface (the GUI is the product; a headless recompute
  entry point may exist for tests).

## Anti-goals (what would make this a failure even if it works)

- A click-recorder GUI that hides the parametric machinery — the point is
  to build and expose the feature tree, not to fake it.
- Geometry correctness worse than what 3D printing demands (watertight
  solids from real BRep, not mesh booleans).
- Skipping the recompute engine and rebuilding the whole document on
  every keystroke in a way that makes editing feel broken.

## Architecture

Four layers, top-down:

1. **GUI (`app`)** — `egui` panels (feature tree, sketch editor, property
   panel) + a `wgpu` viewport. Camera: orbit/pan/zoom. The viewport
   renders a tessellated mesh of the current solid plus overlay geometry
   (sketch curves, workplane grids, selection highlights).
   Tessellation comes from OCCT's `BRepMesh_IncrementalMesh`; face
   triangulations and polygon-on-triangulation edges are lifted into
   vertex/index buffers each recompute.
2. **Parametric engine (`model`)** — pure Rust, no OCCT types. The
   document is a DAG of **features** (Sketch, Extrude, Revolve, Boolean,
   Fillet, ...) with parameters and references to inputs. Recompute:
   topological walk from dirty nodes, each feature calls the kernel
   layer, results cached by feature. Sketches hold 2D entities
   (point/line/circle/arc), constraints, and named dimensions; their
   solved positions are an input to recompute.
3. **Kernel bridge (`kernel`)** — safe Rust wrappers around
   `opencascade-rs` exposing the operations the feature tree needs:
   make primitives, extrude/revolve planar wire(s), booleans,
   fillet/chamfer by edge selection, tessellate, export. Owns OCCT
   shape handles.
4. **Solver bridge (`solver`)** — FFI to SolveSpace's C++ constraint
   solver (`solvespace` core compiled as a library): build a
   `System` from our sketch entities/constraints, solve, read back
   positions and drag responses. Our sketch data model stays in Rust;
   the C++ side sees plain doubles.

The GUI never touches OCCT or solver types; it talks to `model`, which
drives `kernel` and `solver`.

### Rendering the sketch interaction

Sketch mode: camera snaps to the workplane, pointer picks are unprojected
to plane coordinates, entities render as overlay line/point primitives.
Dragging a point pushes a "where" constraint into the solver, re-solves
each frame (the solver is fast at sketch scale), and the solved sketch
re-drives dependent features' preview.

### Document persistence

The document serializes to a versioned format (RON or JSON): features,
parameters, sketch entities, constraints. No OCCT state is saved;
everything regenerates from the tree on load (also the undo story:
mutations produce a new document version; undo = revert to previous).

## Milestones

1. **Skeleton app** — `egui` + `wgpu` window, orbit/pan/zoom camera,
   render an imported mesh. Proves the GUI/graphics stack.
2. **OCCT up** — build `opencascade-rs`; make a box; tessellate; render
   shaded with edges; export STL. Proves the kernel bridge.
3. **Sketch on a plane** — pick a face or default plane; draw
   lines/circles; dimension-driven (parameter panel edits solve via
   SolveSpace FFI). Live solve while editing.
4. **Features** — extrude the sketch; boolean ops; fillet. Viewport
   updates from recompute.
5. **Feature tree** — tree panel, edit any parameter, partial recompute;
   document save/load.
6. **Sketch constraints** — full constraint set (coincident, parallel,
   tangent, symmetric...) beyond dimensions; drag-to-solve.

Milestones 1–2 are the risk de-risking steps (build chains); 3 is the
first end-to-end parametric loop.

## Decided in review (2026-12-17)

- **Who writes the code:** the agent builds everything, in milestone
  commits with design notes per layer; the partner learns by reviewing
  the commits and notes. The plan and commits must stay reviewable at
  that grain.
- **Time budget:** no deadline. Milestone-based, not calendar-based;
  full constraint set stays in scope.
- **Broken topological references (v1):** when an edit invalidates a
  face/edge reference, the affected feature is marked errored and the
  user re-picks the target. Name-based healing is out of scope for v1.
- **Dimensions/parameters (my call):** parameters support references to
  other parameters and simple arithmetic expressions; the expression
  graph feeds both the sketch solver and feature parameters.
- **Kernel bindings (my call):** extending or forking `opencascade-rs`
  (MIT) when its public API lacks an operation we need is acceptable.
- **Bodies (my call):** one active body per document; boolean results
  that would split into multiple solids are surfaced as an error for v1.

## What's left to the builder

- Exact crate versions / OCCT build method the current `opencascade-rs`
  supports (it builds OCCT via cmake; pin what works).
- The SolveSpace FFI surface: which subset of its solver API to compile
  (its `system`/`param`/`entity` structures) and how to build it as a
  library from the SolveSpace tree.
- Widget layout, colors, and other GUI detail.
- Test strategy per layer (kernel bridge golden-model tests, solver
  round-trip tests, recompute idempotence tests).
- Crate organization (workspace with the four layers as crates is the
  default suggestion; a single crate with modules is acceptable if
  simpler).

## Open questions for the partner

- None; all resolved in review (see "Decided in review").
