# Vendored libslvs

The SolveSpace geometric constraint solver as a standalone C library.

- Upstream: https://github.com/solvespace/solvespace
- Pinned commit: `bce2a5c8bd9a552c5efe8380f12d13c47a54559d` (master, 2026-12)
- License: **GPLv3** (upstream); this file set carries the upstream copyright
  headers verbatim. cad-rs is GPLv3 as a whole by design (see
  `docs/superpowers/specs/2026-12-17-cad-rs-design.md`).

## Contents

- `src/` — solver core from upstream `src/`: `lib.cpp` (the C API),
  `constrainteq.cpp`, `entity.cpp`, `expr.cpp`, `system.cpp`, `util.cpp`,
  and the headers they need (`dsc.h`, `defs.h`, `expr.h`, `exprbase.h`,
  `handle.h`, `param.h`, `polygon.h`, `resource.h`, `sketch.h`, `solvespace.h`,
  `ttf.h`, `ui.h`, `util.h`, `srf/surface.h`, `render/render.h`,
  `platform/platform.h`, `platform/gui.h`).
- `include/slvs.h` — the C API header, unmodified.
- `shim/platform_shim.cpp` — **our code**, replacing upstream
  `platform/platformbase.cpp` so the build does not need mimalloc: a
  zero-initialized temporary arena on plain malloc and stderr DebugPrint.
  Upstream `platformbase.cpp` is vendored for reference but not compiled.

## Build

Compiled directly by `crates/solver/build.rs` with the `cc` crate
(`-DLIBRARY`, C++17, Eigen3 headers — installed via `brew install eigen`).

## Known quirks

- The solver keeps global state (`static Sketch SK` in `lib.cpp`) and is
  NOT thread-safe; `solver::System::solve` serializes with a process-wide
  mutex.
- Each `FreeAllTemporary` (invoked internally per solve) frees the arena;
  repeated solves are fine.
