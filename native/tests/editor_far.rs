use strata_native::{
    editor::{Asset, Editor},
    engine::profile_brush::{self, Operation},
    far_plan::{self, FarPlan},
    save::Snapshot,
    simulation::Simulation,
};
fn fixture() -> (Simulation, Editor) {
    let mut s = Simulation::new(137);
    s.map_metadata.far_plan.ensure(&s.world.terrain);
    (s, Editor::default())
}
#[test]
fn parallax_pointer_uses_floored_plane_camera_not_scaled_pointer() {
    for camera in [[0.0, 0.0], [17.8, 31.9], [400.25, 1250.75], [-0.3, -1.2]] {
        let near = strata_native::camera::origin(camera);
        let far = far_plan::camera_origin(camera);
        assert_eq!(far, near.map(|v| (v * far_plan::PARALLAX).floor()));
        let screen = [143.25, 119.5];
        let map = [near[0] + screen[0], near[1] + screen[1]];
        let q = far_plan::map_to_plane(map, camera);
        assert!((q[0] - far[0] - screen[0]).abs() < 0.001);
        assert!((q[1] - far[1] - screen[1]).abs() < 0.001);
    }
}
#[test]
fn profile_brush_is_local_sorted_bounded_and_smooths_peaks() {
    let mut points = vec![[0, 100], [8, 160], [16, 100], [24, 100], [32, 100]];
    assert!(profile_brush::apply(
        &mut points,
        [8, 80],
        16,
        4,
        Operation::Set,
        200
    ));
    assert_eq!(points[1], [8, 80]);
    assert_eq!(points[4], [32, 100]);
    let old = points.clone();
    profile_brush::apply(&mut points, [8, 0], 8, 4, Operation::Raise, 200);
    assert_eq!(points[1][1], old[1][1] - 4);
    profile_brush::apply(&mut points, [8, 0], 8, 4, Operation::Lower, 200);
    assert_eq!(points[1][1], old[1][1]);
    points[1][1] = 160;
    profile_brush::apply(&mut points, [8, 0], 8, 4, Operation::Smooth, 200);
    assert!(points[1][1] < 160);
    assert!(points.windows(2).all(|w| w[0][0] < w[1][0]));
}
#[test]
fn far_gesture_is_one_persistent_undo_and_never_touches_gameplay() {
    let (mut s, mut e) = fixture();
    let old = s.map_metadata.far_plan.clone();
    let count = s.physics.props.len();
    let chunks = s.world.chunks.len();
    e.mark_map_saved(e.map_revision());
    let revision = e.map_revision();
    assert!(e.begin_far_edit(&mut s));
    for _ in 0..100 {
        s.map_metadata.far_plan.objects[0].position[0] += 1;
        e.far_changed();
        assert_eq!(s.map_metadata.far_plan.revision, old.revision);
        assert_eq!(e.map_revision(), revision);
    }
    assert!(e.has_unsaved_changes());
    e.end(&mut s);
    let changed = s.map_metadata.far_plan.clone();
    assert_ne!(changed.revision, old.revision);
    e.undo(&mut s);
    let mut expected = old.clone();
    expected.revision = s.map_metadata.far_plan.revision;
    assert!(expected == s.map_metadata.far_plan);
    assert!(!e.has_unsaved_changes());
    let undo_revision = s.map_metadata.far_plan.revision;
    e.redo(&mut s);
    assert!(s.map_metadata.far_plan.revision > undo_revision);
    assert!(s.map_metadata.far_plan.objects == changed.objects);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("far.strata");
    Snapshot::capture(&s).unwrap().write(&path).unwrap();
    let loaded = Snapshot::read(&path).unwrap().restore().unwrap();
    assert!(loaded.map_metadata.far_plan == s.map_metadata.far_plan);
    assert_eq!(count, s.physics.props.len());
    assert_eq!(chunks, s.world.chunks.len());
}
#[test]
fn cancel_and_noop_preserve_old_history_and_manual_empty_plan() {
    let (mut s, mut e) = fixture();
    e.choose_asset(Asset::Crate);
    e.place(&mut s, [170, 1100]);
    let id = e.selected.unwrap();
    let old = s.map_metadata.far_plan.clone();
    let rev = e.map_revision();
    e.mark_map_saved(rev);
    assert!(e.begin_far_edit(&mut s));
    s.map_metadata.far_plan.objects.clear();
    e.far_changed();
    assert!(e.cancel_move(&mut s));
    assert!(old == s.map_metadata.far_plan);
    assert!(!e.has_unsaved_changes());
    assert!(e.begin_far_edit(&mut s));
    e.end(&mut s);
    assert_eq!(e.map_revision(), rev);
    assert_eq!(s.map_metadata.far_plan.revision, old.revision);
    e.undo(&mut s);
    assert!(!s.physics.props.iter().any(|p| p.id == id));
    e.waiting = true;
    assert!(!e.begin_far_edit(&mut s));
    e.waiting = false;
    e.paused = false;
    assert!(!e.begin_far_edit(&mut s));
    let mut empty = FarPlan {
        generated: true,
        ground: Some(Default::default()),
        ..Default::default()
    };
    empty.ensure(&s.world.terrain);
    assert!(empty.objects.is_empty());
    assert!(empty.ground.unwrap().points.is_empty());
}
