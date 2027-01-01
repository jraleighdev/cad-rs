use model::{parse_measure, format_value, Measure, Part, Unit, Variable};
use std::path::PathBuf;

fn temp_file(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("cadrs-units-{}-{}.cadrs", std::process::id(), tag))
}

#[test]
fn parses_bare_number_in_default_unit() {
    assert_eq!(parse_measure("5", Unit::Mm), Ok(Measure::Length(5.0)));
    assert_eq!(parse_measure("5", Unit::In), Ok(Measure::Length(127.0)));
}

#[test]
fn suffix_overrides_default() {
    assert_eq!(parse_measure("2cm", Unit::Mm), Ok(Measure::Length(20.0)));
    assert_eq!(parse_measure("1in", Unit::Mm), Ok(Measure::Length(25.4)));
    assert_eq!(parse_measure("50mm", Unit::In), Ok(Measure::Length(50.0)));
}

#[test]
fn case_and_whitespace_tolerant() {
    assert_eq!(parse_measure(" 1 IN ", Unit::Mm), Ok(Measure::Length(25.4)));
    assert_eq!(parse_measure("4 UL", Unit::Mm), Ok(Measure::Unitless(4.0)));
}

#[test]
fn unitless_counts_are_not_scaled() {
    // A count is a count regardless of the part's unit.
    assert_eq!(parse_measure("4ul", Unit::In), Ok(Measure::Unitless(4.0)));
}

#[test]
fn unknown_suffix_or_junk_refused_naming_input() {
    assert!(parse_measure("5 xx", Unit::Mm).unwrap_err().contains("xx"));
    assert!(parse_measure("abc", Unit::Mm).unwrap_err().contains("abc"));
}

#[test]
fn non_finite_is_refused() {
    // Must never reach the solver.
    assert!(parse_measure("1e400", Unit::Mm).is_err());
    assert!(parse_measure("inf", Unit::Mm).is_err());
    assert!(parse_measure("nan", Unit::Mm).is_err());
}

#[test]
fn resolved_unit_folds_the_two_fields() {
    use model::VarUnit;
    let v = |unitless: bool, unit: Option<Unit>| Variable {
        name: "x".into(),
        value: 1.0,
        unitless,
        unit,
    };
    assert_eq!(v(false, None).resolved_unit(), VarUnit::Default);
    assert_eq!(v(false, Some(Unit::In)).resolved_unit(), VarUnit::Length(Unit::In));
    assert_eq!(v(true, None).resolved_unit(), VarUnit::Count);
    // The count flag wins — a row can't be both.
    assert_eq!(v(true, Some(Unit::Mm)).resolved_unit(), VarUnit::Count);
}

#[test]
fn variable_unit_field_roundtrips() {
    let mut part = Part::from_sketch("t", &Default::default());
    part.variables = vec![Variable {
        name: "w".into(),
        value: 10.0,
        unitless: false,
        unit: Some(Unit::In),
    }];
    let path = temp_file("varunit");
    part.save(&path).unwrap();
    let loaded = Part::load(&path).unwrap();
    assert_eq!(loaded.variables[0].unit, Some(Unit::In));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn old_unitless_file_still_counts() {
    use model::VarUnit;
    let value: serde_json::Value = serde_json::from_str(
        r#"{"cadrs_version": 1, "name": "old", "features": [],
            "variables": [{"name": "count", "value": 4.0, "unitless": true}]}"#,
    )
    .unwrap();
    let part: Part = serde_json::from_value(value).unwrap();
    assert!(matches!(part.variables[0].resolved_unit(), VarUnit::Count));
}

#[test]
fn old_variable_without_either_loads_default() {
    use model::VarUnit;
    let value: serde_json::Value = serde_json::from_str(
        r#"{"cadrs_version": 1, "name": "old", "features": [],
            "variables": [{"name": "width", "value": 10.0}]}"#,
    )
    .unwrap();
    let part: Part = serde_json::from_value(value).unwrap();
    assert!(matches!(part.variables[0].resolved_unit(), VarUnit::Default));
}

#[test]
fn format_value_scales_to_the_unit() {
    assert_eq!(format_value(50.8, Unit::Mm), "50.8");
    assert_eq!(format_value(50.8, Unit::In), "2.0");
}

#[test]
fn suffix_strings() {
    assert_eq!(Unit::Mm.suffix(), "mm");
    assert_eq!(Unit::In.suffix(), "in");
}

#[test]
fn part_unit_roundtrips() {
    let mut part = Part::from_sketch("t", &Default::default());
    part.unit = Unit::In;
    let path = temp_file("unit");
    part.save(&path).unwrap();
    let loaded = Part::load(&path).unwrap();
    assert_eq!(loaded.unit, Unit::In);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn old_file_without_unit_loads() {
    let value: serde_json::Value = serde_json::from_str(
        r#"{"cadrs_version": 1, "name": "old", "features": [], "variables": []}"#,
    )
    .unwrap();
    let part: Part = serde_json::from_value(value).unwrap();
    assert_eq!(part.unit, Unit::Mm);
}

#[test]
fn variable_unitless_roundtrips() {
    let mut part = Part::from_sketch("t", &Default::default());
    part.variables = vec![Variable {
        name: "count".into(),
        value: 4.0,
        unitless: true,
        unit: None,
    }];
    let path = temp_file("unitless");
    part.save(&path).unwrap();
    let loaded = Part::load(&path).unwrap();
    assert!(loaded.variables[0].unitless);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn old_file_without_unitless_flag_loads() {
    let value: serde_json::Value = serde_json::from_str(
        r#"{"cadrs_version": 1, "name": "old", "features": [],
            "variables": [{"name": "width", "value": 10.0}]}"#,
    )
    .unwrap();
    let part: Part = serde_json::from_value(value).unwrap();
    assert!(!part.variables[0].unitless);
}
