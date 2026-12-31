mod common;
use strata_native::{
    fire::Fuel, physics::BodyKind, save::Snapshot, simulation::Simulation, vegetation::tree_raster,
};

#[test]
fn saving_after_support_removal_does_not_restore_a_floating_sleeping_object() {
    use strata_native::{physics::Physics, world::World};
    let mut s = Simulation::new(137);
    s.world = World::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.wind = 0.0;
    s.weather.enabled = false;
    s.snow.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..400 {
        s.world.set(x, 200, 2);
    }
    let id = s.physics.spawn(BodyKind::Crate, 150.0, 180.0).unwrap();
    for _ in 0..300 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    assert!(s.physics.scene.bodies[h].is_sleeping());
    for x in 130..171 {
        if x != 144 {
            s.world.set(x, 200, 0);
        }
    }
    // No CPU tick between digging and saving: the serialized sleep bit is stale.
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    restored.free_camera = true;
    let h = restored
        .physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .handle;
    assert!(!restored.physics.scene.bodies[h].is_sleeping());
    let y = restored.physics.scene.bodies[h].translation().y;
    for _ in 0..20 {
        restored.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(restored.physics.scene.bodies[h].translation().y > y + 0.5);
}

#[test]
fn moving_a_fixed_support_before_saving_invalidates_the_dependents_sleep() {
    use rapier2d::prelude::*;
    use strata_native::{
        physics::{PX, Physics},
        world::World,
    };
    let mut s = Simulation::new(137);
    s.world = World::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.wind = 0.0;
    s.weather.enabled = false;
    s.snow.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let support = s.physics.spawn(BodyKind::Beam, 150.0, 200.0).unwrap();
    let h = s
        .physics
        .props
        .iter()
        .find(|p| p.id == support)
        .unwrap()
        .handle;
    s.physics.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
    let id = s.physics.spawn(BodyKind::Crate, 150.0, 175.0).unwrap();
    for _ in 0..300 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    let box_h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    assert!(s.physics.scene.bodies[box_h].is_sleeping());
    let width = s
        .physics
        .props
        .iter()
        .find(|p| p.id == support)
        .unwrap()
        .size[0];
    s.physics.scene.bodies[h].set_translation(
        Vector::new((150.0 + width * 0.5 + 2.0) / PX, 200.0 / PX),
        true,
    );
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    restored.free_camera = true;
    let h = restored
        .physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .handle;
    assert!(!restored.physics.scene.bodies[h].is_sleeping());
    let y = restored.physics.scene.bodies[h].translation().y;
    for _ in 0..20 {
        restored.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(restored.physics.scene.bodies[h].translation().y > y + 0.05);
}
#[test]
fn modified_chunks_water_body_masks_and_fire_survive_restart() {
    let mut s = common::legacy_scene();
    let x = 45;
    let y = s.world.terrain.surface(x) + 4;
    s.world.bootstrap(x, y);
    s.teleport(x as f32, (y - 23) as f32);
    s.camera = [0.0, (y - 200) as f32];
    s.world.set(x, y, 0);
    let (k, i) = strata_native::world::World::location(x, y);
    s.world.chunks.get_mut(&k).unwrap().water[i] = 0.625;
    let id = s
        .physics
        .spawn(BodyKind::Crate, 80.0, y as f32 - 30.0)
        .unwrap();
    s.fire.ignite(Fuel::Body(id, 1, 1));
    s.physics
        .make_tree(tree_raster(150, y, 180, 17), [150.0, y as f32], false);
    let mut momentum = vec![0u32; strata_native::terrain::AREA * 2];
    momentum[i] = 42.5f32.to_bits();
    s.world.water_momentum.insert(k, momentum);
    s.hp = 73.0;
    s.tick = 123;
    let path = std::env::temp_dir().join(format!("strata-save-{}.strata", std::process::id()));
    Snapshot::capture(&s).unwrap().write(&path).unwrap();
    let restored = Snapshot::read(&path).unwrap().restore().unwrap();
    assert_eq!(restored.world.get(x, y), Some(0));
    assert_eq!(restored.world.chunks[&k].water[i], 0.625);
    assert_eq!(restored.world.water_momentum[&k][i], 42.5f32.to_bits());
    assert_eq!(restored.tick, 123);
    assert_eq!(restored.hp, 73.0);
    assert_eq!(restored.physics.props.len(), s.physics.props.len());
    for before in &s.physics.props {
        let after = restored
            .physics
            .props
            .iter()
            .find(|p| p.id == before.id)
            .unwrap();
        let a = &s.physics.scene.bodies[before.handle];
        let b = &restored.physics.scene.bodies[after.handle];
        assert!((a.mass() - b.mass()).abs() < 0.001);
        if before.kind == BodyKind::Rock {
            assert!(
                restored.physics.scene.colliders[b.colliders()[0]]
                    .shape()
                    .as_ball()
                    .is_some()
            );
        }
    }

    assert_eq!(restored.fire.burning_count(), 1);
    let before = s.physics.render_data([0.0, y as f32 - 250.0]);
    let after = restored.physics.render_data([0.0, y as f32 - 250.0]);
    assert_eq!(before.1, after.1);
    let mut bytes = std::fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(Snapshot::read(&path).is_err());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn capture_refuses_stale_gpu_water() {
    let mut s = Simulation::new(137);
    s.world.chunks.values_mut().next().unwrap().water_on_gpu = true;
    assert!(Snapshot::capture(&s).is_err());
}
