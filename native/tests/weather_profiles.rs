use strata_native::{weather::Weather, world::World};

fn fixture(camera: [f32; 2]) -> World {
    let mut world = World::new(137);
    world.terrain = strata_native::terrain::Terrain::with_version(137, 5).unwrap();
    let cy = (camera[1] as i32).div_euclid(128);
    for y in cy..cy + 4 {
        for x in 0..4 {
            let mut chunk = world.terrain.generate(x, y);
            chunk.cells.fill(0);
            chunk.water.fill(0.0);
            world.chunks.insert((x, y), chunk);
        }
    }
    for x in 0..512 {
        world.set(x, camera[1] as i32 + 100, 2);
        if camera[1] > 0.0 {
            world.set(x, camera[1] as i32 + 25, 2);
        }
    }
    world
}
fn signature(camera: [f32; 2], wind: f32) -> (u64, usize) {
    let world = fixture(camera);
    let mut weather = Weather::default();
    let mut pours = Vec::new();
    let mut hash = 0xcbf29ce484222325u64;
    for tick in 0..240 {
        weather.step(&world, camera, tick, wind, &mut pours);
        let bytes = serde_json::to_vec(&(&weather, &pours, weather.pixels(camera))).unwrap();
        for byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
        pours.clear();
    }
    (hash, weather.drops.len())
}
#[test]
fn unchanged_weather_preserves_full_seeded_trajectories_and_pixels() {
    for (camera, wind, expected) in [
        ([0.0, 0.0], 0.0, (11690266722060773208, 115)),
        ([0.0, 0.0], 30.0, (9669874101211594940, 115)),
        ([0.0, 2048.0], -15.0, (9625795011109554739, 3)),
    ] {
        assert_eq!(
            signature(camera, wind),
            expected,
            "weather changed at {camera:?}, wind={wind}"
        );
    }
}

#[test]
#[ignore = "manual CPU timing; run separately from other workloads"]
fn weather_tick_cost() {
    let world = fixture([0.0, 0.0]);
    let mut times = Vec::new();
    for run in 0..9 {
        let mut weather = Weather::default();
        let mut pours = Vec::new();
        for tick in 0..180 {
            weather.step(&world, [0.0, 0.0], tick, 30.0, &mut pours);
            pours.clear();
        }
        let start = std::time::Instant::now();
        for tick in 180..1380 {
            weather.step(&world, [0.0, 0.0], tick, 30.0, &mut pours);
            pours.clear();
        }
        let us = start.elapsed().as_secs_f64() * 1e6 / 1200.0;
        if run > 0 {
            times.push(us);
        }
        std::hint::black_box(weather.drops.len());
    }
    times.sort_by(f64::total_cmp);
    println!(
        "WEATHER CPU opt1, us/tick: median={:.3}, worst={:.3}",
        times[times.len() / 2],
        times.last().unwrap()
    );
}

#[test]
fn shipped_recipe_keeps_legacy_behavior_with_a_new_region() {
    use strata_native::{game_data::GamePack, weather_data::WeatherProfile};
    let pack = GamePack::load(None, None).unwrap();
    let mut legacy = pack.world.weather.clone();
    assert_eq!(legacy.rain.region, Some([6000, 7400]));
    legacy.rain.region = None;
    assert_eq!(legacy, WeatherProfile::default());
    let compiled = pack.world.weather.compile(|_| true).unwrap();
    for m in 0..=255 {
        assert_eq!(compiled.supports_drip(m), matches!(m, 1 | 2 | 6 | 10));
    }
}
#[test]
fn invalid_weather_cannot_reach_the_runtime() {
    use strata_native::weather_data::WeatherProfile;
    let mutations: [fn(&mut WeatherProfile); 8] = [
        |p| p.max_drops = 0,
        |p| p.max_drops = 1201,
        |p| p.drips.period_ticks = 0,
        |p| p.rain.speed_variants = 0,
        |p| p.rain.patch_scale = f64::NAN,
        |p| p.drips.lifetime = f32::INFINITY,
        |p| p.drips.ceiling_materials = vec![0],
        |p| p.drips.ceiling_materials = vec![2, 2],
    ];
    for edit in mutations {
        let mut p = WeatherProfile::default();
        edit(&mut p);
        assert!(p.compile(|_| true).is_err());
    }
    assert!(WeatherProfile::default().compile(|m| m != 2).is_err());
}
