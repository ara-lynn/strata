use strata_native::{
    catalog,
    editor_assets::{MaterialAsset, read_json},
    physics::{BodyKind, Physics},
};
#[test]
fn explicit_existing_edit_keeps_identity_variants_and_updates_active_physics() {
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
    let mut edit = MaterialAsset::from_definition(before.definition(2))
        .duplicate(Some(temp.path()))
        .unwrap();
    edit.id = "independent_stone".into();
    edit.definition.key = "independent_stone".into();
    edit.save(temp.path()).unwrap();
    let variant: MaterialAsset =
        read_json(&temp.path().join("library/materials/independent_stone.json")).unwrap();
    catalog::reload_library(temp.path()).unwrap();
    let old = catalog::get();
    let mut physics = Physics::new(200.0, 100.0);
    let id = physics.spawn(BodyKind::Rock, 200.0, 100.0).unwrap();
    let handle = physics.props.iter().find(|p| p.id == id).unwrap().handle;
    let mass = physics.scene.bodies[handle].mass();
    let pose = *physics.scene.bodies[handle].position();
    edit = MaterialAsset::from_definition(before.definition(2));
    edit.definition.density = 162.0;
    edit.definition.friction = 0.2;
    edit.definition.color = [30, 100, 220];
    edit.save_live(temp.path()).unwrap();
    assert_eq!(catalog::get().material(2).density, 162.0);
    assert_eq!(catalog::get().definition(2).key, "stone");
    assert_eq!(
        catalog::get().material(variant.definition.id).density,
        before.material(2).density
    );
    physics.refresh_material_properties(&old);
    assert!((physics.scene.bodies[handle].mass() / mass - 2.0).abs() < 0.001);
    assert_eq!(*physics.scene.bodies[handle].position(), pose);
    for h in physics.scene.bodies[handle].colliders() {
        assert_eq!(physics.scene.colliders[*h].friction(), 0.2);
    }
    let loaded = catalog::Catalog::load(&temp.path().join("catalog")).unwrap();
    assert_eq!(loaded.material(2).density, 162.0);
    let path = temp.path().join("library/materials/stone.json");
    let bytes = std::fs::read(&path).unwrap();
    let revision = catalog::revision();
    edit.definition.phase = Some(strata_native::engine::material::Phase::Liquid);
    assert!(edit.save_live(temp.path()).is_err());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert_eq!(catalog::revision(), revision);
}
