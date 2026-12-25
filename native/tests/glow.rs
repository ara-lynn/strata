use strata_native::{
    editor::{Asset, Editor},
    glow::Glow,
    physics::{BodyKind, Physics},
    save::Snapshot,
    simulation::Simulation,
};
#[test]
fn glow_roundtrip_and_undo_keep_identity_and_lamp_role() {
    let mut s = Simulation::new(137);
    let id = s.scenery.add_lamp(&mut s.physics, 140, 1100).unwrap();
    let mut editor = Editor::default();
    editor.enabled = true;
    editor.select(&s, [140.0, 1100.0]);
    assert_eq!(editor.selected, Some(id));
    assert_eq!(editor.spec.asset, Asset::Lamp);
    let before = s.physics.saved_prop(id).unwrap();
    let glow = Glow {
        intensity: 2.0,
        color: [30, 90, 255],
        radius: 8.0,
    };
    editor.spec.glow = glow;
    editor.apply_glow(&mut s);
    let after = s.physics.saved_prop(id).unwrap();
    assert_eq!(after.id, before.id);
    assert_eq!(after.position, before.position);
    assert_eq!(after.glow, Some(glow));
    editor.undo(&mut s);
    assert_eq!(s.physics.saved_prop(id).unwrap().glow, before.glow);
    assert!(s.scenery.lamps.contains(&id));
    editor.redo(&mut s);
    assert_eq!(s.physics.saved_prop(id).unwrap().glow, Some(glow));
    assert!(s.scenery.lamps.contains(&id));
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.physics.saved_prop(id).unwrap().glow, Some(glow));
}
#[test]
fn old_lamps_receive_defaults_but_explicit_zero_survives_loading() {
    let mut s = Simulation::new(137);
    let id = s.scenery.add_lamp(&mut s.physics, 140, 1100).unwrap();
    s.physics.configure_glow(id, Glow::default());
    let snapshot = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(&snapshot).unwrap();
    let restored: Snapshot = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        restored
            .restore()
            .unwrap()
            .physics
            .saved_prop(id)
            .unwrap()
            .glow
            .unwrap()
            .intensity,
        0.0
    );
    let p = json["props"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["id"].as_u64() == Some(id as u64))
        .unwrap();
    p.as_object_mut().unwrap().remove("glow");
    let old: Snapshot = serde_json::from_value(json).unwrap();
    assert!(
        old.restore()
            .unwrap()
            .physics
            .saved_prop(id)
            .unwrap()
            .glow
            .unwrap()
            .intensity
            > 0.0
    );
}
#[test]
fn arbitrary_objects_default_to_zero_and_invalid_saved_values_are_rejected() {
    let mut p = Physics::new(20.0, 20.0);
    let id = p.spawn(BodyKind::Crate, 100.0, 100.0).unwrap();
    assert_eq!(p.saved_prop(id).unwrap().glow.unwrap().intensity, 0.0);
    let mut saved = p.saved_prop(id).unwrap();
    saved.id += 1;
    saved.glow = Some(Glow {
        intensity: 99.0,
        ..Default::default()
    });
    let before = p.props.len();
    assert!(p.restore_prop(saved).is_err());
    assert_eq!(p.props.len(), before);
    assert!(
        !Glow {
            radius: f32::NAN,
            ..Default::default()
        }
        .valid()
    );
}
