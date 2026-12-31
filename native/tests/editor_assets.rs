mod common;
use std::path::Path;
use strata_native::{
    catalog,
    editor::Editor,
    editor_assets::{MaterialVariant, ObjectAsset, read_json},
    kikimora::Kind,
    save::Snapshot,
};
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.path().is_dir() {
            copy(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}
fn project() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata"),
        d.path(),
    );
    d
}
#[test]
fn drawing_resource_round_trips_pixels_materials_and_collision() {
    let dir = tempfile::tempdir().unwrap();
    let mut asset = ObjectAsset::default();
    asset.cells[0] = 2;
    asset.colors[0] = 0x9a8055;
    asset.resize(40, 24);
    asset.save(dir.path()).unwrap();
    let loaded: ObjectAsset =
        read_json(&dir.path().join("library/objects/new_object.json")).unwrap();
    assert_eq!(loaded.cells[0], 2);
    assert_eq!(loaded.colors[0], 0x9a8055);
    assert_eq!(loaded.raster([10, 20]).unwrap().count(), 1);
    let before = std::fs::read(dir.path().join("library/objects/new_object.json")).unwrap();
    asset.colors.clear();
    assert!(asset.save(dir.path()).is_err());
    assert_eq!(
        std::fs::read(dir.path().join("library/objects/new_object.json")).unwrap(),
        before
    );
    asset.id = "../escape".into();
    assert!(asset.save(dir.path()).is_err());
}
#[test]
fn material_variants_are_separate_until_explicit_apply_and_invalid_edits_are_atomic() {
    let dir = project();
    let path = dir.path().join("catalog/materials.json");
    let before = std::fs::read(&path).unwrap();
    let mut v = MaterialVariant {
        runtime_id: None,
        version: 1,
        id: "blue_stone".into(),
        flame: false,
        definition: catalog::get().definition(2).clone(),
    };
    v.definition.name = "Синий камень".into();
    v.definition.color = [50, 80, 190];
    v.save(dir.path()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    v.apply(dir.path()).unwrap();
    let after = std::fs::read(&path).unwrap();
    assert_ne!(after, before);
    v.definition.friction = 99.0;
    assert!(v.apply(dir.path()).is_err());
    assert_eq!(std::fs::read(path).unwrap(), after);
}
#[test]
fn custom_water_and_fire_can_be_saved_and_applied_as_separate_recipes() {
    let dir = project();
    let mut water = MaterialVariant {
        runtime_id: None,
        version: 1,
        id: "purple_water".into(),
        flame: false,
        definition: catalog::get().definition(255).clone(),
    };
    water.definition.color = [100, 40, 150];
    water.save(dir.path()).unwrap();
    water.apply(dir.path()).unwrap();
    let mut fire = MaterialVariant {
        runtime_id: None,
        version: 1,
        id: "blue_fire".into(),
        flame: true,
        definition: catalog::get().definition(8).clone(),
    };
    fire.definition.color = [40, 120, 255];
    fire.definition.glow = catalog::get().fire_glow;
    fire.save(dir.path()).unwrap();
    fire.apply(dir.path()).unwrap();
    let materials = std::fs::read_to_string(dir.path().join("catalog/materials.json")).unwrap();
    let objects = std::fs::read_to_string(dir.path().join("catalog/objects.json")).unwrap();
    let c = catalog::Catalog::parse(&materials, &objects).unwrap();
    assert_eq!(c.definition(255).color, [100, 40, 150]);
    assert_eq!(c.fire_glow.color, [40, 120, 255]);
}
#[test]
fn placing_custom_pixels_and_actors_uses_map_undo_and_save() {
    let mut sim = common::legacy_scene();
    let mut editor = Editor::default();
    let mut asset = ObjectAsset::default();
    asset.resize(8, 8);
    asset.cells.fill(2);
    asset.colors.fill(0xa17b55);
    let id = editor
        .place_raster(&mut sim, asset.raster([150, 1100]).unwrap(), true, true, 0)
        .unwrap();
    let actor = editor
        .place_actor(&mut sim, Kind::Kikimora, [170.0, 1100.0])
        .unwrap();
    editor.selected = Some(id);
    editor.spec = sim.map_metadata.objects[&id].clone();
    editor.spec.physics_enabled = false;
    editor.apply_object(&mut sim);
    assert!(sim.physics.props.iter().any(|p| {
        p.id == id
            && !p.physics_enabled
            && p.raster
                .as_ref()
                .is_some_and(|r| r.colors.iter().all(|c| *c == 0xa17b55))
    }));
    editor.undo(&mut sim);
    // Replacing art is one reversible transaction, not an irreversible delete.
    asset.colors.fill(0x4466aa);
    editor.selected = Some(id);
    assert!(editor.replace_raster(&mut sim, asset.raster([150, 1100]).unwrap(), true, true, 0));
    editor.undo(&mut sim);
    assert!(sim.physics.props.iter().any(|p| {
        p.id == id
            && p.raster
                .as_ref()
                .is_some_and(|r| r.colors.iter().any(|c| *c == 0xa17b55))
    }));
    editor.undo(&mut sim);
    assert!(!sim.enemies.entities.iter().any(|e| e.id == actor));
    editor.undo(&mut sim);
    assert!(!sim.physics.props.iter().any(|p| p.id == id));
    editor.redo(&mut sim);
    editor.redo(&mut sim);
    let restored = Snapshot::capture(&sim).unwrap().restore().unwrap();
    assert!(restored.enemies.entities.iter().any(|e| e.id == actor));
    assert!(restored.physics.props.iter().any(|p| {
        p.id == id
            && p.raster
                .as_ref()
                .is_some_and(|r| r.colors.iter().any(|c| *c == 0xa17b55))
    }));
}

#[test]
fn independent_material_ids_survive_reload_without_replacing_base_slots() {
    let dir = project();
    let path = dir.path().join("catalog/materials.json");
    let original = std::fs::read(&path).unwrap();
    let mut ids = Vec::new();
    for (name, base, flame) in [
        ("water_z", 255, false),
        ("stone_z", 2, false),
        ("fire_z", 8, true),
    ] {
        let mut v = MaterialVariant {
            runtime_id: None,
            version: 1,
            id: name.into(),
            flame,
            definition: catalog::get().definition(base).clone(),
        };
        v.definition.color = [33, 100, 220];
        v.definition.name = name.into();
        v.save(dir.path()).unwrap();
        let p = dir.path().join(format!("library/materials/{name}.json"));
        let saved: MaterialVariant = read_json(&p).unwrap();
        let id = saved.runtime_id.unwrap();
        assert!(id >= 96);
        assert!(!ids.contains(&id));
        ids.push(id);
        saved.save(dir.path()).unwrap();
        assert_eq!(
            read_json::<MaterialVariant>(&p).unwrap().runtime_id,
            Some(id)
        );
    }
    let c = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
    assert_eq!(c.definition(ids[0]).base, Some(255));
    assert_eq!(c.definition(ids[1]).base, Some(2));
    assert_eq!(
        c.definition(ids[2]).phase,
        Some(strata_native::engine::material::Phase::Plasma)
    );
    assert_eq!(
        c.definition(255).color,
        serde_json::from_slice::<catalog::MaterialFile>(&original)
            .unwrap()
            .materials
            .into_iter()
            .find(|d| d.id == 255)
            .unwrap()
            .color
    );
    assert_eq!(std::fs::read(path).unwrap(), original);
    let mut duplicate: MaterialVariant =
        read_json(&dir.path().join("library/materials/stone_z.json")).unwrap();
    duplicate.runtime_id = Some(ids[0]);
    assert!(duplicate.save(dir.path()).is_err());
    let reloaded = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
    assert_eq!(reloaded.definition(ids[1]).name, "stone_z");
}
