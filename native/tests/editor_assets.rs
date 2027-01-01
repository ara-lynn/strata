mod common;
use std::path::Path;
use strata_native::{
    catalog,
    editor::Editor,
    editor_assets::{MaterialAsset, ObjectAsset, read_json},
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
fn materials_own_their_values_and_saving_a_preset_does_not_change_a_copy() {
    let dir = project();
    let path = dir.path().join("catalog/materials.json");
    let before = std::fs::read(&path).unwrap();
    let preset = MaterialAsset::from_definition(catalog::get().definition(2));
    let mut copy = preset.duplicate(Some(dir.path())).unwrap();
    copy.definition.color = [50, 80, 190];
    copy.save(dir.path()).unwrap();
    let copy_id = copy.definition.id;
    let mut edited = preset.clone();
    edited.definition.density = 162.0;
    edited.save(dir.path()).unwrap();
    let loaded = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
    assert_eq!(loaded.material(2).density, 162.0);
    assert_eq!(loaded.material(copy_id).density, preset.definition.density);
    assert_eq!(
        std::fs::read(path).unwrap(),
        before,
        "all edits use the same standalone resource path"
    );
    let file = dir
        .path()
        .join(format!("library/materials/{}.json", edited.id));
    let saved = std::fs::read(&file).unwrap();
    edited.definition.friction = 99.0;
    assert!(edited.save(dir.path()).is_err());
    assert_eq!(std::fs::read(file).unwrap(), saved);
}
#[test]
fn water_and_fire_are_regular_independent_material_resources() {
    let dir = project();
    for source in [255, 22] {
        let preset = MaterialAsset::from_definition(catalog::get().definition(source));
        let mut material = preset.duplicate(Some(dir.path())).unwrap();
        material.definition.color = [100, 40, 150];
        material.save(dir.path()).unwrap();
        let loaded = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
        assert_eq!(
            loaded.definition(material.definition.id).color,
            [100, 40, 150]
        );
        assert_eq!(loaded.definition(source).color, preset.definition.color);
    }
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
fn material_ids_survive_reload_and_duplicate_id_files_are_rejected() {
    let dir = project();
    let mut ids = Vec::new();
    for source in [255, 2, 22] {
        let material = MaterialAsset::from_definition(catalog::get().definition(source))
            .duplicate(Some(dir.path()))
            .unwrap();
        let id = material.definition.id;
        assert!(!ids.contains(&id));
        ids.push(id);
        material.save(dir.path()).unwrap();
        let saved: MaterialAsset = read_json(
            &dir.path()
                .join(format!("library/materials/{}.json", material.id)),
        )
        .unwrap();
        assert_eq!(saved.definition.id, id);
        saved.save(dir.path()).unwrap();
    }
    let loaded = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
    assert_eq!(loaded.definition(ids[0]).simulation_profile, Some(255));
    assert_eq!(loaded.definition(ids[1]).simulation_profile, Some(2));
    assert_eq!(
        loaded.definition(ids[2]).phase,
        Some(strata_native::engine::material::Phase::Plasma)
    );
    let mut invalid = MaterialAsset::from_definition(loaded.definition(ids[1]));
    invalid.id = "duplicate_id".into();
    assert!(invalid.save(dir.path()).is_err());
}

#[test]
fn copies_of_copies_have_no_parent_and_legacy_ids_remain_stable() {
    let dir = project();
    let preset = MaterialAsset::from_definition(catalog::get().definition(2));
    let first = preset.duplicate(Some(dir.path())).unwrap();
    first.save(dir.path()).unwrap();
    let second = first.duplicate(Some(dir.path())).unwrap();
    second.save(dir.path()).unwrap();
    assert_ne!(second.definition.id, first.definition.id);
    assert_eq!(
        second.definition.simulation_profile,
        preset.definition.simulation_profile
    );
    assert_eq!(second.definition.density, preset.definition.density);
    let json = serde_json::to_value(&second).unwrap();
    assert!(json.get("runtime_id").is_none());
    assert!(json.get("flame").is_none());
    assert!(json["definition"].get("base").is_none());
    let path = dir.path().join("library/materials/legacy_own.json");
    std::fs::write(&path,serde_json::to_vec(&serde_json::json!({"version":1,"id":"legacy_own","runtime_id":149,"flame":false,"definition":preset.definition})).unwrap()).unwrap();
    let assets = strata_native::editor_assets::load_materials(dir.path()).unwrap();
    let legacy = assets.iter().find(|v| v.id == "legacy_own").unwrap();
    assert_eq!(legacy.definition.id, 149);
    assert_eq!(legacy.definition.key, "library_legacy_own");
    assert_eq!(legacy.definition.density, preset.definition.density);
    legacy.save(dir.path()).unwrap();
    let saved: serde_json::Value = read_json(&path).unwrap();
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["definition"]["id"], 149);
}

#[test]
fn legacy_slot_95_is_not_taken_by_the_default_fire_material() {
    let dir = project();
    let folder = dir.path().join("library/materials");
    std::fs::create_dir_all(&folder).unwrap();
    let legacy = serde_json::json!({
        "version":1, "id":"legacy95", "runtime_id":95, "flame":false,
        "definition":catalog::get().definition(2)
    });
    std::fs::write(
        folder.join("legacy95.json"),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();
    let c = catalog::Catalog::load(&dir.path().join("catalog")).unwrap();
    assert_eq!(c.definition(95).key, "library_legacy95");
    assert_eq!(c.definition(22).key, "fire");
    assert_eq!(
        catalog::phase(22),
        strata_native::engine::material::Phase::Plasma
    );
    assert_eq!(catalog::behavior(22), 254);
    assert_eq!(c.definition(95).simulation_profile, Some(2));
}
