use strata_native::{
    leaf_water::{LeafWater, Sample},
    simulation::Grain,
    world::World,
};
fn pond() -> World {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..3 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            for yy in 0..128 {
                if y * 128 + yy >= 150 && y * 128 + yy < 230 {
                    for xx in 0..128 {
                        c.water[yy as usize * 128 + xx] = 1.0;
                    }
                }
            }
            w.chunks.insert((x, y), c);
        }
    }
    w
}
fn leaf() -> Grain {
    Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0x65a240,
        seed: 1,
        x: 150.5,
        y: 149.2,
        vx: 20.0,
        vy: 40.0,
        mat: 14,
    }
}
#[test]
fn leaves_float_for_seconds_then_sink_slowly_and_keep_their_waterlogging_on_save() {
    let w = pond();
    let water = LeafWater::default();
    let mut g = leaf();
    for tick in 0..110 {
        assert!(water.apply(&mut g, &w, 8.0, tick, 1.0 / 60.0));
        g.y += g.vy / 60.0;
        assert!(g.y > 148.8 && g.y < 149.4);
    }
    let json = serde_json::to_string(&g).unwrap();
    let restored: Grain = serde_json::from_str(&json).unwrap();
    assert_eq!(g.ember, restored.ember);
    for tick in 110..360 {
        assert!(water.apply(&mut g, &w, 8.0, tick, 1.0 / 60.0));
        g.y += g.vy / 60.0;
        assert!(g.vy <= 5.0);
    }
    assert!(
        g.y > 153.0 && g.y < 170.0,
        "leaf did not sink slowly: {}",
        g.y
    );
}
#[test]
fn gpu_owned_water_never_uses_stale_cpu_data_and_stale_samples_expire() {
    let mut w = pond();
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
    }
    let mut water = LeafWater::default();
    let mut g = leaf();
    assert!(!water.apply(&mut g, &w, 0.0, 10, 1.0 / 60.0));
    water.accept(Sample {
        position: [150, 149],
        water: 0.0,
        surface: 150.0,
        flow: [10.0, 0.0],
        tick: 10,
    });
    assert!(water.apply(&mut g, &w, 0.0, 12, 1.0 / 60.0));
    assert!(!water.apply(&mut g, &w, 0.0, 20, 1.0 / 60.0));
    water.accept(Sample {
        position: [150, 149],
        water: 0.0,
        surface: -1.0,
        flow: [0.0; 2],
        tick: 20,
    });
    assert!(!water.apply(&mut g, &w, 0.0, 21, 1.0 / 60.0));
}
#[test]
fn sampling_is_spatially_deduplicated_and_pause_does_not_change_a_leaf() {
    let w = pond();
    let mut water = LeafWater::default();
    let mut g = leaf();
    let grains = vec![g.clone(); 1000];
    water.prepare(&grains, &[], [0.0; 2], 3);
    assert_eq!(water.probes.len(), 1);
    let before = [g.x, g.y, g.vx, g.vy, g.ember];
    assert!(water.apply(&mut g, &w, 20.0, 0, 0.0));
    assert_eq!(before, [g.x, g.y, g.vx, g.vy, g.ember]);
}
#[test]
fn samples_cannot_make_a_dry_leaf_float_through_a_wall() {
    let mut w = pond();
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
    }
    for y in 100..200 {
        w.set(150, y, 2);
    }
    let mut water = LeafWater::default();
    water.accept(Sample {
        position: [151, 149],
        water: 0.0,
        surface: 150.0,
        flow: [0.0; 2],
        tick: 10,
    });
    let mut g = leaf();
    g.x = 149.2;
    assert!(!water.apply(&mut g, &w, 0.0, 12, 1.0 / 60.0));
}
#[test]
fn short_lived_wind_leaf_becomes_a_persistent_leaf_when_it_reaches_water() {
    use strata_native::{
        physics::Physics,
        simulation::{Input, Simulation},
        weapons::Spark,
    };
    let mut s = Simulation::new(137);
    s.world = pond();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.sparks.push(Spark {
        water_id: 0,
        x: 150.5,
        y: 149.2,
        vx: 0.0,
        vy: 10.0,
        life: 0.1,
        kind: 14,
    });
    s.step(&Input::default(), [350.0, 50.0], 1.0 / 60.0);
    assert!(s.sparks.iter().all(|p| p.kind != 14));
    assert!(s.grains.iter().any(|g| g.mat == 14 && g.y < 150.0));
}
