# Construction Geometry Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Any sketch entity (line/circle/arc) can be flagged as construction geometry — select it, press `Q` — it stays in the sketch, solves and dimensions normally, renders dashed, and is excluded from future profile (extrude wire) detection.

**Architecture:** A parallel id-set on the sketch (`Sketch.construction: BTreeSet<u32>`, chosen approach in the approved spec) — no new entity variants, no solver changes, old files load with an empty set via serde default. The app toggles ids on `Q`; rendering splits flagged entities' segments into dashes in the existing sketch channel.

**Tech Stack:** Rust workspace (`crates/model`, `crates/app`), serde JSON part files, wgpu LineList overlay, egui/kittest tests.

**Spec:** `docs/superpowers/specs/2026-12-22-sketch-construction-geometry-design.md` (approved 2026-12-22)

## Global Constraints

- `PART_VERSION` stays 1; old part files (no `construction` key) must load — `#[serde(default)]` on the `SketchData` field.
- Solver untouched: construction is a UI/ownership flag only. No `SketchEntity` variant changes; every existing exhaustive `match` stays untouched.
- Deletion keeps the set honest: every removal path prunes stale ids.
- Entity ids in the set always reference existing entities.

## Review Focus

Failure modes the spec implies that no task's main flow exercises:

1. **Old part file without the `construction` key** → loads with an empty set, nothing errors. *(Pinned: Task 1, `old_file_without_construction_key_loads`.)*
2. **Cascade deletion (delete a shared point, its lines die)** → flagged ids of the cascaded lines leave the set. *(Pinned: Task 1, `remove_entity_prunes_construction_ids`.)*
3. **Esc-truncation path (`cancel_tool` for arc/polygon) removes flagged entities** → the set is pruned via the same `drop_constraints_referencing` point. *(Pinned: Task 1, `drop_constraints_referencing_prunes_construction_ids`.)*
4. **Tiny entity shorter than one dash** → renders solid, never invisible. *(Pinned: Task 3, `short_construction_line_stays_visible`.)*
5. **Construction entity selected or hovered** → normal orange highlight / yellow hover still apply (same channels, dashes dropped when highlighted). *(Existing selection-channel behavior untouched; covered by the Task 3 dashed test asserting only the non-selected channel.)*

---

### Task 1: Model — construction set, toggle, pruning, serde

**Files:**
- Modify: `crates/model/src/sketch.rs`
- Create: `crates/model/tests/construction.rs`

**Interfaces:**
- Consumes: existing `Sketch::add_point/add_line`, `remove_entity`, `drop_constraints_referencing`.
- Produces (Tasks 2–3 depend on these exact names):
  - `Sketch.construction: std::collections::BTreeSet<u32>` (pub field)
  - `Sketch::toggle_construction(&mut self, entity_id: u32)` — inserts or removes
  - `Sketch::is_construction(&self, entity_id: u32) -> bool`

- [ ] **Step 1: Write the failing tests** in `crates/model/tests/construction.rs`

```rust
use model::{Plane, Sketch};

#[test]
fn toggle_flags_and_unflags_entity() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    assert!(!sk.is_construction(line));
    sk.toggle_construction(line);
    assert!(sk.is_construction(line));
    sk.toggle_construction(line);
    assert!(!sk.is_construction(line));
}

#[test]
fn remove_entity_prunes_construction_ids() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let c = sk.add_point(0.0, 50.0);
    let l1 = sk.add_line(a, b);
    let l2 = sk.add_line(b, c);
    sk.toggle_construction(l1);
    sk.toggle_construction(l2);
    // Deleting one line's shared point cascades both lines away.
    sk.remove_entity(b);
    assert!(sk.construction.is_empty(), "cascaded entities must leave the set");
}

#[test]
fn drop_constraints_referencing_prunes_construction_ids() {
    // The cancel-tool (Esc truncation) path prunes via
    // drop_constraints_referencing, not remove_entity — same honesty rule.
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    sk.toggle_construction(line);
    let gone: std::collections::HashSet<u32> = [line].into_iter().collect();
    sk.drop_constraints_referencing(&gone, &std::collections::HashSet::new());
    assert!(!sk.construction.contains(&line));
}

#[test]
fn construction_flag_roundtrips_through_part_file() {
    use model::Part;
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let line = sk.add_line(a, b);
    sk.toggle_construction(line);
    let path = std::env::temp_dir().join(format!("cadrs-construct-{}.cadrs", std::process::id()));
    Part::from_sketch("ref", &sk).save(&path).unwrap();
    let part = Part::load(&path).unwrap();
    let back = part.into_first_sketch().unwrap();
    assert!(back.is_construction(line), "flag must survive save/load");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn old_file_without_construction_key_loads() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let json = serde_json::to_string(&sk).unwrap();
    // Strip the construction key: simulate a pre-construction file.
    let stripped = {
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v.as_object_mut().unwrap().remove("construction");
        v.to_string()
    };
    let back: Sketch = serde_json::from_str(&stripped).unwrap();
    assert!(back.construction.is_empty());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model --test construction`
Expected: FAIL — `no field 'construction'` / `no method 'toggle_construction'`

- [ ] **Step 3: Implement in `crates/model/src/sketch.rs`**

- `Sketch` gains `pub construction: std::collections::BTreeSet<u32>`; `on_plane` initializes it empty.
- Helpers:
```rust
pub fn toggle_construction(&mut self, entity_id: u32) {
    if !self.construction.remove(&entity_id) {
        self.construction.insert(entity_id);
    }
}

pub fn is_construction(&self, entity_id: u32) -> bool {
    self.construction.contains(&entity_id)
}
```
- `SketchData` gains `#[serde(default)] pub construction: std::collections::BTreeSet<u32>`; both `From` impls copy the field.
- `drop_constraints_referencing`: first line of the body prunes the set —
```rust
self.construction.retain(|id| !gone_entities.contains(id));
```
(covers `remove_entity` and the Esc-truncation path — its only two callers.)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p model`
Expected: PASS (construction tests + existing suite)

- [ ] **Step 5: Commit**

```bash
git add crates/model/src/sketch.rs crates/model/tests/construction.rs
git commit -m "model: construction-geometry flag set with toggle and deletion pruning"
```

---

### Task 2: App — the Q toggle

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `Sketch::toggle_construction`, `Sketch::is_construction` (Task 1).
- Produces: `ViewApp::toggle_construction_selected(&mut self)` — toggles every entity selection in `self.selected`, ignores point selections, sets an Info status hint and `sketch_dirty`/`part_dirty`.

- [ ] **Step 1: Write the failing tests** (in the `#[cfg(test)] mod tests` in `crates/app/src/main.rs`, alongside the `delete_selected` tests)

```rust
#[test]
fn q_toggle_flags_selected_entity() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    app.selected = vec![Selection::Line(line)];
    app.toggle_construction_selected();
    assert!(app.sketch.is_construction(line));
    assert!(app.part_dirty);
    assert!(app.status_hint.is_some());
}

#[test]
fn q_toggle_twice_returns_to_profile() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    app.selected = vec![Selection::Line(line)];
    app.toggle_construction_selected();
    app.toggle_construction_selected();
    assert!(!app.sketch.is_construction(line));
}

#[test]
fn q_toggle_ignores_point_selection() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    app.selected = vec![Selection::Point(a)];
    app.toggle_construction_selected();
    assert!(!app.sketch.is_construction(line));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app q_toggle`
Expected: FAIL — `no method 'toggle_construction_selected'`

- [ ] **Step 3: Implement in `crates/app/src/main.rs`**

- Method (near `delete_selected`):
```rust
/// Q with entities selected: toggle each between profile and
/// construction (the Onshape convention, same select-then-act
/// pattern as Delete). Points and the origin are ignored.
fn toggle_construction_selected(&mut self) {
    let ids: Vec<u32> = self
        .selected
        .iter()
        .filter_map(|sel| match *sel {
            Selection::Line(id) | Selection::Circle(id) | Selection::Arc(id) => Some(id),
            Selection::Point(_) => None,
        })
        .collect();
    let n = ids.len();
    for id in &ids {
        self.sketch.toggle_construction(*id);
    }
    // Status text reflects the after-state: how many of the toggled
    // ids are flagged now.
    let flagged = ids.iter().filter(|id| self.sketch.is_construction(**id)).count();
    if flagged == 0 {
        self.status_hint = Some((StatusSeverity::Info, format!("{n} → profile")));
    } else {
        self.status_hint = Some((StatusSeverity::Info, format!("{flagged} → construction")));
    }
    self.sketch_dirty = true;
    self.part_dirty = true;
}
```
Status hint (`StatusSeverity::Info`): when the sketch now flags ≥1 of the touched ids → `"N → construction"`; else `"N → profile"`. Count `ids.len()`; no-op with no entity selections (no hint, no dirty).
- Key wiring: next to the Delete branch in the input block (`i.key_pressed(egui::Key::Delete)` at ~line 2665), add `construction_requested = i.key_pressed(egui::Key::Q)`; handle it beside `delete_requested`:
```rust
if construction_requested {
    self.toggle_construction_selected();
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app q_toggle`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: Q toggles selected entities to/from construction"
```

---

### Task 3: App — dashed rendering for construction entities

**Files:**
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `Sketch::is_construction` (Task 1); the entity loop in `sketch_segments` (~line 348).
- Produces: `ViewApp::push_dashed(dest: &mut Vec<[f32; 3]>, solid: &[[f32; 3]])` — re-emits a solid pair-list as dashes (3 mm on / 2 mm off, plane units); a run shorter than one dash renders solid.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn construction_line_renders_dashed() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(50.0, 0.0);
    let line = app.sketch.add_line(a, b);
    let base = app.sketch_segments(None).normal.len(); // solid: one pair
    app.sketch.toggle_construction(line);
    app.sketch_dirty = true;
    let dashed = app.sketch_segments(None).normal.len();
    assert!(dashed > base, "a dashed 50 mm line emits more than its one pair");
}

#[test]
fn short_construction_line_stays_visible() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(0.0, 0.0);
    let b = app.sketch.add_point(2.0, 0.0);
    let line = app.sketch.add_line(a, b);
    app.sketch.toggle_construction(line);
    app.sketch_dirty = true;
    let n = app.sketch_segments(None).normal.len();
    // 2 mm line: shorter than one dash — must render.
    let mut probe = Vec::new();
    let solid = [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0]];
    ViewApp::push_dashed(&mut probe, &solid);
    assert_eq!(probe.len(), 2, "sub-dash run renders solid");
    assert!(n >= 2, "line pair still present");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p app construction_line_renders_dashed short_construction`
Expected: FAIL — `no function 'push_dashed'`; the dashed count equals the solid count

- [ ] **Step 3: Implement in `crates/app/src/main.rs`**

- In the entity loop of `sketch_segments` (~line 348), for each entity build its solid pairs into a local `Vec` (as today into `dest`), then: if `self.sketch.is_construction(e.id())` call `Self::push_dashed(dest, &local)` else `dest.append(&mut local)`. The selected branch is unchanged (flagged entity that is selected still highlights solid in `highlighted`).
- Helper (near `push_arrowhead`):
```rust
/// Re-emit a solid polyline (chained [f32;3] pairs) as dashes:
/// 3 mm on, 2 mm off, in plane units; a run shorter than one dash
/// renders solid (wgpu lines are fixed-width, so dashing is the
/// construction differentiator).
fn push_dashed(dest: &mut Vec<[f32; 3]>, solid: &[[f32; 3]]) {
    const ON: f32 = 3.0;
    const PERIOD: f32 = 5.0; // ON + 2 mm off
    let mut phase = 0.0f32; // position in the dash cycle, flows across chords
    for pair in solid.chunks_exact(2) {
        let (a, b) = (pair[0], pair[1]);
        let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        if seg < 1e-9 {
            continue;
        }
        let mut s = 0.0f32;
        while s < seg {
            let on = phase < ON;
            let step = if on { ON - phase } else { PERIOD - phase };
            let end = seg.min(s + step);
            if on {
                let t = |x: f32| x / seg;
                dest.push([
                    a[0] + (b[0] - a[0]) * t(s),
                    a[1] + (b[1] - a[1]) * t(s),
                    a[2] + (b[2] - a[2]) * t(s),
                ]);
                dest.push([
                    a[0] + (b[0] - a[0]) * t(end),
                    a[1] + (b[1] - a[1]) * t(end),
                    a[2] + (b[2] - a[2]) * t(end),
                ]);
            }
            phase = (phase + (end - s)) % PERIOD;
            s = end;
        }
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p app`
Expected: PASS (new tests + existing suite)

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: construction entities render dashed (3 on / 2 off mm)"
```

---

### Task 4: Validation, clippy, merge

- [ ] **Step 1:** `cargo test` (workspace). Kittest GPU tests may flake in parallel — a SIGSEGV rerun goes serial: `cargo test -p app -- --test-threads=1`.
- [ ] **Step 2:** `cargo clippy --workspace 2>&1 | grep -c warning:` — must be 0 (clippy exits 0 with warnings; grep the count, don't trust the exit code).
- [ ] **Step 3:** Fresh whole-branch reviewer subagent; one fix pass on its findings.
- [ ] **Step 4:** Merge to `main` locally (standing rule), close `cad-rs-gue`, sync beads, move the Board card to Done. Push only on explicit ask.
- [ ] **Step 5:** Manual acceptance on screen (user): draw a line, `Q` → dashed; `Q` again → solid; constrain/dimension/drag a construction line; delete it; save/reload keeps the flag.
