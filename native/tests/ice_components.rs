use strata_native::engine::connected_support;
#[test]
fn connected_piece_is_whole_and_a_single_rigid_contact_holds_the_component() {
    for anchored in [false, true] {
        let c = connected_support::collect([1, 1], 1024, |[x, y]| {
            Some((
                (1..=18).contains(&x) && (1..=6).contains(&y),
                anchored && x == 0 && y == 3,
            ))
        });
        assert_eq!(c.cells.len(), 108);
        assert!(c.complete);
        assert_eq!(c.held, anchored);
    }
}
#[test]
fn unknown_and_budget_exhaustion_never_release_a_cropped_island() {
    let c = connected_support::collect([1, 1], 20, |[x, y]| {
        Some(((1..=18).contains(&x) && (1..=6).contains(&y), false))
    });
    assert!(!c.complete);
    let c = connected_support::collect([1, 1], 1024, |[x, y]| {
        if x == 0 {
            None
        } else {
            Some((x == 1 && y == 1, false))
        }
    });
    assert!(!c.complete);
}

#[test]
fn unsupported_ice_becomes_one_falling_rigid_body_even_with_old_anchors() {
    use strata_native::{physics::PhysicsStep, simulation::Simulation, world::World};
    let mut sim = Simulation::new(137);
    sim.camera = [0.0, 128.0];
    sim.free_camera = true;
    sim.world.bootstrap(64, 194);
    for y in 190..198 {
        for x in 64..80 {
            sim.world.set(x, y, 13);
            let (key, i) = World::location(x, y);
            sim.world.chunks.get_mut(&key).unwrap().anchors[i] = 13;
        }
    }
    let mut ice = std::mem::take(&mut sim.thermal.ice);
    assert_eq!(ice.detach(&mut sim), 1);
    let p = sim
        .physics
        .props
        .iter()
        .find(|p| p.thermal.is_some())
        .unwrap();
    let handle = p.handle;
    assert_eq!(p.raster.as_ref().unwrap().count(), 128);
    assert_eq!(p.thermal.unwrap().mass(), 128.0);
    let y = sim.physics.scene.bodies[handle].translation().y * 16.0;
    for tick in 1..31 {
        sim.physics.step(
            &sim.world,
            &mut sim.player,
            PhysicsStep {
                camera: sim.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    assert!(sim.physics.scene.bodies[handle].translation().y * 16.0 > y + 20.0);
}

#[test]
fn a_rigid_weld_preserves_relative_motion_and_breaks_when_its_anchor_is_removed() {
    use rapier2d::prelude::*;
    use strata_native::engine::welds::{Body, Welds};
    let mut scene = PhysicsWorld::new();
    let (a, _) = scene.insert(RigidBodyBuilder::dynamic(), ColliderBuilder::ball(0.2));
    let (b, _) = scene.insert(
        RigidBodyBuilder::dynamic().translation(Vector::X),
        ColliderBuilder::ball(0.2),
    );
    let mut welds = Welds::default();
    assert!(welds.connect(&mut scene, 1, a, Some((2, b)), None, [100.0; 2]));
    let before = scene.bodies[b].position().inverse() * *scene.bodies[a].position();
    scene.bodies[a].apply_impulse(Vector::new(0.2, -0.1), true);
    for _ in 0..120 {
        scene.step();
    }
    let after = scene.bodies[b].position().inverse() * *scene.bodies[a].position();
    assert!((before.translation - after.translation).length() < 0.001);
    let serialized = serde_json::to_string(&welds.specs()).unwrap();
    let specs = serde_json::from_str(&serialized).unwrap();
    let mut restored = Welds::default();
    restored.restore(specs).unwrap();
    assert_eq!(restored.specs().len(), 1);
    let mut anchor = Welds::default();
    assert!(anchor.connect(&mut scene, 1, a, None, Some([10, 20, 13]), [100.0; 2]));
    anchor.connect(&mut scene, 1, a, None, Some([11, 20, 13]), [100.0; 2]);
    anchor.sync(&mut scene, |_| Body::Live(a), |p| p[0] == 11);
    assert_eq!(
        anchor.specs().len(),
        1,
        "remaining contact must hold the bond"
    );
    anchor.sync(
        &mut scene,
        |id| {
            if id == 1 {
                Body::Live(a)
            } else {
                Body::Missing
            }
        },
        |_| false,
    );
    assert!(anchor.specs().is_empty());
}
