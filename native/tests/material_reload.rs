use strata_native::{
    catalog,
    editor_assets::{MaterialAsset, read_json},
};
#[test]
fn saved_variant_activates_without_restart_and_keeps_old_leases_and_base_water() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("catalog")).unwrap();
    std::fs::write(
        temp.path().join("catalog/materials.json"),
        catalog::MATERIALS_JSON,
    )
    .unwrap();
    std::fs::write(
        temp.path().join("catalog/objects.json"),
        catalog::OBJECTS_JSON,
    )
    .unwrap();
    catalog::initialize(Some(&temp.path().join("catalog"))).unwrap();
    let before = catalog::get();
    let shader = before.shader_constants();
    let water = serde_json::to_value(before.definition(255)).unwrap();
    let mut variant = MaterialAsset::from_definition(before.definition(255))
        .duplicate(Some(temp.path()))
        .unwrap();
    variant.id = "hot_water".into();
    variant.definition.key = "hot_water".into();
    variant.definition.name = "Новая вода".into();
    variant.definition.color = [100, 30, 210];
    variant.definition.density = 72.0;
    variant.save(temp.path()).unwrap();
    let path = temp.path().join("library/materials/hot_water.json");
    variant = read_json(&path).unwrap();
    let id = variant.definition.id;
    assert!(!before.contains(id));
    catalog::reload_library(temp.path()).unwrap();
    let after = catalog::get();
    assert!(after.palette.contains(&id));
    assert_eq!(after.material(id).density, 72.0);
    assert_eq!(catalog::behavior(id), 255);
    assert_eq!(
        catalog::phase(id),
        strata_native::engine::material::Phase::Liquid
    );
    assert_eq!(serde_json::to_value(after.definition(255)).unwrap(), water);
    assert_eq!(
        after.shader_constants(),
        shader,
        "new IDs must not recompile shaders"
    );
    assert!(!before.contains(id), "old references must remain valid");
    let mut rates = strata_native::particle_rates::ParticleRates::new(1.0 / 60.0);
    let old_floor = rates.floor(id);
    variant
        .definition
        .particle_motion
        .as_mut()
        .unwrap()
        .floor_drag = 3.25;
    variant.definition.density = 99.0;
    variant.save(temp.path()).unwrap();
    catalog::reload_library(temp.path()).unwrap();
    assert_eq!(catalog::get().material(id).density, 99.0);
    assert_eq!(after.material(id).density, 72.0);
    assert!(rates.update_dt(1.0 / 60.0));
    assert_ne!(rates.floor(id).to_bits(), old_floor.to_bits());
    let revision = catalog::revision();
    std::fs::write(&path, b"invalid JSON").unwrap();
    assert!(catalog::reload_library(temp.path()).is_err());
    assert_eq!(catalog::revision(), revision);
    assert_eq!(catalog::get().material(id).density, 99.0);
}
