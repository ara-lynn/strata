use rapier2d::prelude::*;
use strata_native::{
    gravity_gun::Settings,
    physics::{BodyKind, PX, Physics},
    world::World,
};
const DT: f32 = 1.0 / 60.0;
fn scene() -> (Physics, World) {
    let mut p = Physics::new(100.0, 100.0);
    p.scene.bodies[p.player].set_enabled(false);
    p.scene.integration_parameters.dt = DT;
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((x, y), c);
        }
    }
    (p, w)
}
fn update(p: &mut Physics, w: &World, aim: [f32; 2], down: bool) {
    p.update_gravity_gun([100.0, 108.0], aim, true, down, w, DT);
}
fn step(p: &mut Physics) {
    for (_, b) in p.scene.bodies.iter_mut() {
        b.reset_forces(false);
        b.reset_torques(false);
    }
    p.apply_gravity_gun_force();
    p.scene.step();
}
#[test]
fn aimed_object_is_attracted_held_and_thrown_only_on_release() {
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 230.0, 108.0).unwrap();
    let h = p.props[0].handle;
    let joints = p.scene.impulse_joints.len();
    update(&mut p, &w, [230.0, 108.0], true);
    assert_eq!(p.gravity_gun_info().unwrap().0, id);
    step(&mut p);
    assert!(p.scene.bodies[h].linvel().x < 0.0);
    for _ in 0..180 {
        update(&mut p, &w, [230.0, 108.0], true);
        step(&mut p);
    }
    let q = p.gravity_gun_info().unwrap().1;
    let target = 100.0 + Settings::default().hold_distance + 16.0_f32.hypot(16.0) * 0.5;
    assert!((q[0] - target).abs() < 2.0, "{q:?}");
    assert!((q[1] - 108.0).abs() < 2.0, "{q:?}");
    assert!(p.scene.bodies[h].linvel().length() * PX < 2.0);
    update(&mut p, &w, [230.0, 108.0], false);
    assert!(p.gravity_gun_info().is_none());
    assert_eq!(p.scene.impulse_joints.len(), joints);
    assert!(
        (p.scene.bodies[h].linvel().x * PX
            - strata_native::game_data::live().gravity_gun.throw_speed)
            .abs()
            < 0.01
    );
    let v = p.scene.bodies[h].linvel();
    update(&mut p, &w, [0.0, 108.0], false);
    assert_eq!(p.scene.bodies[h].linvel(), v);
}
#[test]
fn picking_obeys_aim_distance_world_walls_and_nearest_blocker() {
    let (mut p, mut w) = scene();
    p.spawn(BodyKind::Crate, 190.0, 108.0).unwrap();
    update(&mut p, &w, [190.0, 145.0], true);
    assert!(p.gravity_gun_info().is_none());
    update(&mut p, &w, [190.0, 108.0], false);
    for y in 90..125 {
        w.set(145, y, 2);
    }
    update(&mut p, &w, [190.0, 108.0], true);
    assert!(p.gravity_gun_info().is_none());
    let (mut p, w) = scene();
    p.spawn(BodyKind::Crate, 310.0, 108.0).unwrap();
    update(&mut p, &w, [310.0, 108.0], true);
    assert!(p.gravity_gun_info().is_none());
    let (mut p, w) = scene();
    let near = p.spawn(BodyKind::Rock, 155.0, 108.0).unwrap();
    p.spawn(BodyKind::Crate, 210.0, 108.0).unwrap();
    update(&mut p, &w, [210.0, 108.0], true);
    assert_eq!(p.gravity_gun_info().unwrap().0, near);
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 145.0, 108.0).unwrap();
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
    p.spawn(BodyKind::Crate, 190.0, 108.0).unwrap();
    update(&mut p, &w, [190.0, 108.0], true);
    assert!(p.gravity_gun_info().is_none());
}
#[test]
fn held_body_keeps_world_collisions_and_cannot_cross_a_new_wall() {
    let (mut p, mut w) = scene();
    p.spawn(BodyKind::Crate, 215.0, 108.0).unwrap();
    let h = p.props[0].handle;
    update(&mut p, &w, [215.0, 108.0], true);
    p.scene.insert(
        RigidBodyBuilder::fixed().translation(Vector::new(175.0 / PX, 108.0 / PX)),
        ColliderBuilder::cuboid(2.0 / PX, 50.0 / PX),
    );
    for _ in 0..100 {
        update(&mut p, &w, [215.0, 108.0], true);
        step(&mut p);
    }
    assert!(p.scene.bodies[h].translation().x * PX > 182.0);
    for y in 85..130 {
        w.set(150, y, 2);
    }
    update(&mut p, &w, [215.0, 108.0], true);
    assert!(p.gravity_gun_info().is_none());
    assert!(p.scene.impulse_joints.is_empty());
}
#[test]
fn release_aims_down_switching_cancels_and_destroying_does_not_leak() {
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 160.0, 108.0).unwrap();
    let h = p.props[0].handle;
    update(&mut p, &w, [160.0, 108.0], true);
    update(&mut p, &w, [100.0, 230.0], false);
    assert!(p.scene.bodies[h].linvel().y * PX > 350.0);
    assert!(p.scene.bodies[h].linvel().x.abs() < 0.001);
    update(&mut p, &w, [160.0, 108.0], true);
    let v = p.scene.bodies[h].linvel();
    p.update_gravity_gun([100.0, 108.0], [160.0, 108.0], false, true, &w, DT);
    assert!(p.gravity_gun_info().is_none());
    assert_eq!(p.scene.bodies[h].linvel(), v);
    update(&mut p, &w, [160.0, 108.0], true);
    assert!(p.gravity_gun_info().is_some());
    p.delete_prop(id);
    update(&mut p, &w, [160.0, 108.0], true);
    assert!(p.gravity_gun_info().is_none());
    assert!(p.scene.impulse_joints.is_empty());
    assert_eq!(p.scene.bodies.len(), 1);
}
#[test]
fn pause_and_invalid_input_never_throw_or_create_non_finite_motion() {
    let (mut p, w) = scene();
    p.spawn(BodyKind::Crate, 160.0, 108.0).unwrap();
    let h = p.props[0].handle;
    update(&mut p, &w, [160.0, 108.0], true);
    let v = p.scene.bodies[h].linvel();
    p.update_gravity_gun([100.0, 108.0], [160.0, 108.0], true, false, &w, 0.0);
    assert!(p.gravity_gun_info().is_some());
    assert_eq!(v, p.scene.bodies[h].linvel());
    update(&mut p, &w, [f32::NAN, 0.0], false);
    assert!(p.gravity_gun_info().is_none());
    assert_eq!(v, p.scene.bodies[h].linvel());
}
#[test]
fn model_limits_acceleration_and_settings_reject_unbounded_recipes() {
    let a = strata_native::engine::tractor::acceleration(
        [1000.0, -1000.0],
        [0.0, 0.0],
        55.0,
        15.0,
        3800.0,
    );
    assert!((a[0].hypot(a[1]) - 3800.0).abs() < 0.01);
    assert!(Settings::default().valid());
    for key in [
        "range",
        "max_mass",
        "throw_speed",
        "damping",
        "break_distance",
    ] {
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        v[key] = (-1.0).into();
        assert!(!serde_json::from_value::<Settings>(v).unwrap().valid());
    }
}

#[test]
fn crates_stones_beams_wood_and_raster_fragments_are_all_grabbable() {
    use strata_native::fracture::{Raster, Voxel};
    for kind in [
        BodyKind::Crate,
        BodyKind::Rock,
        BodyKind::Beam,
        BodyKind::WoodFragment,
    ] {
        let (mut p, w) = scene();
        let id = p.spawn(kind, 175.0, 108.0).unwrap();
        update(&mut p, &w, [175.0, 108.0], true);
        assert_eq!(p.gravity_gun_info().map(|g| g.0), Some(id), "{kind:?}");
        update(&mut p, &w, [210.0, 108.0], false);
    }
    for mat in [2, 8] {
        let (mut p, w) = scene();
        let voxels: Vec<_> = (100..116)
            .flat_map(|y| (160..180).map(move |x| Voxel { x, y, mat }))
            .collect();
        let id = p
            .spawn_raster(Raster::from_full_voxels(&voxels).unwrap())
            .unwrap();
        update(&mut p, &w, [170.0, 108.0], true);
        assert_eq!(p.gravity_gun_info().map(|g| g.0), Some(id), "raster {mat}");
    }
}
#[test]
fn simulation_input_drives_the_tool_without_spawning_projectiles() {
    use strata_native::{
        simulation::{Input, Simulation},
        weapons::Weapon,
    };
    let (p, w) = scene();
    let mut s = Simulation::new(137);
    s.physics = p;
    s.world = w;
    s.player.x = 100.0;
    s.player.y = 100.0;
    s.camera = [0.0, 0.0];
    s.free_camera = false;
    s.weather.enabled = false;
    s.weapon = Weapon::GravityGun;
    let id = s.physics.spawn(BodyKind::Crate, 175.0, 108.0).unwrap();
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [175.0, 108.0],
        DT,
    );
    assert_eq!(s.physics.gravity_gun_info().map(|g| g.0), Some(id));
    assert!(s.shots.is_empty());
    s.step(&Input::default(), [230.0, 108.0], DT);
    assert!(s.physics.gravity_gun_info().is_none());
    let b = &s.physics.scene.bodies[s.physics.props.iter().find(|p| p.id == id).unwrap().handle];
    assert!(b.linvel().x * PX > 300.0);
}

#[test]
fn integrated_hold_and_cancel_restore_normal_free_fall() {
    use strata_native::{physics::PhysicsStep, simulation::Player};
    let (mut p, w) = scene();
    let id = p.spawn(BodyKind::Crate, 210.0, 108.0).unwrap();
    let h = p.props[0].handle;
    let mut player = Player {
        x: 100.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    p.scene.bodies[p.player].set_enabled(true);
    // Keep the character fixed while the full Physics::step handles the prop.
    p.scene.bodies[p.player].set_body_type(RigidBodyType::Fixed, true);
    for tick in 1..=240 {
        update(&mut p, &w, [210.0, 108.0], true);
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: DT,
            },
        );
    }
    let pos = p.gravity_gun_info().unwrap().1;
    eprintln!(
        "integrated hold {pos:?}, velocity {:?}, force {:?}",
        p.scene.bodies[h].linvel() * PX,
        p.scene.bodies[h].user_force()
    );
    assert!((pos[1] - 108.0).abs() < 2.0);
    p.update_gravity_gun([100.0, 108.0], [210.0, 108.0], false, false, &w, DT);
    for tick in 241..=252 {
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: DT,
            },
        );
    }
    eprintln!("drop vy {}", p.scene.bodies[h].linvel().y * PX);
    assert!(
        p.scene.bodies[h].linvel().y * PX > 220.0,
        "gravity was not restored"
    );
    assert_eq!(p.scene.bodies[h].gravity_scale(), 1.0);
    assert_eq!(p.scene.bodies[h].user_force(), Vector::ZERO);
    assert!(p.props.iter().any(|p| p.id == id));
    let q = p.scene.bodies[h].center_of_mass() * PX;
    p.update_gravity_gun([100.0, 108.0], [q.x, q.y], true, true, &w, DT);
    for tick in 253..=373 {
        update(&mut p, &w, [210.0, 108.0], true);
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: DT,
            },
        );
    }
    let before = p.scene.bodies[h].center_of_mass() * PX;
    update(&mut p, &w, [210.0, 108.0], false);
    for tick in 374..=385 {
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: DT,
            },
        );
    }
    let after = p.scene.bodies[h].center_of_mass() * PX;
    assert!(
        after.x - before.x > 95.0,
        "throw too slow: {}",
        after.x - before.x
    );
    assert!(p.scene.bodies[h].linvel().x * PX > 490.0);
    assert!(p.scene.bodies[h].linvel().y * PX > 220.0);
    assert_eq!(p.scene.bodies[h].user_force(), Vector::ZERO);
}
#[test]
fn held_item_tracks_a_moving_source_without_gravity_lag() {
    let (mut p, w) = scene();
    p.spawn(BodyKind::Crate, 210.0, 170.0).unwrap();
    for _ in 0..180 {
        p.update_gravity_gun([100.0, 170.0], [210.0, 170.0], true, true, &w, DT);
        step(&mut p);
    }
    let radius = 16.0_f32.hypot(16.0) * 0.5;
    for tick in 1..=90 {
        let source = [
            100.0 + tick as f32 * 76.0 * DT,
            170.0 - tick as f32 * 60.0 * DT,
        ];
        p.update_gravity_gun(source, [source[0] + 110.0, source[1]], true, true, &w, DT);
        step(&mut p);
        if tick > 60 {
            let q = p.gravity_gun_info().unwrap().1;
            assert!(
                (q[0] - source[0] - 36.0 - radius).abs() < 3.0,
                "{q:?} {source:?}"
            );
            assert!((q[1] - source[1]).abs() < 3.0, "{q:?} {source:?}");
        }
    }
}

#[test]
fn exposed_grip_can_pull_an_object_whose_centre_is_buried_in_soil() {
    use strata_native::{physics::PhysicsStep, simulation::Player};
    let (mut p, mut w) = scene();
    for y in 100..140 {
        for x in 160..220 {
            w.set(x, y, 2);
        }
    }
    let id = p.spawn(BodyKind::Crate, 180.0, 104.0).unwrap();
    let h = p.props[0].handle;
    let source = [100.0, 70.0];
    let aim = [180.0, 97.0];
    // The centre is behind terrain; the top four pixels are exposed.
    assert!(
        strata_native::raycast::trace(source, [180.0, 104.0], |c| w.solid(c[0], c[1])).is_some()
    );
    p.update_gravity_gun(source, aim, true, true, &w, DT);
    assert_eq!(p.gravity_gun_info().map(|g| g.0), Some(id));
    assert!(p.gravity_gun_grip().unwrap().1[1] < 100.0);
    let mut player = Player {
        x: 100.0,
        y: 62.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    for tick in 1..=100 {
        p.update_gravity_gun(source, aim, true, true, &w, DT);
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: DT,
            },
        );
        assert!(p.gravity_gun_info().is_some(), "grip lost at {tick}");
    }
    assert!(p.scene.bodies[h].center_of_mass().y * PX < 92.0);
}
#[test]
fn a_jammed_body_rocks_then_can_be_pulled_around_an_obstruction() {
    let (mut p, w) = scene();
    p.spawn(BodyKind::Crate, 215.0, 108.0).unwrap();
    let h = p.props[0].handle;
    update(&mut p, &w, [215.0, 108.0], true);
    p.scene.insert(
        RigidBodyBuilder::fixed().translation(Vector::new(175.0 / PX, 108.0 / PX)),
        ColliderBuilder::cuboid(2.0 / PX, 12.0 / PX),
    );
    let mut shook = false;
    let mut angle = 0.0_f32;
    for _ in 0..130 {
        update(&mut p, &w, [215.0, 108.0], true);
        shook |= p.gravity_gun_extracting();
        let before = p.scene.bodies[h].translation();
        step(&mut p);
        assert!(
            (p.scene.bodies[h].translation() - before).length() * PX < 25.0,
            "pull teleported the prop"
        );
        angle = angle.max(p.scene.bodies[h].rotation().angle().abs());
    }
    assert!(shook, "stalled pull did not engage extraction");
    assert!(
        angle > 0.02,
        "no physical rocking: angle={angle}, torque={}, velocity={:?}",
        p.scene.bodies[h].user_torque(),
        p.scene.bodies[h].linvel() * PX
    );
    for _ in 0..150 {
        update(&mut p, &w, [100.0, 0.0], true);
        step(&mut p);
    }
    let q = p.scene.bodies[h].center_of_mass() * PX;
    assert!(q.x < 170.0 && q.y < 90.0, "{q:?}");
    update(&mut p, &w, [220.0, 108.0], false);
    assert!(!p.gravity_gun_extracting());
    assert!(p.scene.impulse_joints.is_empty());
}
#[test]
fn rocking_is_delayed_bounded_and_stops_after_progress_or_pause() {
    use strata_native::engine::tractor::RockingState;
    let cfg = Settings::default().unstick.rocking;
    let mut s = RockingState::default();
    for _ in 0..10 {
        assert!(!s.step(&cfg, [40.0, 0.0], [0.0; 2], DT).active);
    }
    let mut positive = false;
    let mut negative = false;
    for _ in 0..100 {
        let a = s.step(&cfg, [40.0, 0.0], [0.0; 2], DT);
        assert!(a.pull_scale <= cfg.pull_scale);
        assert!(a.acceleration[1].abs() <= cfg.acceleration + 0.01);
        assert!(a.angular_acceleration.abs() <= cfg.angular_acceleration + 0.01);
        positive |= a.acceleration[1] > 100.0;
        negative |= a.acceleration[1] < -100.0;
    }
    assert!(positive && negative);
    assert!(!s.step(&cfg, [40.0, 0.0], [0.0; 2], 0.0).active);
    for _ in 0..50 {
        s.step(&cfg, [1.0, 0.0], [100.0, 0.0], DT);
    }
    assert!(!s.step(&cfg, [1.0, 0.0], [100.0, 0.0], DT).active);
    let mut raw = serde_json::to_value(Settings::default()).unwrap();
    raw["unstick"]["occlusion_tolerance"] = 5.into();
    assert!(!serde_json::from_value::<Settings>(raw).unwrap().valid());
}
#[test]
fn buried_grip_reattaches_to_an_exposed_face_when_the_body_rotates() {
    let (mut p, mut w) = scene();
    for y in 100..140 {
        for x in 160..220 {
            w.set(x, y, 2);
        }
    }
    p.spawn(BodyKind::Crate, 180.0, 104.0).unwrap();
    let h = p.props[0].handle;
    p.update_gravity_gun([100.0, 70.0], [180.0, 97.0], true, true, &w, DT);
    assert!(p.gravity_gun_info().is_some());
    p.scene.bodies[h].set_rotation(Rotation::new(std::f32::consts::PI), true);
    assert!(p.gravity_gun_grip().unwrap().1[1] > 100.0);
    p.update_gravity_gun([100.0, 70.0], [180.0, 97.0], true, true, &w, DT);
    assert!(p.gravity_gun_info().is_some());
    assert!(p.gravity_gun_grip().unwrap().1[1] < 100.0);
}
