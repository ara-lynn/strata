use strata_native::{
    catalog::{Catalog, MATERIALS_JSON, MaterialFile, OBJECTS_JSON, ObjectFile},
    editor::{Asset, Editor, ObjectSpec},
    physics::BodyKind,
};
fn parse(m: &MaterialFile, o: &ObjectFile) -> anyhow::Result<Catalog> {
    Catalog::parse(&serde_json::to_string(m)?, &serde_json::to_string(o)?)
}
fn files() -> (MaterialFile, ObjectFile) {
    (
        serde_json::from_str(MATERIALS_JSON).unwrap(),
        serde_json::from_str(OBJECTS_JSON).unwrap(),
    )
}
#[test]
fn flow_response_is_validated_and_old_catalogs_default_to_no_coupling() {
    let (mut m, o) = files();
    m.materials[2].flow_response.linear_drag = 60.1;
    assert!(parse(&m, &o).is_err());
    m.materials[2].flow_response.linear_drag = -0.1;
    assert!(parse(&m, &o).is_err());
    let (m, o) = files();
    let mut old = serde_json::to_value(m).unwrap();
    for material in old["materials"].as_array_mut().unwrap() {
        material.as_object_mut().unwrap().remove("flow_response");
    }
    let c = Catalog::parse(&old.to_string(), &serde_json::to_string(&o).unwrap()).unwrap();
    assert!(
        c.material_profiles()
            .iter()
            .all(|p| p.flow_response.linear_drag == 0.0)
    );
}
#[test]
fn glow_catalog_validates_bounds_and_preserves_old_files() {
    let (m, mut o) = files();
    o.presets[0].glow.radius = 17.0;
    assert!(parse(&m, &o).is_err());
    let (mut m, o) = files();
    m.materials[0].glow.intensity = -1.0;
    assert!(parse(&m, &o).is_err());
    let (m, mut o) = files();
    o.fire_glow.intensity = 8.1;
    assert!(parse(&m, &o).is_err());
    let mut m = serde_json::to_value(m).unwrap();
    let mut o = serde_json::to_value(o).unwrap();
    for material in m["materials"].as_array_mut().unwrap() {
        material.as_object_mut().unwrap().remove("glow");
    }
    for preset in o["presets"].as_array_mut().unwrap() {
        preset.as_object_mut().unwrap().remove("glow");
    }
    o.as_object_mut().unwrap().remove("fire_glow");
    let c = Catalog::parse(&m.to_string(), &o.to_string()).unwrap();
    assert!(c.presets.iter().all(|p| p.glow.intensity == 0.0));
    assert_eq!(c.fire_glow, strata_native::glow::Glow::fire());
}
#[test]
fn catalog_reordering_keeps_ids_and_simulation_tables_stable() {
    let (mut m, mut o) = files();
    m.materials.reverse();
    o.bodies.reverse();
    let c = parse(&m, &o).unwrap();
    assert_eq!(c.material(2).density, 81.0);
    assert_eq!(c.material(2).debris, 4);
    assert_eq!(c.body(BodyKind::Crate).size, [16.0, 16.0]);
    assert_eq!(c.material(200).debris, 200);
}
#[test]
fn edited_parameters_and_additional_presets_are_loaded() {
    let (mut m, mut o) = files();
    m.materials.iter_mut().find(|m| m.id == 2).unwrap().density = 99.0;
    let mut variant = o
        .presets
        .iter()
        .find(|p| p.generator == Asset::Tree)
        .unwrap()
        .clone();
    variant.id = "dry_giant".into();
    variant.name = "Сухое большое дерево".into();
    variant.bare = true;
    variant.size = [200, 400];
    o.presets.push(variant);
    let c = parse(&m, &o).unwrap();
    assert_eq!(c.material(2).density, 99.0);
    let preset = c.preset(Asset::Tree, Some("dry_giant"));
    let mut editor = Editor::default();
    editor.choose_preset(preset);
    assert_eq!(editor.spec.height, 400);
    assert!(editor.spec.bare);
    let saved = serde_json::to_string(&editor.spec).unwrap();
    let restored: ObjectSpec = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored.preset_id.as_deref(), Some("dry_giant"));
    assert_eq!(restored.height, 400);
}
#[test]
fn invalid_identity_dimensions_references_and_unknown_fields_are_rejected() {
    let (m, o) = files();
    let (mut bad, _) = files();
    bad.materials[2].id = 1;
    assert!(parse(&bad, &o).is_err());
    let (mut bad, _) = files();
    bad.materials[2].key = "sand".into();
    assert!(parse(&bad, &o).is_err());
    let (mut bad, _) = files();
    bad.materials[2].debris = 200;
    assert!(parse(&bad, &o).is_err());
    let (mut bad, _) = files();
    bad.materials[2].density = -1.0;
    assert!(parse(&bad, &o).is_err());
    let (_, mut bad) = files();
    bad.presets[0].size[0] = 500;
    assert!(parse(&m, &bad).is_err());
    let (_, mut bad) = files();
    bad.presets[0].width_range = [100.0, 10.0];
    assert!(parse(&m, &bad).is_err());
    let mut unknown: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    unknown["materials"][0]["densitty"] = 1.into();
    assert!(Catalog::parse(&unknown.to_string(), OBJECTS_JSON).is_err());
}
#[test]
fn external_directory_is_validated_by_real_startup_without_a_gpu() {
    let (mut m, o) = files();
    m.materials.iter_mut().find(|m| m.id == 2).unwrap().density = 97.0;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("materials.json"),
        serde_json::to_vec(&m).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("objects.json"),
        serde_json::to_vec(&o).unwrap(),
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_strata-native"))
        .args(["--config-check", "--config-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("stone density: 97.000"));
    std::fs::remove_file(dir.path().join("objects.json")).unwrap();
    let bad = std::process::Command::new(env!("CARGO_BIN_EXE_strata-native"))
        .args(["--config-check", "--config-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!bad.status.success());
}

#[test]
fn default_material_tables_preserve_previous_physics() {
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    for id in 0..=255u8 {
        if id == 22 {
            assert_eq!(
                c.material_profile(id).phase,
                strata_native::engine::material::Phase::Plasma
            );
            continue;
        }
        let old_density = match id {
            2 | 4 => 81.0,
            6 | 7 => 63.0,
            1 | 10 | 12 | 5 => 51.0,
            8 | 15 => 18.0,
            18 => 88.0,
            19 => 35.0,
            20 => 150.0,
            13 => 27.5,
            14 => 0.0,
            17 | 21 => 12.0,
            _ => 45.0,
        };
        let old_debris = match id {
            2 => 4,
            1 | 10 | 12 => 5,
            6 => 7,
            15 => 8,
            _ => id,
        };
        assert_eq!(c.material(id).density, old_density, "density for {id}");
        assert_eq!(c.material(id).debris, old_debris, "debris for {id}");
        assert_eq!(
            c.material(id).cohesive,
            matches!(id, 1 | 2 | 6 | 10 | 12 | 20)
        );
    }
}
#[test]
fn spark_contact_is_configurable_validated_and_optional_for_old_catalogs() {
    let (mut m, o) = files();
    let soil = m.materials.iter_mut().find(|d| d.id == 5).unwrap();
    soil.spark_contact = Some(strata_native::spark_physics::SparkContact {
        restitution: 0.7,
        tangent_retention: 0.4,
    });
    let c = parse(&m, &o).unwrap();
    assert_eq!(c.material(5).spark_contact.restitution, 0.7);
    m.materials
        .iter_mut()
        .find(|d| d.id == 5)
        .unwrap()
        .spark_contact
        .as_mut()
        .unwrap()
        .restitution = 1.1;
    assert!(parse(&m, &o).is_err());
    for d in &mut m.materials {
        d.spark_contact = None;
    }
    let c = parse(&m, &o).unwrap();
    assert!(c.material(5).spark_contact.restitution < c.material(2).spark_contact.restitution);
}
#[test]
fn liquid_catalog_validates_flow_and_upgrades_previous_catalogs() {
    let (mut m, o) = files();
    m.materials
        .iter_mut()
        .find(|m| m.id == 18)
        .unwrap()
        .liquid
        .as_mut()
        .unwrap()
        .fall_interval = 0;
    assert!(parse(&m, &o).is_err());
    let (mut m, o) = files();
    m.materials.retain(|m| !matches!(m.id, 18..=20));
    m.editor_palette.retain(|m| !matches!(m, 18..=20));
    let c = parse(&m, &o).unwrap();
    assert!(c.material(18).liquid.is_some());
    assert!(c.definition(19).glow.intensity > 0.0);
}
#[test]
fn lava_motion_profile_rejects_invalid_support_and_accepts_legacy_profiles() {
    let (mut m, o) = files();
    m.materials
        .iter_mut()
        .find(|m| m.id == 18)
        .unwrap()
        .liquid
        .as_mut()
        .unwrap()
        .motion
        .as_mut()
        .unwrap()
        .support = 2.0;
    assert!(parse(&m, &o).is_err());
    let (mut m, o) = files();
    m.materials
        .iter_mut()
        .find(|m| m.id == 18)
        .unwrap()
        .liquid
        .as_mut()
        .unwrap()
        .motion = None;
    assert!(parse(&m, &o).is_ok());
}

#[test]
fn phases_and_field_response_are_compiled_and_old_catalogs_remain_valid() {
    use strata_native::engine::material::Phase;
    let (mut m, mut o) = files();
    let c = parse(&m, &o).unwrap();
    assert_eq!(c.material_profile(0).phase, Phase::Gas);
    assert_eq!(c.material_profile(18).phase, Phase::Liquid);
    assert_eq!(c.material_profile(2).phase, Phase::Solid);
    assert_eq!(c.material_profile(255).phase, Phase::Liquid);
    assert_eq!(c.material_profile(20).field_response.magnetic, 1.0);
    for d in &mut m.materials {
        d.phase = None;
        d.field_response = Default::default();
    }
    for b in &mut o.bodies {
        b.material = None;
    }
    let c = parse(&m, &o).unwrap();
    assert_eq!(c.material_profile(18).phase, Phase::Liquid);
    assert_eq!(
        c.body(strata_native::physics::BodyKind::Crate).material,
        Some(8)
    );
    m.materials[2].field_response.magnetic = -1.0;
    assert!(parse(&m, &o).is_err());
    m.materials[2].field_response.magnetic = 0.0;
    o.bodies[0].material = Some(222);
    assert!(parse(&m, &o).is_err());
}
