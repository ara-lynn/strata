use strata_native::{
    fire::Fuel, physics::BodyKind, save::Snapshot, simulation::Simulation, vegetation::tree_raster,
};
#[test]
fn modified_chunks_water_body_masks_and_fire_survive_restart() {
    let mut s = Simulation::new(137);
    let x = 45;
    let y = s.world.terrain.surface(x) + 4;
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
