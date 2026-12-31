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
    assert!(
        sk.construction.is_empty(),
        "cascaded entities must leave the set"
    );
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
