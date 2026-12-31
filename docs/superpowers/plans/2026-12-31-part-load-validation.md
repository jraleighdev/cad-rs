# Part Load Validation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `Part::load` rejects a `.cadrs` file whose references don't resolve — missing solver params, dangling point/entity/constraint ids, duplicate ids, stale construction ids, non-finite params — with a `PartFileError::Invalid(String)` naming the offending reference, and surfaces load failures on the app's status line.

**Architecture:** Pure boundary checks (`SketchData::validate`, `Part::validate`) composed in `load` before anything is constructed; version peeked from `serde_json::Value` before struct parse so a drifted newer file reports `UnsupportedVersion`, not a JSON error. The app's error arm moves from stderr to the status line.

**Tech Stack:** Rust workspace (`crates/model`, `crates/app`), serde_json, existing temp-file test patterns.

**Spec:** `docs/superpowers/specs/2026-12-31-part-load-validation-design.md` (approved 2026-12-31 in the Inbox)

## Global Constraints

- No valid file may start failing: workplane group params 1–7 are legitimately absent (merged in later), the origin point id (`ORIGIN_POINT` = 100) is a legal reference for Coincident/Distance, and every existing fixture must keep loading.
- Validation is pure: no mutation, no repair; first problem found wins.
- `PART_VERSION` stays 1.

## Review Focus

Failure modes the spec implies that no task's main flow exercises:

1. **A minimal hand-trimmed file without params 1–7 loads** — the workplane-merge rule must not become a false rejection. *(Pinned: Task 1, `minimal_file_without_workplane_params_validates`.)*
2. **Origin-referencing constraints stay valid** — Coincident to the origin is a legal, common case; Midpoint to the origin is refused. *(Pinned: Task 1, `origin_references_validate_correctly`.)*
3. **A version-less file reports version 0, not a JSON error.** *(Pinned: Task 1, `missing_version_reports_zero`.)*
4. **A failed open leaves the app's sketch untouched** — no partial state swap. *(Pinned: Task 2, `open_failure_leaves_sketch_and_shows_status`.)*
5. **Existing fixtures still load** — including `error_incident.cadrs`. *(Covered: existing `part_file.rs`/`variables.rs` fixture tests run in Task 3's suite; no new test.)*

---

### Task 1: Model — SketchData::validate, Part::validate, load version-peek

**Files:**
- Modify: `crates/model/src/sketch.rs` (`SketchData::validate`), `crates/model/src/part.rs` (`PartFileError::Invalid`, `Part::validate`, `Part::load`)
- Create: `crates/model/tests/part_validation.rs`

**Interfaces:**
- Consumes: `SketchData` fields (public), `ORIGIN_POINT`/`SketchEntity`/`SketchConstraint` (same crate), `PART_VERSION`.
- Produces (Task 2 depends on these):
  - `PartFileError::Invalid(String)` — Display: `invalid part file: {0}`
  - `SketchData::validate(&self) -> Result<(), String>`
  - `Part::validate(&self) -> Result<(), PartFileError>`
  - `Part::load` returning `Invalid`/`UnsupportedVersion` as designed.

- [ ] **Step 1: Write the failing tests** in `crates/model/tests/part_validation.rs`

```rust
use model::{Part, PartFileError, Plane, Point2, SketchConstraint, SketchData, SketchEntity};

use std::collections::BTreeMap;
use std::path::PathBuf;

fn temp_file(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("cadrs-valid-{}-{}.cadrs", std::process::id(), tag))
}

/// A valid minimal sketch: no workplane params (they merge in later),
/// one line, one Coincident to the origin, all references resolve.
fn valid_sketch() -> SketchData {
    let mut params = BTreeMap::new();
    params.insert(10u32, 0.0);
    params.insert(11u32, 50.0);
    SketchData {
        plane: Plane::XY,
        points: vec![
            Point2 { id: 110, u_param: 10, v_param: 11 },
            Point2 { id: 111, u_param: 12, v_param: 13 },
        ],
        entities: vec![SketchEntity::Line { id: 200, p1: 110, p2: 111 }],
        constraints: vec![
            SketchConstraint::Coincident { a: 110, b: 100 }, // 100 = the origin
            SketchConstraint::Horizontal { line: 200 },
        ],
        params,
        construction: Default::default(),
    }
}

#[test]
fn valid_sketch_validates() {
    assert_eq!(valid_sketch().validate(), Ok(()));
}

#[test]
fn minimal_file_without_workplane_params_validates() {
    // The valid sketch deliberately carries no params 1-7: they are
    // merged in at conversion time and may be absent on disk.
    let part = Part {
        version: model::PART_VERSION,
        name: "t".into(),
        features: vec![model::PartFeature { name: "F".into(), sketches: vec![valid_sketch()] }],
        variables: vec![],
    };
    assert!(part.validate().is_ok());
}

#[test]
fn origin_references_validate_correctly() {
    let mut sk = valid_sketch();
    // Coincident to the origin (id 100) is legal — already in valid_sketch.
    // Midpoint to the origin is not.
    sk.constraints.push(SketchConstraint::Midpoint { point: 100, line: 200 });
    assert!(sk.validate().is_err());
}

#[test]
fn missing_point_param_is_rejected() {
    let mut sk = valid_sketch();
    sk.points[0].v_param = 99; // no such param
    assert!(sk.validate().unwrap_err().contains("param 99"));
}

#[test]
fn missing_entity_point_reference_is_rejected() {
    let mut sk = valid_sketch();
    sk.entities[0] = SketchEntity::Line { id: 200, p1: 110, p2: 999 };
    assert!(sk.validate().unwrap_err().contains("999"));
}

#[test]
fn missing_constraint_reference_is_rejected() {
    let mut sk = valid_sketch();
    sk.constraints[1] = SketchConstraint::Horizontal { line: 999 };
    assert!(sk.validate().unwrap_err().contains("999"));
    let mut sk2 = valid_sketch();
    sk2.constraints[1] = SketchConstraint::Distance { a: 999, b: 111, value: 1.0, var: None, offset: 0.0 };
    assert!(sk2.validate().unwrap_err().contains("999"));
}

#[test]
fn duplicate_ids_are_rejected() {
    let mut sk = valid_sketch();
    sk.points.push(Point2 { id: 110, u_param: 10, v_param: 11 });
    assert!(sk.validate().unwrap_err().contains("duplicate"));
    let mut sk2 = valid_sketch();
    sk2.entities.push(SketchEntity::Line { id: 200, p1: 110, p2: 111 });
    assert!(sk2.validate().unwrap_err().contains("duplicate"));
}

#[test]
fn stale_construction_id_is_rejected() {
    let mut sk = valid_sketch();
    sk.construction.insert(999);
    assert!(sk.validate().unwrap_err().contains("999"));
}

#[test]
fn nan_param_is_rejected() {
    let mut sk = valid_sketch();
    sk.params.insert(14, f64::NAN);
    assert!(sk.validate().unwrap_err().contains("param 14"));
}

#[test]
fn circle_and_arc_references_are_checked() {
    let mut sk = valid_sketch();
    sk.entities.push(SketchEntity::Circle { id: 201, center: 999, radius_param: 10, dist_entity: 11 });
    assert!(sk.validate().unwrap_err().contains("999"));
    let mut sk2 = valid_sketch();
    sk2.entities.push(SketchEntity::Arc { id: 202, center: 110, start: 111, end: 999 });
    assert!(sk2.validate().unwrap_err().contains("999"));
}

#[test]
fn newer_version_with_garbage_body_reports_version() {
    let path = temp_file("v2");
    std::fs::write(&path, r#"{"cadrs_version": 2, "body_not": ["compatible"]}"#).unwrap();
    assert!(matches!(
        Part::load(&path),
        Err(PartFileError::UnsupportedVersion(2))
    ));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn missing_version_reports_zero() {
    let path = temp_file("v0");
    std::fs::write(&path, r#"{"name": "no version header"}"#).unwrap();
    assert!(matches!(
        Part::load(&path),
        Err(PartFileError::UnsupportedVersion(0))
    ));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn bad_reference_fails_at_load() {
    // A full round-trip then a hand-corruption of the JSON.
    let mut sk = valid_sketch();
    sk.points[0].v_param = 99;
    let part = Part {
        version: model::PART_VERSION,
        name: "t".into(),
        features: vec![model::PartFeature { name: "F".into(), sketches: vec![sk] }],
        variables: vec![],
    };
    let path = temp_file("badref");
    part.save(&path).unwrap();
    assert!(matches!(
        Part::load(&path),
        Err(PartFileError::Invalid(_))
    ));
    let _ = std::fs::remove_file(&path);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p model --test part_validation`
Expected: FAIL — `no variant 'Invalid'`, `no method 'validate'` (compile errors are the RED)

- [ ] **Step 3: Implement in `crates/model/src/sketch.rs`**

```rust
impl SketchData {
    /// Boundary check for a loaded sketch: every reference must resolve.
    /// Pure — checks only, no repair. Workplane group params (1-7) are
    /// merged in at conversion time and may be absent on disk.
    pub fn validate(&self) -> Result<(), String> {
        const WORKPLANE_PARAMS: std::ops::RangeInclusive<u32> = 1..=7;
        let known_param = |h: u32| self.params.contains_key(&h) || WORKPLANE_PARAMS.contains(&h);
        let point_ids: std::collections::HashSet<u32> = self.points.iter().map(|p| p.id).collect();
        let entity_ids: std::collections::HashSet<u32> = self.entities.iter().map(|e| e.id()).collect();
        let known_point = |id: u32| point_ids.contains(&id) || id == crate::sketch::ORIGIN_POINT;

        for p in &self.points {
            if !known_param(p.u_param) {
                return Err(format!("point {} references missing param {}", p.id, p.u_param));
            }
            if !known_param(p.v_param) {
                return Err(format!("point {} references missing param {}", p.id, p.v_param));
            }
        }
        for e in &self.entities {
            let (id, refs): (u32, Vec<(u32, &str)>) = match *e {
                SketchEntity::Line { id, p1, p2 } => (id, vec![(p1, "point"), (p2, "point")]),
                SketchEntity::Circle { id, center, radius_param, dist_entity } => (
                    id,
                    vec![(center, "point"), (radius_param, "param"), (dist_entity, "param")],
                ),
                SketchEntity::Arc { id, center, start, end } => (
                    id,
                    vec![(center, "point"), (start, "point"), (end, "point")],
                ),
            };
            // (each ref: points checked via known_point, params via known_param)
            ...
        }
        ...
    }
}
```

Full body requirements (write it plain, per-ref helper above or inline):
- duplicate point ids: `Err("duplicate point id {id}")` when any id occurs twice;
- duplicate entity ids likewise;
- entity refs: `known_point` for point refs, `known_param` for param refs, `Err("entity {id} references missing {kind} {v}")`;
- constraints, one arm per variant with the same known rules `add_constraint` enforces: Coincident/Distance → both points `known_point`; Diameter → circle is a known entity; Horizontal/Vertical/Parallel/Perpendicular/EqualLength/Angle/Tangent → both entities known; Midpoint → point `known_point` **and not the origin**, line a known entity; `Err("constraint {i} references missing {kind} {v}")` (i = index in `constraints`);
- construction: `Err("construction references missing entity {id}")` for any id not in `entity_ids`;
- params finite: `Err("param {h} is not finite")` for NaN/infinite values;
- workplane params 1–7 checked by `known_param` even when absent from the map (they exist by construction).

- [ ] **Step 4: Implement in `crates/model/src/part.rs`**

- `PartFileError::Invalid(String)` + Display arm `write!(f, "invalid part file: {0}")` + `source()` → `None`.
- `Part::validate`: run each feature's each sketch's `SketchData::validate`, mapping the message: `Err(PartFileError::Invalid(msg))`.
- `Part::load`:
```rust
pub fn load(path: &Path) -> Result<Part, PartFileError> {
    let text = std::fs::read_to_string(path).map_err(PartFileError::Io)?;
    // Peek the version before struct parse: a drifted newer file reports
    // its version, not a misleading field error.
    let value: serde_json::Value = serde_json::from_str(&text).map_err(PartFileError::Json)?;
    let version = value.get("cadrs_version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version != PART_VERSION as u64 {
        return Err(PartFileError::UnsupportedVersion(version as u32));
    }
    let part: Part = serde_json::from_value(value).map_err(PartFileError::Json)?;
    part.validate()?;
    Ok(part)
}
```
- `Display` for `UnsupportedVersion(v)` where v = 0 should read sensibly (existing message works: "unsupported part file version 0").

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p model`
Expected: PASS (validation tests + existing suite, including the `error_incident.cadrs` fixture)

- [ ] **Step 6: Commit**

```bash
git add crates/model/src/sketch.rs crates/model/src/part.rs crates/model/tests/part_validation.rs
git commit -m "model: validate loaded parts at the boundary (refs, ids, finite params)"
```

---

### Task 2: App — surface load failures on the status line

**Files:**
- Modify: `crates/app/src/main.rs` (`open_from_path` error arm)

**Interfaces:**
- Consumes: `Part::load` error variants (Task 1); `StatusSeverity::Error`, `status_hint`.
- Produces: no API change — a behavior change in the `Err` arm.

- [ ] **Step 1: Write the failing test** (in `mod tests`)

```rust
#[test]
fn open_failure_leaves_sketch_and_shows_status() {
    let mut app = ViewApp::default();
    app.enter_sketch();
    let a = app.sketch.add_point(1.0, 2.0);
    let before_points = app.sketch.points.len();
    let path = std::env::temp_dir().join(format!("cadrs-openfail-{}.cadrs", std::process::id()));
    std::fs::write(&path, "{\"cadrs_version\": 2}").unwrap();
    app.open_from_path(path.clone());
    let _ = std::fs::remove_file(&path);
    assert_eq!(app.sketch.points.len(), before_points, "sketch untouched");
    assert!(app.sketch.points.iter().any(|p| p.id == a), "the drawn point survives");
    assert!(matches!(
        app.status_hint,
        Some((StatusSeverity::Error, ref msg)) if msg.contains("version")
    ), "failure surfaced on the status line");
    assert_eq!(app.file_path, None, "not adopted as the open file");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p app open_failure_leaves_sketch_and_shows_status`
Expected: FAIL — `status_hint` is None (the error went to stderr)

- [ ] **Step 3: Implement** — the `Err(e)` arm of `open_from_path`:

```rust
Err(e) => {
    self.status_hint = Some((StatusSeverity::Error, format!("open failed: {e}")));
}
```
(The success arm already leaves the sketch consistent; the failure arm touches nothing else.)

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p app --bin cad-rs`
Expected: PASS (new test + existing suite)

- [ ] **Step 5: Commit**

```bash
git add crates/app/src/main.rs
git commit -m "app: surface part-open failures on the status line"
```

---

### Task 3: Validation, clippy, merge

- [ ] **Step 1:** `cargo test --workspace`. Kittest GPU tests may flake in parallel — a SIGSEGV rerun goes serial: `cargo test -p app -- --test-threads=1`.
- [ ] **Step 2:** `cargo clippy --workspace 2>&1 | grep -c "^warning"` — must be 0.
- [ ] **Step 3:** Fresh whole-branch reviewer subagent; one fix pass on its findings.
- [ ] **Step 4:** Merge to `main` locally (standing rule), close `cad-rs-pls`, sync beads, move the Board card to Done. Push only on explicit ask.
- [ ] **Step 5:** Manual acceptance (user): File > Open a hand-edited broken file — red status message names the reference, sketch stays; a good file still opens.
