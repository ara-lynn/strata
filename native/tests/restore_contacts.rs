use rapier2d::prelude::*;
use strata_native::engine::restore_contacts::initialize;

fn body(scene: &mut PhysicsWorld, y: f32, sleeping: bool) -> RigidBodyHandle {
    let h = scene.insert_body(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, y))
            .sleeping(sleeping),
    );
    scene.insert_collider(ColliderBuilder::cuboid(0.5, 0.5), Some(h));
    h
}
fn floor(scene: &mut PhysicsWorld, sensor: bool) -> ColliderHandle {
    scene.insert_collider(ColliderBuilder::cuboid(10.0, 0.5).sensor(sensor), None)
}
#[test]
fn supported_rest_is_reconstructed_without_advancing_pose_or_time() {
    let mut scene = PhysicsWorld::new();
    let ground = floor(&mut scene, false);
    let a = body(&mut scene, 1.0, true);
    let b = body(&mut scene, 2.0, true);
    let poses = [*scene.bodies[a].position(), *scene.bodies[b].position()];
    let dt = scene.integration_parameters.dt;
    let report = initialize(&mut scene);
    assert_eq!(report.preserved, 2);
    assert_eq!(report.woken, 0);
    assert_eq!(scene.integration_parameters.dt, dt);
    for _ in 0..120 {
        scene.step();
        for (h, pose) in [a, b].into_iter().zip(poses) {
            assert!(scene.bodies[h].is_sleeping());
            assert_eq!(*scene.bodies[h].position(), pose);
        }
    }
    scene.remove_collider(ground);
    for _ in 0..12 {
        scene.step();
    }
    assert!(!scene.bodies[a].is_sleeping());
    assert!(!scene.bodies[b].is_sleeping());
    assert!(scene.bodies[b].translation().y < poses[1].translation.y - 0.05);
}
#[test]
fn unsupported_sleeping_stack_wakes_instead_of_floating() {
    let mut scene = PhysicsWorld::new();
    let a = body(&mut scene, 5.0, true);
    let b = body(&mut scene, 6.0, true);
    let report = initialize(&mut scene);
    assert_eq!(report.preserved, 0);
    assert_eq!(report.woken, 2);
    for h in [a, b] {
        assert!(!scene.bodies[h].is_sleeping());
    }
    scene.step();
    assert!(scene.bodies[a].translation().y < 5.0);
    assert!(scene.bodies[b].translation().y < 6.0);
}
#[test]
fn sensors_and_removed_floors_cannot_anchor_sleep() {
    for removed in [false, true] {
        let mut scene = PhysicsWorld::new();
        let ground = floor(&mut scene, !removed);
        let h = body(&mut scene, 1.0, true);
        if removed {
            scene.remove_collider(ground);
        }
        assert_eq!(initialize(&mut scene).preserved, 0);
        scene.step();
        assert!(scene.bodies[h].translation().y < 1.0);
    }
}

#[test]
fn a_side_wall_is_not_a_gravity_support() {
    let mut scene = PhysicsWorld::new();
    scene.insert_collider(
        ColliderBuilder::cuboid(0.5, 10.0).translation(Vector::new(-1.0, 0.0)),
        None,
    );
    let h = body(&mut scene, 1.0, true);
    assert_eq!(initialize(&mut scene).preserved, 0);
    for _ in 0..12 {
        scene.step();
    }
    assert!(scene.bodies[h].translation().y < 0.9);
}

#[test]
fn touching_a_supported_neighbour_sideways_cannot_suspend_a_body() {
    let mut scene = PhysicsWorld::new();
    scene.insert_collider(
        ColliderBuilder::cuboid(0.5, 0.5).translation(Vector::new(-1.0, 0.0)),
        None,
    );
    let supported = scene.insert_body(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(-1.0, 1.0))
            .sleeping(true),
    );
    scene.insert_collider(ColliderBuilder::cuboid(0.5, 0.5), Some(supported));
    let h = body(&mut scene, 1.2, true);
    assert_eq!(initialize(&mut scene).preserved, 0);
    for _ in 0..12 {
        scene.step();
    }
    assert!(scene.bodies[h].translation().y < 1.1);
}
#[test]
fn an_active_neighbour_keeps_the_whole_supported_component_awake() {
    let mut scene = PhysicsWorld::new();
    floor(&mut scene, false);
    let a = body(&mut scene, 1.0, true);
    let b = body(&mut scene, 2.0, false);
    let free = scene.insert_body(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(8.0, 6.0))
            .linvel(Vector::new(1.0, 2.0)),
    );
    scene.insert_collider(ColliderBuilder::ball(0.2), Some(free));
    let velocity = scene.bodies[free].linvel();
    assert_eq!(initialize(&mut scene).preserved, 0);
    assert!(!scene.bodies[a].is_sleeping());
    assert!(!scene.bodies[b].is_sleeping());
    assert_eq!(scene.bodies[free].linvel(), velocity);
    let x = scene.bodies[free].translation().x;
    scene.step();
    assert!(scene.bodies[free].translation().x > x);
}
#[test]
fn fixed_joint_is_a_restraint_but_moving_kinematics_are_not() {
    for moving in [false, true] {
        let mut scene = PhysicsWorld::new();
        let anchor = scene.insert_body(if moving {
            RigidBodyBuilder::kinematic_velocity_based()
                .translation(Vector::new(0.0, 2.0))
                .linvel(Vector::Y)
        } else {
            RigidBodyBuilder::fixed().translation(Vector::new(0.0, 2.0))
        });
        let h = body(&mut scene, 1.0, true);
        scene.impulse_joints.insert(
            anchor,
            h,
            FixedJointBuilder::new().local_anchor1(-Vector::Y),
            false,
        );
        let report = initialize(&mut scene);
        assert_eq!(scene.bodies[h].is_sleeping(), !moving);
        assert_eq!(report.preserved, usize::from(!moving));
    }
}

#[test]
fn unhandled_constraint_graph_leaves_creation_notifications_for_the_normal_pipeline() {
    let mut scene = PhysicsWorld::new();
    let anchor = scene.insert_body(RigidBodyBuilder::fixed().translation(Vector::new(0.0, 2.0)));
    let h = body(&mut scene, 1.0, true);
    scene.multibody_joints.insert(
        anchor,
        h,
        FixedJointBuilder::new().local_anchor1(-Vector::Y),
        false,
    );
    let pose = *scene.bodies[h].position();
    let report = initialize(&mut scene);
    assert_eq!(report.preserved, 0);
    assert_eq!(report.woken, 0);
    assert!(scene.bodies[h].is_sleeping());
    assert_eq!(*scene.bodies[h].position(), pose);
    scene.step();
    assert!((scene.bodies[h].translation() - pose.translation).length() < 0.001);
}

#[test]
fn a_free_joint_cannot_turn_an_unsupported_body_into_a_frozen_anchor() {
    for axes in [
        JointAxesMask::empty(),
        JointAxesMask::LIN_AXES,
        JointAxesMask::LOCKED_FIXED_AXES,
    ] {
        let mut scene = PhysicsWorld::new();
        let anchor = scene.insert_body(RigidBodyBuilder::fixed());
        let h = body(&mut scene, 5.0, true);
        scene
            .impulse_joints
            .insert(anchor, h, GenericJointBuilder::new(axes), false);
        let report = initialize(&mut scene);
        assert_eq!(report.preserved, 0);
        for _ in 0..12 {
            scene.step();
        }
        assert!(!scene.bodies[h].is_sleeping());
        assert!(scene.bodies[h].translation().y < 4.9);
    }
}
