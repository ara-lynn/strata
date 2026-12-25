use strata_native::{
    editor::{Asset, Editor, MapTool},
    physics::Physics,
    save::Snapshot,
    simulation::Simulation,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(10.0, 10.0);
    s.teleport(10.0, 10.0);
    s.camera = [0.0; 2];
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    s
}
fn count(s: &Simulation, mat: u8) -> usize {
    s.world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m == mat)
        .count()
}
#[test]
fn saved_map_revision_follows_undo_redo_and_branching() {
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    assert!(!e.has_unsaved_changes());
    e.place(&mut s, [40, 40]);
    assert!(e.has_unsaved_changes());
    let saved = e.map_revision();
    e.mark_map_saved(saved);
    assert!(!e.has_unsaved_changes());
    e.undo(&mut s);
    assert!(e.has_unsaved_changes());
    e.redo(&mut s);
    assert!(!e.has_unsaved_changes());
    e.undo(&mut s);
    e.place(&mut s, [70, 40]);
    assert_ne!(e.map_revision(), saved);
    e.clear_history();
    assert!(e.has_unsaved_changes());
}

#[test]
fn continuous_brush_crosses_chunk_seams_and_undoes_as_one_stroke() {
    let mut s = arena();
    let mut e = Editor::default();
    e.radius = 3;
    e.material = 2;
    e.begin(&mut s, [123.0, 121.0]);
    e.drag(&mut s, [138.0, 129.0]);
    e.end(&mut s);
    let n = count(&s, 2);
    assert!(n > 80);
    assert_eq!(s.world.get(127, 124), Some(2));
    assert_eq!(s.world.get(128, 124), Some(2));
    e.undo(&mut s);
    assert_eq!(count(&s, 2), 0);
    e.redo(&mut s);
    assert_eq!(count(&s, 2), n);
}
#[test]
fn rectangles_water_background_and_original_colors_survive_undo() {
    let mut s = arena();
    let mut e = Editor::default();
    e.tool = MapTool::Rectangle;
    e.material = 255;
    e.begin(&mut s, [120.0, 120.0]);
    e.drag(&mut s, [132.0, 124.0]);
    e.end(&mut s);
    assert_eq!(
        s.world
            .chunks
            .values()
            .flat_map(|c| &c.water)
            .filter(|&&v| v == 1.0)
            .count(),
        65
    );
    e.undo(&mut s);
    assert!(
        s.world
            .chunks
            .values()
            .flat_map(|c| &c.water)
            .all(|&v| v == 0.0)
    );
    e.redo(&mut s);
    e.background = true;
    e.material = 2;
    e.begin(&mut s, [120.0, 120.0]);
    e.drag(&mut s, [132.0, 124.0]);
    e.end(&mut s);
    let (key, i) = strata_native::world::World::location(128, 122);
    assert_eq!(s.world.chunks[&key].background[i], 2);
    assert_eq!(s.world.get(128, 122), Some(0));
    e.undo(&mut s);
    assert_eq!(s.world.chunks[&key].background[i], 0);
    s.world.set_colored(50, 50, 2, 0x937f68);
    e.background = false;
    e.tool = MapTool::Brush;
    e.radius = 1;
    e.material = 2;
    e.begin(&mut s, [50.0, 50.0]);
    e.end(&mut s);
    assert_eq!(s.world.color(50, 50), 0);
    e.undo(&mut s);
    assert_eq!(s.world.color(50, 50), 0x937f68);
}
#[test]
fn tree_properties_move_delete_undo_and_metadata_survive_save() {
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Tree);
    e.spec.width = 100;
    e.spec.height = 150;
    e.spec.plane = 1;
    e.place(&mut s, [120, 220]);
    let original = e.selected.unwrap();
    assert_eq!(s.forest.roots.len(), 1);
    let colors = s.physics.props[0].raster.as_ref().unwrap().colors.clone();
    e.spec.height = 190;
    e.apply_object(&mut s);
    let changed = e.selected.unwrap();
    assert_ne!(original, changed);
    assert_eq!(s.map_metadata.objects[&changed].height, 190);
    e.undo(&mut s);
    assert_eq!(e.selected, Some(original));
    assert_eq!(s.map_metadata.objects[&original].height, 150);
    assert_eq!(s.physics.props[0].raster.as_ref().unwrap().colors, colors);
    assert_eq!(s.forest.roots.len(), 1);
    e.redo(&mut s);
    assert_eq!(e.selected, Some(changed));
    e.delete_selected(&mut s);
    assert!(s.physics.props.is_empty());
    assert!(s.forest.roots.is_empty());
    e.undo(&mut s);
    assert_eq!(s.forest.roots.len(), 1);
    e.tool = MapTool::Select;
    e.begin(&mut s, [120.0, 218.0]);
    e.drag(&mut s, [136.0, 226.0]);
    e.end(&mut s);
    assert!((s.forest.roots[0].x - 136.0).abs() < 1.0);
    e.undo(&mut s);
    assert!((s.forest.roots[0].x - 120.0).abs() < 1.0);
    e.duplicate_selected(&mut s);
    assert_eq!(s.physics.props.len(), 2);
    assert_eq!(s.forest.roots.len(), 2);
    assert_eq!(
        s.physics.props[0].raster.as_ref().unwrap().colors,
        s.physics.props[1].raster.as_ref().unwrap().colors
    );
    e.undo(&mut s);
    assert_eq!(s.physics.props.len(), 1);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.map_metadata.objects[&changed].height, 190);
    assert!(restored.physics.props[0].foreground);
}
#[test]
fn selecting_non_raster_props_and_placing_rock_planes_work() {
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [60, 100]);
    e.select(&s, [60.0, 92.0]);
    assert!(e.selected.is_some());
    e.delete_selected(&mut s);
    e.choose_asset(Asset::Cliff);
    e.spec.plane = -1;
    e.place(&mut s, [170, 240]);
    let p = s.physics.props.first().unwrap();
    assert!(p.passable && !p.foreground);
    e.undo(&mut s);
    assert!(s.physics.props.is_empty());
    e.redo(&mut s);
    assert!(s.physics.props[0].passable);
}
#[test]
fn behavior_flags_survive_undo_duplication_and_save() {
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.spec.physics_enabled = false;
    e.spec.destructible = false;
    e.place(&mut s, [110, 130]);
    let id = e.selected.unwrap();
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    assert!(!p.physics_enabled && !p.destructible);
    assert!(!s.physics.scene.bodies[p.handle].is_enabled());
    assert!(!s.physics.point_actor_solid(110.0, 122.0));
    assert_eq!(s.physics.background_target(110.0, 122.0), Some(id));
    assert!(s.physics.background_hit(id, 110.0, 122.0));
    assert_eq!(
        s.physics
            .instances([0.0; 2])
            .iter()
            .find(|b| b.meta[0] == id as f32)
            .unwrap()
            .meta[3],
        1.0
    );
    s.physics.blast(110.0, 122.0, 40.0);
    assert!(s.physics.props.iter().any(|p| p.id == id));
    assert!(s.physics.damage_wood(id, 110.0, 122.0, 30.0).is_empty());
    e.duplicate_selected(&mut s);
    let duplicate = e.selected.unwrap();
    assert_ne!(duplicate, id);
    assert!(
        !s.physics
            .props
            .iter()
            .find(|p| p.id == duplicate)
            .unwrap()
            .physics_enabled
    );
    e.undo(&mut s);
    assert!(!s.physics.props.iter().any(|p| p.id == duplicate));
    e.redo(&mut s);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert!(!restored.map_metadata.objects[&id].destructible);
    assert!(
        !restored
            .physics
            .props
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .destructible
    );
    e.select(&s, [110.0, 122.0]);
    e.spec.physics_enabled = true;
    e.spec.destructible = true;
    e.apply_object(&mut s);
    let updated = e.selected.unwrap();
    assert!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == updated)
            .unwrap()
            .physics_enabled
    );
    e.undo(&mut s);
    assert!(
        !s.physics
            .props
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .physics_enabled
    );
    e.redo(&mut s);
    assert!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == updated)
            .unwrap()
            .destructible
    );
}
#[test]
fn protected_stone_and_tree_resist_damage_and_fire_but_physics_is_independent() {
    use strata_native::{
        outcrops::release_unsupported,
        physics::{BodyKind, PhysicsStep},
    };
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Boulder);
    e.spec.physics_enabled = false;
    e.spec.destructible = false;
    e.place(&mut s, [180, 180]);
    let stone = e.selected.unwrap();
    let before = s.physics.mineral_units();
    assert!(
        s.physics
            .damage_outcrop(stone, 180.0, 160.0, 80.0)
            .is_empty()
    );
    release_unsupported(&s.world, &mut s.physics, [0.0; 2]);
    assert_eq!(
        s.physics.props.iter().find(|p| p.id == stone).unwrap().kind,
        BodyKind::Outcrop
    );
    assert_eq!(s.physics.mineral_units(), before);
    e.choose_asset(Asset::Tree);
    e.spec.physics_enabled = false;
    e.spec.destructible = false;
    e.place(&mut s, [90, 240]);
    let tree = e.selected.unwrap();
    let r = s
        .physics
        .props
        .iter()
        .find(|p| p.id == tree)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .clone();
    let i = r.cells.iter().position(|m| *m == 8).unwrap();
    assert_eq!(
        s.physics.burn_wood(
            tree,
            &[(i as i32 % r.width as i32, i as i32 / r.width as i32)]
        ),
        0
    );
    assert!(
        s.physics
            .wood_position(tree, (i % r.width) as i32, (i / r.width) as i32)
            .is_none()
    );
    s.physics.shed_leaves(tree, 90.0, 170.0, 100.0);
    assert_eq!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == tree)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .cells,
        r.cells
    );
    let handle = s
        .physics
        .props
        .iter()
        .find(|p| p.id == tree)
        .unwrap()
        .handle;
    let original = *s.physics.scene.bodies[handle].position();
    for tick in 0..60 {
        s.forest.update(
            &s.world,
            &mut s.physics,
            [0.0; 2],
            tick,
            30.0,
            &mut Vec::new(),
        );
        s.physics.step(
            &s.world,
            &mut s.player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    assert_eq!(*s.physics.scene.bodies[handle].position(), original);
    let old_count = s
        .physics
        .props
        .iter()
        .find(|p| p.id == stone)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .count();
    s.physics.configure_behavior(stone, false, true);
    s.physics.damage_outcrop(stone, 180.0, 160.0, 25.0);
    assert!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == stone)
            .is_none_or(|p| p.raster.as_ref().unwrap().count() < old_count)
    );
}
#[test]
fn old_maps_default_to_physical_destructible_objects() {
    let mut p = Physics::new(0.0, 0.0);
    p.spawn(strata_native::physics::BodyKind::Crate, 30.0, 30.0)
        .unwrap();
    let mut saved = serde_json::to_value(&p.saved_props()[0]).unwrap();
    saved.as_object_mut().unwrap().remove("physics_enabled");
    saved.as_object_mut().unwrap().remove("destructible");
    let old: strata_native::physics::SavedProp = serde_json::from_value(saved).unwrap();
    assert!(old.physics_enabled && old.destructible);
    let mut spec = serde_json::to_value(strata_native::editor::ObjectSpec::default()).unwrap();
    spec.as_object_mut().unwrap().remove("physics_enabled");
    spec.as_object_mut().unwrap().remove("destructible");
    let old: strata_native::editor::ObjectSpec = serde_json::from_value(spec).unwrap();
    assert!(old.physics_enabled && old.destructible);
}

#[test]
fn regional_fog_settings_undo_and_survive_save_with_legacy_defaults() {
    let mut s = arena();
    let mut e = Editor::default();
    let before = s.map_metadata.fog.clone();
    let mut edited = before.clone();
    edited.forest.color = [30, 140, 190];
    edited.caves.color = [170, 50, 40];
    edited.forest.rear = 0.55;
    edited.caves.front = 0.8;
    e.set_fog(&mut s, edited.clone());
    e.undo(&mut s);
    assert_eq!(s.map_metadata.fog, before);
    e.redo(&mut s);
    assert_eq!(s.map_metadata.fog, edited);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.map_metadata.fog, edited);
    let old: strata_native::editor::MapMetadata = serde_json::from_str("{\"objects\":{}}").unwrap();
    assert_eq!(old.fog, before);
}

#[test]
fn failed_undo_keeps_revision_dirty_flag_and_can_be_retried() {
    use strata_native::physics::{BodyKind, MAX_BODIES};
    let mut s = arena();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [40, 40]);
    let id = e.selected.unwrap();
    e.mark_map_saved(e.map_revision());
    e.delete_selected(&mut s);
    let revision = e.map_revision();
    while s.physics.props.len() < MAX_BODIES {
        s.physics.spawn(BodyKind::Crate, 100.0, 100.0).unwrap();
    }
    let n = s.physics.props.len();
    e.undo(&mut s);
    assert_eq!(e.map_revision(), revision);
    assert!(e.has_unsaved_changes());
    assert!(e.can_undo());
    assert!(!e.can_redo());
    assert_eq!(s.physics.props.len(), n);
    let release = s.physics.props.last().unwrap().id;
    s.physics.delete_prop(release);
    e.undo(&mut s);
    assert!(s.physics.props.iter().any(|p| p.id == id));
    assert!(!e.has_unsaved_changes());
    assert!(e.can_redo());
}
#[test]
fn undo_cells_is_atomic_when_one_edited_chunk_is_unloaded() {
    let mut s = arena();
    let mut e = Editor::default();
    e.radius = 3;
    e.material = 2;
    e.begin(&mut s, [127.0, 120.0]);
    e.end(&mut s);
    let revision = e.map_revision();
    let before = s.world.chunks[&(0, 0)].cells.clone();
    let missing = s.world.chunks.remove(&(1, 0)).unwrap();
    e.undo(&mut s);
    assert_eq!(s.world.chunks[&(0, 0)].cells, before);
    assert_eq!(e.map_revision(), revision);
    s.world.chunks.insert((1, 0), missing);
    e.undo(&mut s);
    assert_eq!(count(&s, 2), 0);
}
