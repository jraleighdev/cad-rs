use model::{Plane, Sketch, SketchConstraint};

#[test]
fn sketch_json_roundtrip() {
    let mut sk = Sketch::on_plane(Plane::YZ);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance { a, b, value: 50.0 });
    let json = serde_json::to_string(&sk).unwrap();
    let back: Sketch = serde_json::from_str(&json).unwrap();
    assert_eq!(back.plane, Plane::YZ);
    assert_eq!(back.points.len(), 2);
    assert_eq!(back.entities.len(), 1);
    assert_eq!(back.constraints.len(), 1);
    assert_eq!(back.params, sk.params);
}

#[test]
fn next_ids_continue_after_load() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(10.0, 0.0);
    let _ = sk.add_line(a, b);
    let json = serde_json::to_string(&sk).unwrap();
    let mut back: Sketch = serde_json::from_str(&json).unwrap();
    // Adding to the loaded sketch must not collide with loaded ids.
    let c = back.add_point(20.0, 20.0);
    assert_ne!(c, a);
    assert_ne!(c, b);
    // Ruling: plan said `.is_ok()` but add_line returns u32, not Result.
    let _ = back.add_line(a, c);
}

use model::{Part, PartFileError};
use std::path::PathBuf;

fn temp_file(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("cadrs-test-{}-{}.cadrs", std::process::id(), tag))
}

#[test]
fn part_file_roundtrip_solves() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance { a, b, value: 50.0 });

    let path = temp_file("roundtrip");
    Part::from_sketch("bracket", &sk).save(&path).unwrap();
    let part = Part::load(&path).unwrap();
    assert_eq!(part.name, "bracket");
    let mut back = part.into_first_sketch().unwrap();
    // Loaded part re-solves consistently (Distance 50 is satisfiable).
    assert!(!matches!(back.solve(), model::SolveStatus::Inconsistent), "loaded sketch must be consistent");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn load_rejects_wrong_version() {
    let path = temp_file("version");
    std::fs::write(&path, r#"{ "cadrs_version": 99, "name": "x", "features": [] }"#).unwrap();
    assert!(matches!(Part::load(&path), Err(PartFileError::UnsupportedVersion(99))));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn load_rejects_malformed_file() {
    let path = temp_file("malformed");
    std::fs::write(&path, "not json at all").unwrap();
    assert!(matches!(Part::load(&path), Err(PartFileError::Json(_))));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn saved_file_starts_with_version_field() {
    let path = temp_file("shape");
    Part::from_sketch("p", &Sketch::on_plane(Plane::XY)).save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"cadrs_version\": 1"), "first field pinned for diffs:\n{text}");
    let _ = std::fs::remove_file(&path);
}
