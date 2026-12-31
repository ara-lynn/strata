mod common;
use strata_native::{
    editor::{Asset, Editor},
    kikimora::Kind,
    save::Snapshot,
    simulation::Simulation,
};
fn roundtrip(s: &Simulation) -> Simulation {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transforms.strata");
    Snapshot::capture(s).unwrap().write(&path).unwrap();
    Snapshot::read(&path).unwrap().restore().unwrap()
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}
fn pose(s: &Simulation, id: u32, position: [f32; 2], angle: f32) {
    let (p, a) = Editor::object_pose(s, id).unwrap();
    near(p[0], position[0]);
    near(p[1], position[1]);
    near(a, angle);
}
#[test]
fn numeric_pose_is_atomic_persistent_and_rejects_invalid_input() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [170, 1100]);
    let id = e.selected.unwrap();
    let old = Editor::object_pose(&s, id).unwrap();
    e.mark_map_saved(e.map_revision());
    assert!(e.set_object_pose(&mut s, id, [177.5, 1102.25], 0.4));
    pose(&s, id, [177.5, 1102.25], 0.4);
    let revision = e.map_revision();
    assert!(e.set_object_pose(&mut s, id, [177.5, 1102.25], 0.4));
    assert!(!e.set_object_pose(&mut s, id, [f32::NAN, 10.0], 0.0));
    assert!(!e.set_object_pose(&mut s, id, [-1.0, 10.0], 0.0));
    assert!(!e.set_object_pose(&mut s, id, [10.0, 10.0], f32::INFINITY));
    assert_eq!(e.map_revision(), revision);
    e.undo(&mut s);
    pose(&s, id, old.0, old.1);
    assert!(!e.has_unsaved_changes());
    e.redo(&mut s);
    let restored = roundtrip(&s);
    pose(&restored, id, [177.5, 1102.25], 0.4);
    e.paused = false;
    assert!(!e.set_object_pose(&mut s, id, [180.0, 1100.0], 0.0));
}
#[test]
fn rooted_rotation_keeps_anchor_and_survives_regeneration_and_test_update() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    e.choose_asset(Asset::Tree);
    e.spec.physics_enabled = false; // isolate animation from ground-support rules
    e.place(&mut s, [170, 1100]);
    let id = e.selected.unwrap();
    let old = Editor::object_pose(&s, id).unwrap();
    assert!(e.set_object_pose(&mut s, id, old.0, 0.25));
    pose(&s, id, old.0, 0.25);
    near(
        s.forest
            .roots
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .base_angle,
        0.25,
    );
    e.spec.seed = e.spec.seed.wrapping_add(1);
    e.apply_object(&mut s);
    let new = e.selected.unwrap();
    pose(&s, new, old.0, 0.25);
    let mut s = roundtrip(&s);
    s.forest.sites.clear();
    s.forest.update(
        &s.world,
        &mut s.physics,
        [0.0, 900.0],
        17,
        0.0,
        &mut Vec::new(),
    );
    pose(&s, new, old.0, 0.25);
    // Old maps without the new angle retain the upright default.
    let root = &s.forest.roots[0];
    let mut json = serde_json::to_value(root).unwrap();
    json.as_object_mut().unwrap().remove("base_angle");
    let legacy: strata_native::vegetation::Root = serde_json::from_value(json).unwrap();
    assert_eq!(legacy.base_angle, 0.0);
}
#[test]
fn actor_numeric_move_moves_home_and_is_one_undo() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    let id = e.place_actor(&mut s, Kind::Raven, [170.0, 1100.0]).unwrap();
    e.mark_map_saved(e.map_revision());
    assert!(e.move_actor_to(&mut s, id, [210.0, 1120.0]));
    let actor = s.enemies.entities.iter().find(|a| a.id == id).unwrap();
    assert_eq!(actor.position, [210.0, 1120.0]);
    assert_eq!(actor.home, actor.position);
    let rev = e.map_revision();
    assert!(e.move_actor_to(&mut s, id, [210.0, 1120.0]));
    assert!(!e.move_actor_to(&mut s, id, [0.0, -1.0]));
    assert_eq!(rev, e.map_revision());
    e.undo(&mut s);
    let actor = s.enemies.entities.iter().find(|a| a.id == id).unwrap();
    assert_eq!(actor.position, [170.0, 1100.0]);
    assert_eq!(actor.home, actor.position);
    assert!(!e.has_unsaved_changes());
    e.redo(&mut s);
    let restored = roundtrip(&s);
    assert_eq!(
        restored
            .enemies
            .entities
            .iter()
            .find(|a| a.id == id)
            .unwrap()
            .home,
        [210.0, 1120.0]
    );
}

#[test]
fn rotation_gesture_has_no_per_preview_history_and_commits_once() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [170, 1100]);
    let id = e.selected.unwrap();
    let (pivot, angle) = Editor::object_pose(&s, id).unwrap();
    let revision = e.map_revision();
    e.mark_map_saved(revision);
    assert!(e.begin_object_move(&mut s, id, pivot));
    for step in 1..=100 {
        assert!(e.preview_move(&mut s, pivot, angle + step as f32 * 0.005));
        assert_eq!(e.map_revision(), revision);
    }
    assert!(e.has_unsaved_changes());
    e.end(&mut s);
    pose(&s, id, pivot, angle + 0.5);
    e.undo(&mut s);
    pose(&s, id, pivot, angle);
    assert!(!e.has_unsaved_changes());
    e.redo(&mut s);
    pose(&s, id, pivot, angle + 0.5);
}
#[test]
fn cancel_gesture_restores_pose_root_and_previous_history() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    e.choose_asset(Asset::Tree);
    e.place(&mut s, [170, 1100]);
    let id = e.selected.unwrap();
    let old = Editor::object_pose(&s, id).unwrap();
    let revision = e.map_revision();
    e.mark_map_saved(revision);
    assert!(e.begin_object_move(&mut s, id, old.0));
    assert!(e.preview_move(&mut s, [180.0, 1110.0], 0.3));
    assert!(e.cancel_move(&mut s));
    pose(&s, id, old.0, old.1);
    near(
        s.forest
            .roots
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .base_angle,
        0.0,
    );
    assert_eq!(e.map_revision(), revision);
    assert!(!e.has_unsaved_changes());
    assert!(!e.dragging);
    e.undo(&mut s); // previous command was placement, never a cancelled gesture
    assert!(!s.physics.props.iter().any(|p| p.id == id));
}
#[test]
fn actor_gesture_cancel_and_invalid_preview_preserve_home() {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    let id = e.place_actor(&mut s, Kind::Raven, [170.0, 1100.0]).unwrap();
    let revision = e.map_revision();
    e.mark_map_saved(revision);
    assert!(e.begin_actor_move(&mut s, id, [170.0, 1100.0]));
    assert!(!e.preview_move(&mut s, [f32::NAN, 1100.0], 0.0));
    assert!(!e.preview_move(&mut s, [170.0, 1100.0], f32::INFINITY));
    assert!(e.preview_move(&mut s, [210.0, 1120.0], 0.0));
    assert!(e.has_unsaved_changes());
    assert!(e.cancel_move(&mut s));
    let actor = s.enemies.entities.iter().find(|a| a.id == id).unwrap();
    assert_eq!(actor.position, [170.0, 1100.0]);
    assert_eq!(actor.home, actor.position);
    assert_eq!(e.map_revision(), revision);
    assert!(!e.has_unsaved_changes());
    assert!(!e.preview_move(&mut s, [210.0, 1120.0], 0.0));
}
