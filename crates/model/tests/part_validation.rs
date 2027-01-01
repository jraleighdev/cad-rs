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
    params.insert(12u32, 0.0);
    params.insert(13u32, 50.0);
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
        version: model::part::PART_VERSION,
        name: "t".into(),
        features: vec![model::part::PartFeature { name: "F".into(), sketches: vec![valid_sketch()] }],
        variables: vec![],
        unit: model::Unit::Mm,
    }
;
    assert!(part.validate().is_ok());
}

#[test]
fn origin_references_validate_correctly() {
    let mut sk = valid_sketch();
    // Coincident to the origin (id 100) is legal — already in valid_sketch.
    // Midpoint to the origin is not.
    sk.constraints
        .push(SketchConstraint::Midpoint { point: 100, line: 200 });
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
    sk2.constraints[1] =
        SketchConstraint::Distance { a: 999, b: 111, value: 1.0, var: None, offset: 0.0 };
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
    sk.entities
        .push(SketchEntity::Circle { id: 201, center: 999, radius_param: 10, dist_entity: 11 });
    assert!(sk.validate().unwrap_err().contains("999"));
    let mut sk2 = valid_sketch();
    sk2.entities
        .push(SketchEntity::Arc { id: 202, center: 110, start: 111, end: 999 });
    assert!(sk2.validate().unwrap_err().contains("999"));
}

#[test]
fn horizontal_on_circle_is_rejected() {
    // add_constraint enforces entity *type*, not just existence — a
    // loaded file must meet the same bar or the solver aborts (SIGABRT
    // reproduced by the reviewer).
    let mut sk = valid_sketch();
    sk.entities.push(SketchEntity::Circle { id: 201, center: 110, radius_param: 10, dist_entity: 11 });
    sk.constraints.push(SketchConstraint::Horizontal { line: 201 });
    assert!(sk.validate().unwrap_err().contains("201"));
    let mut sk2 = valid_sketch();
    sk2.constraints.push(SketchConstraint::Diameter { circle: 200, value: 5.0, var: None, angle: 0.0 });
    assert!(sk2.validate().unwrap_err().contains("200"));
}

#[test]
fn dimension_bound_to_unknown_variable_rejected() {
    // A dimension's var tag must name a row in the part's variables
    // table — else the app's apply-on-edit silently does nothing.
    let mut sk = valid_sketch();
    sk.constraints.push(SketchConstraint::Distance {
        a: 110,
        b: 111,
        value: 50.0,
        var: Some("height".into()),
        offset: 0.0,
    });
    let part = Part {
        version: model::part::PART_VERSION,
        name: "t".into(),
        features: vec![model::part::PartFeature { name: "F".into(), sketches: vec![sk] }],
        variables: vec![model::Variable { name: "width".into(), value: 10.0, unitless: false, unit: None }],
        unit: model::Unit::Mm,
    }
;
    let msg = part.validate().unwrap_err().to_string();
    assert!(msg.contains("height") && msg.contains("unknown variable"), "{msg}");
}

#[test]
fn binding_to_declared_variable_accepted() {
    let mut sk = valid_sketch();
    sk.constraints.push(SketchConstraint::Distance {
        a: 110,
        b: 111,
        value: 50.0,
        var: Some("width".into()),
        offset: 0.0,
    });
    let part = Part {
        version: model::part::PART_VERSION,
        name: "t".into(),
        features: vec![model::part::PartFeature { name: "F".into(), sketches: vec![sk] }],
        variables: vec![model::Variable { name: "width".into(), value: 50.0, unitless: false, unit: None }],
        unit: model::Unit::Mm,
    }
;
    assert!(part.validate().is_ok());
}

#[test]
fn standalone_variable_without_bindings_accepted() {
    // User variables exist on their own (the "+" button) — no binding
    // required.
    let part = Part {
        version: model::part::PART_VERSION,
        name: "t".into(),
        features: vec![model::part::PartFeature { name: "F".into(), sketches: vec![valid_sketch()] }],
        variables: vec![model::Variable { name: "spare".into(), value: 1.0, unitless: false, unit: None }],
        unit: model::Unit::Mm,
    }
;
    assert!(part.validate().is_ok());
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
        version: model::part::PART_VERSION,
        name: "t".into(),
        features: vec![model::part::PartFeature { name: "F".into(), sketches: vec![sk] }],
        variables: vec![],
        unit: model::Unit::Mm,
    }
;
    let path = temp_file("badref");
    part.save(&path).unwrap();
    assert!(matches!(
        Part::load(&path),
        Err(PartFileError::Invalid(_))
    ));
    let _ = std::fs::remove_file(&path);
}
