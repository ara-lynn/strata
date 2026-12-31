mod common;
use strata_native::{
    editor::{Asset, Editor, EntityId},
    kikimora::Kind,
    save::Snapshot,
    simulation::Simulation,
};
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.002, "{a} != {b}");
}
fn fixture() -> (Simulation, Editor, u32, u32, u32) {
    let mut s = common::legacy_scene();
    let mut e = Editor::default();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [170, 1100]);
    let a = e.selected.unwrap();
    e.choose_asset(Asset::Tree);
    e.place(&mut s, [250, 1100]);
    let b = e.selected.unwrap();
    let c = e.place_actor(&mut s, Kind::Raven, [300.0, 1080.0]).unwrap();
    (s, e, a, b, c)
}
#[test]
fn mixed_group_moves_roots_home_and_roundtrips_with_one_undo() {
    let (mut s, mut e, a, b, c) = fixture();
    let ids = [EntityId::Prop(a), EntityId::Prop(b), EntityId::Actor(c)];
    let pa = Editor::object_pose(&s, a).unwrap();
    let pb = Editor::object_pose(&s, b).unwrap();
    let rev = e.map_revision();
    e.mark_map_saved(rev);
    assert!(e.begin_group_move(&mut s, &ids));
    for x in 1..=100 {
        assert!(e.preview_group_move(&mut s, [x as f32, 16.0]));
        assert_eq!(e.map_revision(), rev);
    }
    assert!(e.has_unsaved_changes());
    e.end(&mut s);
    near(Editor::object_pose(&s, a).unwrap().0[0], pa.0[0] + 100.0);
    near(Editor::object_pose(&s, b).unwrap().0[0], pb.0[0] + 100.0);
    let bird = s.enemies.entities.iter().find(|p| p.id == c).unwrap();
    assert_eq!(bird.position, [400.0, 1096.0]);
    assert_eq!(bird.position, bird.home);
    e.undo(&mut s);
    assert_eq!(e.map_revision(), rev);
    assert!(!e.has_unsaved_changes());
    assert_eq!(Editor::object_pose(&s, a).unwrap(), pa);
    assert_eq!(Editor::object_pose(&s, b).unwrap(), pb);
    assert_eq!(
        s.enemies.entities.iter().find(|p| p.id == c).unwrap().home,
        [300.0, 1080.0]
    );
    e.redo(&mut s);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("group.strata");
    Snapshot::capture(&s).unwrap().write(&path).unwrap();
    let restored = Snapshot::read(&path).unwrap().restore().unwrap();
    near(
        Editor::object_pose(&restored, b).unwrap().0[0],
        pb.0[0] + 100.0,
    );
    assert_eq!(
        restored
            .enemies
            .entities
            .iter()
            .find(|p| p.id == c)
            .unwrap()
            .home,
        [400.0, 1096.0]
    );
}
#[test]
fn group_cancel_preserves_history_and_rejects_invalid_members() {
    let (mut s, mut e, a, b, c) = fixture();
    let rev = e.map_revision();
    e.mark_map_saved(rev);
    let ids = [EntityId::Prop(a), EntityId::Prop(b), EntityId::Actor(c)];
    let old = Editor::object_pose(&s, b).unwrap();
    assert!(!e.begin_group_move(&mut s, &[EntityId::Prop(a), EntityId::Prop(a)]));
    assert!(!e.begin_group_move(&mut s, &[EntityId::Prop(a), EntityId::Actor(u32::MAX)]));
    assert!(e.begin_group_move(&mut s, &ids));
    assert!(!e.preview_group_move(&mut s, [f32::NAN, 0.0]));
    assert!(e.preview_group_move(&mut s, [24.0, -16.0]));
    assert!(e.cancel_move(&mut s));
    assert_eq!(Editor::object_pose(&s, b).unwrap(), old);
    assert_eq!(
        s.enemies.entities.iter().find(|p| p.id == c).unwrap().home,
        [300.0, 1080.0]
    );
    assert_eq!(e.map_revision(), rev);
    assert!(!e.has_unsaved_changes());
    e.undo(&mut s);
    assert!(!s.enemies.entities.iter().any(|p| p.id == c)); // previous placement
}
#[test]
fn world_boundary_clamps_common_delta_without_compressing_group() {
    let (mut s, mut e, a, b, _) = fixture();
    assert!(e.set_object_pose(&mut s, a, [0.0, 1100.0], 0.0));
    let edge = strata_native::terrain::WIDTH as f32 - 0.5;
    assert!(e.set_object_pose(&mut s, b, [edge, 1100.0], 0.0));
    assert!(e.begin_group_move(&mut s, &[EntityId::Prop(a), EntityId::Prop(b)]));
    assert!(e.preview_group_move(&mut s, [100.0, -5000.0]));
    let p = Editor::object_pose(&s, a).unwrap().0;
    let q = Editor::object_pose(&s, b).unwrap().0;
    near(q[0] - p[0], edge);
    near(p[1], 0.0);
    near(q[1], 0.0);
    assert!(q[0] < strata_native::terrain::WIDTH as f32);
    e.cancel_move(&mut s);
}
#[test]
fn missing_member_undo_is_atomic_and_can_be_retried() {
    let (mut s, mut e, a, b, _) = fixture();
    let ids = [EntityId::Prop(a), EntityId::Prop(b)];
    let old = Editor::object_pose(&s, a).unwrap();
    assert!(e.begin_group_move(&mut s, &ids));
    assert!(e.preview_group_move(&mut s, [16.0, 0.0]));
    e.end(&mut s);
    let moved = Editor::object_pose(&s, a).unwrap();
    let saved = s.physics.saved_prop(b).unwrap();
    let rev = e.map_revision();
    s.physics.delete_prop(b);
    e.undo(&mut s);
    assert_eq!(e.map_revision(), rev);
    assert_eq!(Editor::object_pose(&s, a).unwrap(), moved);
    assert!(e.can_undo());
    s.physics.restore_prop(saved).unwrap();
    e.undo(&mut s);
    assert_eq!(Editor::object_pose(&s, a).unwrap(), old);
}

#[test]
fn group_history_preserves_geometry_buffers_and_restores_sleep() {
    let (mut s, mut e, a, b, _) = fixture();
    let h = s.physics.props.iter().find(|p| p.id == a).unwrap().handle;
    s.physics.scene.bodies[h].sleep();
    let pixels = s
        .physics
        .props
        .iter()
        .find(|p| p.id == b)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .cells
        .as_ptr();
    let ids = [EntityId::Prop(a), EntityId::Prop(b)];
    assert!(e.begin_group_move(&mut s, &ids));
    assert!(e.preview_group_move(&mut s, [24.0, 8.0]));
    e.end(&mut s);
    e.undo(&mut s);
    assert_eq!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == b)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .cells
            .as_ptr(),
        pixels
    );
    assert!(s.physics.scene.bodies[h].is_sleeping());
    e.redo(&mut s);
    assert_eq!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == b)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .cells
            .as_ptr(),
        pixels
    );
    assert!(e.begin_group_move(&mut s, &ids));
    assert!(e.preview_group_move(&mut s, [8.0, 0.0]));
    assert!(e.cancel_move(&mut s));
    assert_eq!(
        s.physics
            .props
            .iter()
            .find(|p| p.id == b)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .cells
            .as_ptr(),
        pixels
    );
}
