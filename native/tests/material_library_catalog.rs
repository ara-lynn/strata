use strata_native::{
    catalog::{Catalog, MATERIALS_JSON, MaterialParams, OBJECTS_JSON},
    engine::material::Phase,
};
fn legacy() -> serde_json::Value {
    let mut data: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    data.as_object_mut().unwrap().remove("substances");
    for m in data["materials"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("substance");
    }
    data
}
fn hot_tables(c: &Catalog) -> serde_json::Value {
    let values: Vec<_> = (0..=255)
        .map(|id| {
            let MaterialParams {
                friction,
                collision_class,
                liquid,
                spark_contact,
                density,
                cohesive,
                debris,
                loose,
                slump_depth,
                blast_resistance,
                blast_residue,
                foot_scatter,
                burn_seconds,
                acceleration,
                terminal_speed,
            } = *c.material(id);
            serde_json::json!([
                friction,
                collision_class,
                liquid,
                spark_contact,
                density,
                cohesive,
                debris,
                loose,
                slump_depth,
                blast_resistance,
                blast_residue,
                foot_scatter,
                burn_seconds,
                acceleration,
                terminal_speed
            ])
        })
        .collect();
    serde_json::Value::Array(values)
}
#[test]
fn legacy_adapter_preserves_all_hot_parameters_profiles_and_shader_constants() {
    let modern = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let old = Catalog::parse(&legacy().to_string(), OBJECTS_JSON).unwrap();
    assert_eq!(hot_tables(&modern), hot_tables(&old));
    assert_eq!(modern.shader_constants(), old.shader_constants());
    for id in 0..=255 {
        let a = modern.material_profile(id);
        let b = old.material_profile(id);
        assert_eq!(
            (a.phase, a.field_response, a.flow_response, a.surface),
            (b.phase, b.field_response, b.flow_response, b.surface)
        );
        assert_eq!(modern.material_index(id), old.material_index(id));
    }
}
#[test]
fn water_snow_ice_are_variants_and_canonical_freezing_target_is_explicit() {
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let lib = c.material_library();
    let water = lib.material(c.material_index(255).unwrap()).unwrap();
    for id in [13, 21] {
        let solid = lib.material(c.material_index(id).unwrap()).unwrap();
        assert_eq!(solid.substance, water.substance);
        assert_eq!(solid.phase, Phase::Solid);
    }
    let substance = lib.substance(water.substance).unwrap();
    assert_eq!(substance.phase_target(Phase::Solid), c.material_index(13));
    assert_eq!(substance.phase_target(Phase::Liquid), c.material_index(255));
    assert!(substance.phase_target(Phase::Gas).is_none());
    assert_eq!(
        lib.phase_variants(water.substance, Phase::Solid)
            .unwrap()
            .len(),
        2
    );
    assert!(substance.thermal.is_some());
    assert!(c.material_index(200).is_none());
}
#[test]
fn new_catalog_references_are_validated_without_implicit_phase_changes() {
    let original: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    let mut bad = original.clone();
    bad["materials"][2]["substance"] = "missing".into();
    assert!(Catalog::parse(&bad.to_string(), OBJECTS_JSON).is_err());
    let mut bad = original.clone();
    bad["materials"][2]
        .as_object_mut()
        .unwrap()
        .remove("substance");
    assert!(Catalog::parse(&bad.to_string(), OBJECTS_JSON).is_err());
    let mut bad = original;
    bad.as_object_mut().unwrap().remove("substances");
    assert!(Catalog::parse(&bad.to_string(), OBJECTS_JSON).is_err());
}
#[test]
fn thermal_edits_are_physical_data_and_require_restart() {
    use strata_native::game_data::GamePack;
    let base = GamePack::load(None, None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut value: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    let water = value["substances"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == "water")
        .unwrap();
    water["thermal"]["transitions"][0]["latent_heat"] = 400.0.into();
    std::fs::write(dir.path().join("materials.json"), value.to_string()).unwrap();
    std::fs::write(dir.path().join("objects.json"), OBJECTS_JSON).unwrap();
    let edited = GamePack::load(None, Some(dir.path())).unwrap();
    assert!(!base.live_compatible(&edited));
}
