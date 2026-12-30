use rapier2d::prelude::*;
use strata_native::engine::one_way::OneWayContacts;
fn setup(x: f32, y: f32, angle: f32) -> (PhysicsWorld, RigidBodyHandle) {
    let mut scene = PhysicsWorld::new();
    scene.gravity = Vector::new(0.0, 10.0);
    scene.insert(
        RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 3.0))
            .rotation(angle),
        ColliderBuilder::cuboid(5.0, 0.25)
            .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            .collision_groups(InteractionGroups::new(
                Group::GROUP_3,
                Group::ALL,
                InteractionTestMode::And,
            )),
    );
    let (actor, _) = scene.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(x, y))
            .lock_rotations()
            .ccd_enabled(true)
            .can_sleep(false),
        ColliderBuilder::capsule_y(0.3, 0.2)
            .friction(0.0)
            .collision_groups(InteractionGroups::new(
                Group::GROUP_2,
                Group::ALL,
                InteractionTestMode::And,
            )),
    );
    (scene, actor)
}
fn step(s: &mut PhysicsWorld) {
    s.step_with_events(
        &OneWayContacts {
            actors: Group::GROUP_2,
            platforms: Group::GROUP_3,
            skin: 0.75 / 16.0,
            min_up_normal: 0.35,
            dt: 1.0 / 60.0,
        },
        &(),
    );
}
#[test]
fn land_and_walk_on_horizontal_and_sloped_supports() {
    for angle in [0.0, 0.18, -0.18] {
        let (mut s, a) = setup(0.0, 0.0, angle);
        for _ in 0..120 {
            step(&mut s);
        }
        assert!(
            (2.1..2.4).contains(&s.bodies[a].translation().y),
            "landing failed {:?}",
            s.bodies[a].translation()
        );
        for _ in 0..60 {
            let v = s.bodies[a].linvel();
            s.bodies[a].set_linvel(Vector::new(1.0, v.y), true);
            step(&mut s);
        }
        assert!(
            s.bodies[a].translation().x > 0.8 && s.bodies[a].translation().y < 3.0,
            "walking fell through"
        );
    }
}
#[test]
fn cross_from_side_and_jump_from_below_without_upward_ejection() {
    let (mut s, a) = setup(-5.8, 2.9, 0.0);
    s.gravity = Vector::ZERO;
    s.bodies[a].set_linvel(Vector::new(6.0, 0.0), true);
    for _ in 0..120 {
        step(&mut s);
    }
    assert!(
        s.bodies[a].translation().x > 5.5,
        "side blocked {:?}",
        s.bodies[a].translation()
    );
    assert!(
        (s.bodies[a].translation().y - 2.9).abs() < 0.01,
        "popped onto platform"
    );
    let (mut s, a) = setup(0.0, 4.5, 0.0);
    s.bodies[a].set_linvel(Vector::new(0.0, -8.0), true);
    for _ in 0..30 {
        step(&mut s);
    }
    assert!(
        s.bodies[a].translation().y < 2.0,
        "jump from below blocked {:?}",
        s.bodies[a].translation()
    );
    for _ in 0..100 {
        step(&mut s);
    }
    assert!(
        (2.1..2.4).contains(&s.bodies[a].translation().y),
        "did not land after jumping through"
    );
}
#[test]
fn other_rigid_bodies_keep_two_sided_collisions() {
    let (mut s, a) = setup(-5.8, 2.9, 0.0);
    s.gravity = Vector::ZERO;
    for &h in s.bodies[a].colliders().to_vec().iter() {
        s.colliders[h].set_collision_groups(InteractionGroups::new(
            Group::GROUP_1,
            Group::ALL,
            InteractionTestMode::And,
        ));
    }
    for _ in 0..120 {
        s.bodies[a].set_linvel(Vector::new(6.0, 0.0), true);
        step(&mut s);
    }
    assert!(s.bodies[a].translation().x < -5.1);
}

#[test]
fn untagged_ground_and_props_never_become_one_way_actors() {
    // Default terrain and a deliberately broad custom membership must both
    // remain ordinary solid geometry, never an explicitly assigned actor.
    let mut s = PhysicsWorld::new();
    s.gravity = Vector::new(0.0, 10.0);
    s.insert(
        RigidBodyBuilder::fixed().translation(Vector::new(0.0, 4.0)),
        ColliderBuilder::cuboid(10.0, 0.25).collision_groups(InteractionGroups::all()),
    );
    let (wood, _) = s.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 1.0))
            .ccd_enabled(true),
        ColliderBuilder::cuboid(2.0, 0.25)
            .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            .collision_groups(InteractionGroups::new(
                Group::GROUP_3,
                Group::ALL,
                InteractionTestMode::And,
            )),
    );
    for _ in 0..180 {
        step(&mut s);
    }
    assert!(
        s.bodies[wood].translation().y < 3.6,
        "one-way support fell through ordinary ground {:?}",
        s.bodies[wood].translation()
    );
    let (mut s, a) = setup(-5.8, 2.9, 0.0);
    s.gravity = Vector::ZERO;
    for &h in s.bodies[a].colliders().to_vec().iter() {
        s.colliders[h].set_collision_groups(InteractionGroups::all());
    }
    for _ in 0..120 {
        s.bodies[a].set_linvel(Vector::new(6.0, 0.0), true);
        step(&mut s);
    }
    assert!(
        s.bodies[a].translation().x < -5.1,
        "untagged prop passed through support"
    );
}

#[test]
fn reversing_actor_keeps_contact_on_a_moving_rotating_support() {
    let (mut s, actor) = setup(0.0, 0.0, 0.0);
    let platform = s.bodies.iter().find(|(h, _)| *h != actor).unwrap().0;
    for _ in 0..120 {
        step(&mut s);
    }
    s.bodies[platform].set_body_type(RigidBodyType::KinematicPositionBased, true);
    let mut direction = 1.0;
    for t in 0..2400 {
        let phase = t as f32 * 0.015;
        let angle = 0.3 * phase.sin();
        let y = 3.0 + 0.15 * (phase * 0.7).sin();
        s.bodies[platform].set_next_kinematic_translation(Vector::new(0.0, y));
        s.bodies[platform].set_next_kinematic_rotation(Rotation::new(angle));
        let x = s.bodies[actor].translation().x;
        if x > 1.0 {
            direction = -1.0;
        }
        if x < -1.0 {
            direction = 1.0;
        }
        let v = s.bodies[actor].linvel();
        s.bodies[actor].set_linvel(Vector::new(direction, v.y), true);
        step(&mut s);
        let pos = s.bodies[actor].translation();
        let top = y + angle.tan() * pos.x - 0.25 / angle.cos();
        assert!(
            pos.y + 0.5 <= top + 0.12,
            "moving support lost actor at tick={t}, actor={pos:?}, top={top}"
        );
    }
}
