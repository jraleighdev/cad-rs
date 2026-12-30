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
fn part_variables_roundtrip() {
    let sk = Sketch::on_plane(Plane::XY);
    let mut part = Part::from_sketch("bracket", &sk);
    part.variables = vec![model::Variable {
        name: "width".to_string(),
        value: 50.0,
    }];
    let json = serde_json::to_string_pretty(&part).unwrap();
    let back: Part = serde_json::from_str(&json).unwrap();
    assert_eq!(back.variables.len(), 1);
    assert_eq!(back.variables[0].name, "width");
    assert_eq!(back.variables[0].value, 50.0);
}
