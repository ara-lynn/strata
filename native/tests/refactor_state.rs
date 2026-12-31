use strata_native::{
    physics::{BodyKind, MAX_BODIES, Physics},
    save::Snapshot,
    simulation::{Input, Simulation},
    terrain::AREA,
    world::World,
};
#[test]
fn offscreen_bodies_release_budget_preserve_ids_and_restore() {
    let mut p = Physics::new(20.0, 20.0);
    for i in 0..MAX_BODIES {
        p.spawn(BodyKind::Crate, 4000.0 + i as f32, 300.0).unwrap();
    }
    let ids: Vec<_> = p.saved_props().iter().map(|p| p.id).collect();
    for _ in 0..20 {
        p.stream_bodies([0.0; 2]);
    }
    assert_eq!(p.props.len(), 0);
    assert_eq!(p.saved_props().len(), MAX_BODIES);
    let next = p.spawn(BodyKind::Crate, 80.0, 200.0).unwrap();
    assert!(!ids.contains(&next));
    for _ in 0..20 {
        p.stream_bodies([4000.0, 100.0]);
    }
    assert!(p.props.iter().any(|p| p.id == ids[0]));
    assert_eq!(p.saved_props().len(), MAX_BODIES + 1);
}
#[test]
fn deferred_snapshot_is_an_immutable_version_not_a_live_view() {
    let mut s = Simulation::new(137);
    let x = s.player.x as i32;
    let y = s.world.terrain.surface(x) + 3;
    s.world.set_colored(x, y, 8, 0x123456);
    let frozen = Snapshot::capture_deferred(&s).unwrap();
    s.world.set_colored(x, y, 0, 0);
    let key = World::location(x, y).0;
    s.world.water_momentum.insert(key, vec![0; AREA * 2]);
    let snapshot = std::thread::spawn(move || frozen.finish())
        .join()
        .unwrap()
        .unwrap();
    let restored = snapshot.restore().unwrap();
    assert_eq!(restored.world.get(x, y), Some(8));
    assert_eq!(restored.world.color(x, y), 0x123456);
}
#[test]
fn world_archive_evicts_cold_edits_and_restores_exact_values() {
    let mut w = World::new(137);
    let key = (0, 9);
    w.chunks.insert(key, w.terrain.generate(key.0, key.1));
    w.set_colored(43, 1200, 8, 0x123456);
    let i = World::location(43, 1200).1;
    w.chunks.get_mut(&key).unwrap().water[i] = 0.625;
    let expected = w.chunks[&key].cells.clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while w.chunks.contains_key(&key) && std::time::Instant::now() < deadline {
        w.stream([5000.0, 2500.0]);
        std::thread::yield_now();
    }
    assert!(!w.chunks.contains_key(&key));
    assert!(w.archive_error.is_none());
    w.bootstrap(43, 1200);
    assert_eq!(w.chunks[&key].cells, expected);
    assert_eq!(w.color(43, 1200), 0x123456);
    assert_eq!(w.chunks[&key].water[i], 0.625);
}
#[test]
fn returning_from_free_camera_has_ground_colliders_before_player_is_enabled() {
    let mut s = Simulation::new(137);
    s.camera = [0.0, 1000.0];
    let ground = s.world.terrain.surface(43);
    s.teleport(43.0, ground as f32 - 19.0);
    s.free_camera = true;
    s.camera = [5000.0, 2500.0];
    for _ in 0..4 {
        s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    }
    s.free_camera = false;
    s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    assert!(
        s.player.y + 19.0 < ground as f32 + 0.75,
        "penetrated ground: {}",
        s.player.y + 19.0 - ground as f32
    );
}

#[test]
fn gun_checks_the_segment_before_the_muzzle_and_corner_cells() {
    use strata_native::weapons::{Shot, Weapon};
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 100.0);
    s.teleport(20.0, 100.0);
    s.camera = [0.0; 2];
    s.weather.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    for y in 95..120 {
        s.world.set(26, y, 2);
    }
    s.weapon = Weapon::MachineGun;
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [120.0, 108.0],
        1.0 / 60.0,
    );
    assert!(
        s.shots.is_empty(),
        "bullet spawned behind the wall before the muzzle"
    );
    s.physics = Physics::new(100.0, 50.0);
    s.teleport(100.0, 50.0);
    s.world.set(21, 100, 2);
    s.shots.push(Shot {
        barrel: None,
        x: 20.25,
        y: 100.25,
        vx: 120.0,
        vy: 120.0,
        life: 1.0,
        kind: Weapon::MachineGun,
        target: None,
    });
    s.step(&Input::default(), [150.0, 50.0], 1.0 / 60.0);
    assert!(
        s.shots.is_empty(),
        "shot tunneled through the touched corner"
    );
}
#[test]
fn gpu_owned_water_checkpoint_cannot_change_leaf_extinguishing() {
    use strata_native::{fire::FireSystem, simulation::Grain};
    let mut ages = Vec::new();
    for checkpoint in [0.0, 1.0] {
        let mut world = World::new(137);
        world.chunks.insert((0, 0), world.terrain.generate(0, 0));
        let i = 100 * 128 + 100;
        let c = world.chunks.get_mut(&(0, 0)).unwrap();
        c.water[i] = checkpoint;
        c.water_on_gpu = true;
        let mut fire = FireSystem::default();
        let mut physics = Physics::new(10.0, 10.0);
        let mut grains = vec![Grain {
            ember: 0.0,
            burning: 0.2,
            color: 0,
            seed: 1,
            x: 100.5,
            y: 100.5,
            vx: 0.0,
            vy: 0.0,
            mat: 14,
        }];
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [10.0, 10.0],
            1.0 / 60.0,
        );
        ages.push(grains[0].burning);
        let id = fire
            .probes
            .iter()
            .find(|p| p[2] > 0 && p[0] == 100 && p[1] == 100)
            .unwrap()[2] as u32;
        fire.feedback(id, 0.0, 1.0, 0.0);
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [10.0, 10.0],
            1.0 / 60.0,
        );
        assert_eq!(
            grains[0].burning, 0.0,
            "authoritative GPU wet feedback did not extinguish leaf"
        );
    }
    assert_eq!(ages[0], ages[1]);
    assert!(ages[0] > 0.2);
}
#[test]
fn archived_chunk_is_included_in_a_deferred_save_even_after_world_changes() {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    let key = (40, 9);
    s.world
        .chunks
        .insert(key, s.world.terrain.generate(key.0, key.1));
    let point = [key.0 * 128 + 5, key.1 * 128 + 5];
    s.world.set_colored(point[0], point[1], 8, 0xabcdef);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while s.world.chunks.contains_key(&key) && std::time::Instant::now() < deadline {
        s.world.stream(s.camera);
        std::thread::yield_now();
    }
    assert!(!s.world.chunks.contains_key(&key));
    let frozen = Snapshot::capture_deferred(&s).unwrap();
    s.world.bootstrap(point[0], point[1]);
    s.world.set(point[0], point[1], 0);
    drop(s);
    let mut restored = frozen.finish().unwrap().restore().unwrap();
    restored.world.bootstrap(point[0], point[1]);
    assert_eq!(restored.world.get(point[0], point[1]), Some(8));
    assert_eq!(restored.world.color(point[0], point[1]), 0xabcdef);
}
