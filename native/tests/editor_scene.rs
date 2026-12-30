use strata_native::{
    editor::Editor, kikimora::Kind, physics::BodyKind, save::Snapshot, simulation::Simulation,
};
#[test]
fn actor_drag_is_one_undo_transaction_and_moves_home() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let id = editor
        .place_actor(&mut sim, Kind::Hare, [170.0, 1100.0])
        .unwrap();
    let revision = editor.map_revision();
    editor.mark_map_saved(revision);
    assert!(editor.begin_actor_move(&mut sim, id, [170.0, 1090.0]));
    for x in 171..=210 {
        editor.drag(&mut sim, [x as f32, 1100.0]);
    }
    assert_eq!(editor.map_revision(), revision);
    assert!(editor.has_unsaved_changes());
    editor.end(&mut sim);
    let actor = sim.enemies.entities.iter().find(|e| e.id == id).unwrap();
    assert_eq!(actor.position, [210.0, 1110.0]);
    assert_eq!(actor.home, [210.0, 1110.0]);
    assert!(editor.has_unsaved_changes());
    editor.undo(&mut sim);
    assert_eq!(
        sim.enemies
            .entities
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .position,
        [170.0, 1100.0]
    );
    assert!(!editor.has_unsaved_changes());
    editor.redo(&mut sim);
    let restored = Snapshot::capture(&sim).unwrap().restore().unwrap();
    assert_eq!(
        restored
            .enemies
            .entities
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .position,
        [210.0, 1110.0]
    );
}
#[test]
fn actor_drag_snap_and_empty_gesture_preserve_history() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    editor.snap = true;
    let id = editor
        .place_actor(&mut sim, Kind::Fox, [170.0, 1100.0])
        .unwrap();
    let revision = editor.map_revision();
    assert!(editor.begin_actor_move(&mut sim, id, [10.0, 10.0]));
    editor.end(&mut sim);
    assert_eq!(editor.map_revision(), revision);
    assert!(editor.begin_actor_move(&mut sim, id, [10.0, 10.0]));
    editor.drag(&mut sim, [21.0, 28.0]);
    editor.end(&mut sim);
    assert_eq!(
        sim.enemies
            .entities
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .position,
        [178.0, 1116.0]
    );
    editor.waiting = true;
    assert!(!editor.begin_actor_move(&mut sim, id, [0.0, 0.0]));
    editor.waiting = false;
    editor.paused = false;
    assert!(!editor.begin_actor_move(&mut sim, id, [0.0, 0.0]));
}
#[test]
fn actor_copy_delete_and_undo_keep_id_and_parameters() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let id = editor
        .place_actor(&mut sim, Kind::Leshy, [170.0, 1100.0])
        .unwrap();
    let source = sim
        .enemies
        .entities
        .iter_mut()
        .find(|e| e.id == id)
        .unwrap();
    source.facing_right = false;
    source.health = 19.0;
    let copy = editor.duplicate_actor(&mut sim, id).unwrap();
    assert_ne!(id, copy);
    let actor = sim.enemies.entities.iter().find(|e| e.id == copy).unwrap();
    assert_eq!(actor.position, [186.0, 1100.0]);
    assert_eq!(actor.home, actor.position);
    assert_eq!(actor.health, 19.0);
    assert!(!actor.facing_right);
    editor.undo(&mut sim);
    assert!(!sim.enemies.entities.iter().any(|e| e.id == copy));
    editor.redo(&mut sim);
    assert!(editor.edit_actor(&mut sim, copy, None));
    editor.undo(&mut sim);
    assert!(
        sim.enemies
            .entities
            .iter()
            .any(|e| e.id == copy && e.health == 19.0)
    );
}
#[test]
fn exact_prop_selection_resolves_overlapping_objects_without_metadata() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let a = sim
        .physics
        .spawn_custom(BodyKind::Crate, 160.0, 1100.0, [10.0, 12.0])
        .unwrap();
    let b = sim
        .physics
        .spawn_custom(BodyKind::Beam, 160.0, 1100.0, [32.0, 8.0])
        .unwrap();
    editor.select_id(&sim, Some(a));
    assert_eq!(editor.selected, Some(a));
    assert_eq!(editor.spec.width, 10);
    editor.select_id(&sim, Some(b));
    assert_eq!(editor.selected, Some(b));
    assert_eq!(editor.spec.width, 32);
    editor.select_id(&sim, Some(u32::MAX));
    assert_eq!(editor.selected, None);
}
#[test]
fn failed_actor_copy_does_not_change_history_or_population() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let id = editor
        .place_actor(&mut sim, Kind::Fox, [170.0, 1100.0])
        .unwrap();
    for _ in 1..strata_native::kikimora::MAX_ACTORS {
        sim.enemies.spawn_kind(Kind::Hare, [200.0, 1100.0]).unwrap();
    }
    let revision = editor.map_revision();
    assert_eq!(editor.duplicate_actor(&mut sim, id), None);
    assert_eq!(editor.map_revision(), revision);
    assert_eq!(
        sim.enemies.entities.len(),
        strata_native::kikimora::MAX_ACTORS
    );
}

#[test]
fn exact_object_drag_moves_only_the_chosen_overlap_and_undoes_once() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let a = sim
        .physics
        .spawn_custom(BodyKind::Crate, 160.0, 1100.0, [16.0, 16.0])
        .unwrap();
    let b = sim
        .physics
        .spawn_custom(BodyKind::Beam, 160.0, 1100.0, [16.0, 16.0])
        .unwrap();
    let pos = |s: &Simulation, id| {
        let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
        let v = s.physics.scene.bodies[p.handle].translation() * strata_native::physics::PX;
        [v.x, v.y]
    };
    let revision = editor.map_revision();
    assert!(editor.begin_object_move(&mut sim, a, [160.0, 1100.0]));
    editor.drag(&mut sim, [176.0, 1108.0]);
    editor.end(&mut sim);
    assert_eq!(pos(&sim, a), [176.0, 1108.0]);
    assert_eq!(pos(&sim, b), [160.0, 1100.0]);
    editor.undo(&mut sim);
    assert_eq!(editor.map_revision(), revision);
    assert_eq!(pos(&sim, a), [160.0, 1100.0]);
    editor.redo(&mut sim);
    assert_eq!(pos(&sim, a), [176.0, 1108.0]);
}
#[test]
fn precise_prop_hit_preserves_holes_and_handles_rotation() {
    let mut sim = Simulation::new(137);
    let mut editor = Editor::default();
    let mut raster = strata_native::fracture::Raster {
        width: 8,
        height: 8,
        origin: [100, 1100],
        cells: vec![2; 64],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    raster.cells[4 * 8 + 4] = 0;
    let id = editor
        .place_raster(&mut sim, raster, true, true, 1)
        .unwrap();
    let p = sim.physics.props.iter().find(|p| p.id == id).unwrap();
    assert_eq!(p.render_layer(), 1);
    assert!(!Editor::object_contains(&sim, p, [104.0, 1104.0]));
    assert!(Editor::object_contains(&sim, p, [101.0, 1101.0]));
    let handle = p.handle;
    sim.physics.scene.bodies[handle].set_rotation(
        rapier2d::prelude::Rotation::new(std::f32::consts::FRAC_PI_2),
        true,
    );
    let p = sim.physics.props.iter().find(|p| p.id == id).unwrap();
    assert!(Editor::object_contains(&sim, p, [107.0, 1101.0]));
    assert!(!Editor::object_contains(&sim, p, [120.0, 1101.0]));
    assert!(!Editor::object_contains(&sim, p, [f32::NAN, 1101.0]));
}
