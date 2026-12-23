use rapier2d::prelude::*;
use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, PX, Physics},
    world::World,
};
const DT: f32 = 1.0 / 60.0;
fn scene() -> (Physics, World) {
    let mut p = Physics::new(100.0, 100.0);
    p.scene.bodies[p.player].set_enabled(false);
    p.scene.integration_parameters.dt = DT;
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            w.chunks.insert((cx, cy), w.terrain.generate(cx, cy));
        }
    }
    (p, w)
}
fn tick(p: &mut Physics, w: &World, player: [f32; 2], down: bool) {
    p.update_drag(player, down, w, DT);
    p.scene.step();
}
#[test]
fn only_nearby_objects_can_be_picked_up_and_holding_g_does_not_auto_pick() {
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 160.0, 110.0).unwrap();
    p.update_drag([100.0, 100.0], true, &w, DT);
    assert!(p.grab_info().is_none());
    p.update_drag([142.0, 100.0], true, &w, DT);
    assert!(p.grab_info().is_none());
    p.update_drag([142.0, 100.0], false, &w, DT);
    p.update_drag([142.0, 100.0], true, &w, DT);
    assert_eq!(p.grab_info().unwrap().0, id);
}
#[test]
fn pickup_chooses_nearest_solid_not_a_farther_object_or_a_standing_tree() {
    let (mut p, w) = scene();
    let v = (80..130)
        .flat_map(|y| (105..110).map(move |x| Voxel { x, y, mat: 8 }))
        .collect::<Vec<_>>();
    p.make_tree(Raster::from_full_voxels(&v).unwrap(), [107.0, 129.0], true)
        .unwrap();
    let near = p.spawn(BodyKind::Rock, 113.0, 110.0).unwrap();
    p.spawn(BodyKind::Crate, 122.0, 110.0).unwrap();
    p.update_drag([100.0, 100.0], true, &w, DT);
    assert_eq!(p.grab_info().unwrap().0, near);
}
#[test]
fn g_toggles_overhead_carry_that_follows_the_player_and_release_restores_gravity() {
    for kind in [BodyKind::Crate, BodyKind::Rock, BodyKind::Beam] {
        let (mut p, w) = scene();
        p.spawn(kind, 122.0, 110.0).unwrap();
        let h = p.props[0].handle;
        let count = p.scene.bodies.len();
        tick(&mut p, &w, [100.0, 100.0], true);
        for _ in 0..120 {
            tick(&mut p, &w, [100.0, 100.0], false);
        }
        let pos = p.scene.bodies[h].translation() * PX;
        assert!(
            (pos.x - 100.0).abs() < 2.0
                && pos.y + kind.size()[0].hypot(kind.size()[1]) * 0.5 < 98.0,
            "{kind:?}: {pos:?}"
        );
        for i in 0..90 {
            tick(&mut p, &w, [100.0 + i as f32 * 0.75, 100.0], false);
        }
        let pos = p.scene.bodies[h].translation() * PX;
        assert!(
            (pos.x - 166.75).abs() < 4.0,
            "carry did not follow player: {pos:?}"
        );
        assert_eq!(p.scene.bodies.len(), count + 1);
        tick(&mut p, &w, [166.75, 100.0], true);
        assert!(p.grab_info().is_none());
        assert_eq!(p.scene.bodies.len(), count);
        assert!(p.scene.impulse_joints.is_empty());
        for _ in 0..20 {
            p.scene.step();
        }
        assert!(p.scene.bodies[h].translation().y * PX > pos.y + 30.0);
    }
}
#[test]
fn pickup_cannot_reach_through_a_wall_and_carried_objects_keep_collisions() {
    let (mut p, mut w) = scene();
    p.spawn(BodyKind::Crate, 120.0, 110.0).unwrap();
    for y in 70..140 {
        w.set(108, y, 2);
    }
    p.update_drag([100.0, 100.0], true, &w, DT);
    assert!(p.grab_info().is_none());
    let (mut p, w) = scene();
    p.spawn(BodyKind::Crate, 122.0, 110.0).unwrap();
    let h = p.props[0].handle;
    p.scene.insert(
        RigidBodyBuilder::fixed().translation(Vector::new(100.0 / PX, 70.0 / PX)),
        ColliderBuilder::cuboid(80.0 / PX, 3.0 / PX),
    );
    tick(&mut p, &w, [100.0, 100.0], true);
    for _ in 0..120 {
        tick(&mut p, &w, [100.0, 100.0], false);
    }
    assert!(p.scene.bodies[h].translation().y * PX > 79.0);
}
#[test]
fn destroyed_or_replaced_carried_objects_release_without_regrabbing_or_leaking() {
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 120.0, 110.0).unwrap();
    p.update_drag([100.0, 100.0], true, &w, DT);
    assert!(p.grab_info().is_some());
    let old = p.props[0].handle;
    p.damage_wood(id, 120.0, 110.0, 3.0);
    assert!(p.props.iter().any(|p| p.id == id && p.handle != old));
    p.update_drag([100.0, 100.0], true, &w, DT);
    assert!(p.grab_info().is_none());
    assert!(p.scene.impulse_joints.is_empty());
    assert_eq!(p.scene.bodies.len(), p.props.len() + 1);
}
