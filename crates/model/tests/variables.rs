//! Variables storage and dimension-binding tags (variables-for-dimensions spec).

use model::{Part, Plane, Sketch, SketchConstraint, SketchError};

#[test]
fn bound_dimension_roundtrips_through_serde() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let idx = sk
        .add_constraint(SketchConstraint::Distance {
            a,
            b,
            value: 50.0,
            var: Some("width".to_string()),
            offset: 0.0,
        })
        .unwrap();
    let json = serde_json::to_string(&sk).unwrap();
    assert!(json.contains("\"var\":\"width\""), "tag rides in the JSON: {json}");
    let back: Sketch = serde_json::from_str(&json).unwrap();
    assert_eq!(back.dimension_var(idx), Some("width"));
}

#[test]
fn constraint_json_without_var_field_loads_unbound() {
    // An old file's constraint object has no "var" key: strip it from a
    // fresh serialization and the constraint loads as a plain dimension.
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    sk.add_constraint(SketchConstraint::Distance {
        a,
        b,
        value: 50.0,
        var: Some("width".to_string()),
        offset: 0.0,
    })
    .unwrap();
    let mut json: serde_json::Value = serde_json::to_value(&sk).unwrap();
    for c in json["constraints"].as_array_mut().unwrap() {
        if let Some(c) = c.get_mut("Distance").and_then(|d| d.as_object_mut()) {
            c.remove("var");
        }
    }
    let sk: Sketch = serde_json::from_value(json).unwrap();
    assert_eq!(sk.dimension_var(0), None, "old file loads as a plain dimension");
}

#[test]
fn part_json_without_variables_key_loads_empty_table() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance {
        a,
        b,
        value: 50.0,
        var: None,
        offset: 0.0,
    });
    let part = Part::from_sketch("bracket", &sk);
    let json = serde_json::to_string_pretty(&part).unwrap();
    // Pre-variables file: strip the variables key if present, reload.
    let old: serde_json::Value = serde_json::from_str(&json).unwrap();
    let old = match old {
        serde_json::Value::Object(mut m) => {
            m.remove("variables");
            serde_json::Value::Object(m)
        }
        other => other,
    };
    let loaded: Part = serde_json::from_value(old).unwrap();
    assert!(
        loaded.variables.is_empty(),
        "old part file loads with an empty variable table"
    );
}

#[test]
fn bind_and_unbind_set_only_the_tag() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let idx = sk
        .add_constraint(SketchConstraint::Distance {
            a,
            b,
            value: 50.0,
            var: None,
            offset: 0.0,
        })
        .unwrap();

    sk.bind_dimension(idx, Some("width".to_string())).unwrap();
    assert_eq!(sk.dimension_var(idx), Some("width"));
    // Value untouched by the bind.
    let model::SketchConstraint::Distance { value, var, .. } = &sk.constraints[idx as usize] else {
        panic!("dimension constraint");
    };
    assert_eq!(*value, 50.0);
    assert_eq!(var.as_deref(), Some("width"));

    sk.bind_dimension(idx, None).unwrap();
    assert_eq!(sk.dimension_var(idx), None, "unbind clears the tag");
    assert_eq!(sk.constraints.len(), 1, "unbind never removes the constraint");
}

#[test]
fn bind_dimension_rejects_non_dimension_constraints() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(50.0, 0.0);
    let _ = sk.add_line(a, b);
    let idx = sk
        .add_constraint(SketchConstraint::Coincident { a, b })
        .unwrap();
    assert_eq!(
        sk.bind_dimension(idx, Some("width".to_string())),
        Err(SketchError::UnknownConstraint),
        "coincidence is not a dimension"
    );
}

#[test]
fn dimension_offset_serde_defaults_and_roundtrips() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(30.0, 30.0);
    let b = sk.add_point(80.0, 30.0);
    let _ = sk.add_line(a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance {
        a,
        b,
        value: 50.0,
        var: None,
        offset: 12.0,
    });

    // Old file: no "offset" key → offset 0.0 (renders as today).
    let mut old: serde_json::Value = serde_json::to_value(&sk).unwrap();
    for c in old["constraints"].as_array_mut().unwrap() {
        if let Some(d) = c.get_mut("Distance").and_then(|d| d.as_object_mut()) {
            d.remove("offset");
        }
    }
    let back: Sketch = serde_json::from_value(old).unwrap();
    let model::SketchConstraint::Distance { offset, .. } = &back.constraints[0] else {
        panic!("dimension constraint");
    };
    assert_eq!(*offset, 0.0, "old files load on the line");

    // New file: the offset round-trips.
    let json = serde_json::to_string(&sk).unwrap();
    assert!(json.contains("\"offset\":12.0"), "offset rides in the JSON");
    let back: Sketch = serde_json::from_str(&json).unwrap();
    let model::SketchConstraint::Distance { offset, .. } = &back.constraints[0] else {
        panic!("dimension constraint");
    };
    assert_eq!(*offset, 12.0);
}

#[test]
fn failed_solve_keeps_params() {
    // A solve that cannot be satisfied (Distance 40 between the arc's
    // ends vs. a ⌀10 on the arc) must not mutate the sketch: the
    // pre-solve state stands and the failure is reported.
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(40.0, 0.0);
    let _ = sk.add_line(a, b);
    let c = sk.add_point(20.0, 0.0);
    let arc = sk.add_arc(c, a, b);
    let _ = sk.add_constraint(SketchConstraint::Distance {
        a,
        b,
        value: 40.0,
        var: None,
        offset: 0.0,
    });
    let _ = sk.add_constraint(SketchConstraint::Diameter {
        circle: arc,
        value: 10.0,
        var: None,
        angle: 0.0,
    });
    let params_before = sk.params.clone();
    let status = sk.solve();
    assert!(
        matches!(status, model::SolveStatus::Inconsistent),
        "the system is over-constrained: {status:?}"
    );
    assert_eq!(sk.params, params_before, "a failed solve mutates nothing");
}

#[test]
fn set_dimension_offset_sets_only_the_offset() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let a = sk.add_point(30.0, 30.0);
    let b = sk.add_point(80.0, 30.0);
    let _ = sk.add_line(a, b);
    let idx = sk
        .add_constraint(SketchConstraint::Distance {
            a,
            b,
            value: 50.0,
            var: None,
            offset: 0.0,
        })
        .unwrap();
    sk.set_dimension_offset(idx, 12.0).unwrap();
    let SketchConstraint::Distance { value, offset, .. } = &sk.constraints[0] else {
        panic!("dimension constraint");
    };
    assert_eq!(*offset, 12.0);
    assert_eq!(*value, 50.0, "value untouched by the offset edit");

    // A value edit leaves the offset alone.
    sk.set_dimension(idx, 40.0).unwrap();
    let SketchConstraint::Distance { value, offset, .. } = &sk.constraints[0] else {
        panic!("dimension constraint");
    };
    assert_eq!(*value, 40.0);
    assert_eq!(*offset, 12.0);

    // Non-dimension constraints refuse.
    let cidx = sk.add_constraint(SketchConstraint::Coincident { a, b }).unwrap();
    assert_eq!(
        sk.set_dimension_offset(cidx, 5.0),
        Err(SketchError::UnknownConstraint)
    );
}

#[test]
fn dimension_angle_serde_defaults_and_roundtrips() {
    let mut sk = Sketch::on_plane(Plane::XY);
    let c = sk.add_point(40.0, 40.0);
    let circ = sk.add_circle(c, 25.0);
    let _ = sk.add_constraint(SketchConstraint::Diameter {
        circle: circ,
        value: 50.0,
        var: None,
        angle: 90.0,
    });

    // Old file: no "angle" key → angle 0.0.
    let mut old: serde_json::Value = serde_json::to_value(&sk).unwrap();
    for constr in old["constraints"].as_array_mut().unwrap() {
        if let Some(d) = constr.get_mut("Diameter").and_then(|d| d.as_object_mut()) {
            d.remove("angle");
        }
    }
    let back: Sketch = serde_json::from_value(old).unwrap();
    let SketchConstraint::Diameter { angle, .. } = &back.constraints[0] else {
        panic!("diameter constraint");
    };
    assert_eq!(*angle, 0.0, "old files load at angle 0");

    // New file: the angle round-trips.
    let json = serde_json::to_string(&sk).unwrap();
    assert!(json.contains("\"angle\":90.0"), "angle rides in the JSON");
    let back: Sketch = serde_json::from_str(&json).unwrap();
    let SketchConstraint::Diameter { angle, .. } = &back.constraints[0] else {
        panic!("diameter constraint");
    };
    assert_eq!(*angle, 90.0);

    // set_dimension_angle sets it and never touches the value.
    sk.set_dimension_angle(0, 45.0).unwrap();
    let SketchConstraint::Diameter { value, angle, .. } = &sk.constraints[0] else {
        panic!("diameter constraint");
    };
    assert_eq!(*angle, 45.0);
    assert_eq!(*value, 50.0);
    // A value edit leaves the angle alone.
    sk.set_dimension(0, 60.0).unwrap();
    let SketchConstraint::Diameter { value, angle, .. } = &sk.constraints[0] else {
        panic!("diameter constraint");
    };
    assert_eq!(*value, 60.0);
    assert_eq!(*angle, 45.0);

    // Non-dimension constraints refuse.
    let a = sk.add_point(0.0, 0.0);
    let b = sk.add_point(10.0, 0.0);
    let cidx = sk.add_constraint(SketchConstraint::Coincident { a, b }).unwrap();
    assert_eq!(
        sk.set_dimension_angle(cidx, 5.0),
        Err(SketchError::UnknownConstraint)
    );
}

#[test]
fn incident_file_loads_and_survives_failures() {
    // The requester's saved state from the "adding a dimension to the arc
    // broke everything" incident: rectangle + top arc + ⌀10 on the arc
    // (conflicting with the pinned ends) + width-bound distances. It must
    // load completely, solve to Inconsistent without mutating anything,
    // and round-trip.
    let path = std::path::PathBuf::new()
        .join("tests")
        .join("fixtures")
        .join("error_incident.cadrs");
    let part = Part::load(&path).unwrap();
    assert_eq!(part.variables.len(), 1, "the width variable survived");
    let mut sk = part.clone().into_first_sketch().unwrap();
    assert_eq!(sk.entities.len(), 5, "4 lines + 1 arc");
    assert_eq!(sk.constraints.len(), 10, "nothing was lost in the file");
    assert_eq!(part.variables.len(), 1, "the width variable survived");

    let params_before = sk.params.clone();
    let status = sk.solve();
    assert!(
        matches!(
            status,
            model::SolveStatus::Inconsistent | model::SolveStatus::DidntConverge
        ),
        "the ⌀10 conflicts with the pinned ends: {status:?}"
    );
    assert_eq!(
        sk.params, params_before,
        "a failed solve must not deform the loaded sketch"
    );
    assert_eq!(sk.failed_constraints.len(), 1, "the conflicting ⌀ is marked");

    // The reported recovery: entering a workable value resolves again —
    // ⌀20 matches the pinned semicircle.
    let dia_idx = sk
        .constraints
        .iter()
        .position(|c| matches!(c, model::SketchConstraint::Diameter { .. }))
        .unwrap() as u32;
    let _ = sk.set_dimension(dia_idx, 20.0);
    let status = sk.solve();
    assert!(
        matches!(status, model::SolveStatus::SolvedOk { .. } | model::SolveStatus::RedundantOk),
        "the workable value resolves: {status:?}"
    );

    // And the whole thing round-trips.
    let out = std::env::temp_dir().join("cadrs-incident-roundtrip.cadrs");
    let mut back_part = Part::from_sketch("incident", &sk);
    back_part.variables = part.variables.clone();
    back_part.save(&out).unwrap();
    let re = Part::load(&out).unwrap();
    assert_eq!(re.into_first_sketch().unwrap().constraints.len(), 10);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn part_variables_roundtrip() {
    let sk = Sketch::on_plane(Plane::XY);
    let mut part = Part::from_sketch("bracket", &sk);
    part.variables = vec![model::Variable {
        name: "width".to_string(),
        value: 50.0,
        unitless: false,
        unit: None,
    }];
    let json = serde_json::to_string_pretty(&part).unwrap();
    let back: Part = serde_json::from_str(&json).unwrap();
    assert_eq!(back.variables.len(), 1);
    assert_eq!(back.variables[0].name, "width");
    assert_eq!(back.variables[0].value, 50.0);
}
