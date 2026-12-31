use strata_native::{
    physics::{BodyKind, Physics},
    snow::Snow,
    world::World,
};

fn fixture(x: f32) -> (World, Physics, [f32; 2]) {
    let mut world = World::new(137);
    // Preserve the pre-v6 terrain in the historical trajectory fixture.
    world.terrain = strata_native::terrain::Terrain::with_version(137, 5).unwrap();
    let camera = [x, world.terrain.surface(x as i32 + 200) as f32 - 80.0];
    let cx = (x as i32 - 32).div_euclid(128);
    let cy = (camera[1] as i32 - 32).div_euclid(128);
    for y in cy..cy + 4 {
        for x in cx..cx + 5 {
            let mut c = world.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            world.chunks.insert((x, y), c);
        }
    }
    for x in camera[0] as i32 - 16..camera[0] as i32 + 432 {
        let y = world.terrain.surface(x);
        for d in 0..20 {
            world.set(x, y + d, 2);
        }
    }
    let mut physics = Physics::new(camera[0] - 100.0, camera[1]);
    physics
        .spawn(
            BodyKind::Crate,
            camera[0] + 200.0,
            world.terrain.surface(camera[0] as i32 + 200) as f32 - 12.0,
        )
        .unwrap();
    (world, physics, camera)
}
fn signature(x: f32, wind: f32) -> (u64, usize, usize, usize) {
    let (mut world, physics, camera) = fixture(x);
    let mut snow = Snow::default();
    let mut hash = 0xcbf29ce484222325u64;
    let mut pours = Vec::new();
    let mut pixels = Vec::new();
    let mut keys: Vec<_> = world.chunks.iter().map(|(&k, _)| k).collect();
    keys.sort_unstable();
    for tick in 0..240 {
        snow.step(&mut world, &physics, camera, tick, wind, &[], &mut pours);
        pixels.clear();
        snow.pixels(&physics, camera, &mut pixels);
        for b in serde_json::to_vec(&(&snow, &pours, &pixels)).unwrap() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        for k in &keys {
            for &b in &world.chunks[k].cells {
                hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        }
        pours.clear();
    }
    let units = world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m == 21).count())
        .sum();
    (hash, snow.flakes.len(), snow.caps.len(), units)
}
#[test]
fn snowfall_replays_identical_pixels_and_deposited_units_in_the_current_region() {
    let start = strata_native::game_data::initial().world.snow_region[0] as f32;
    for (x, wind) in [
        (start + 128.0, 0.0),
        (start + 128.0, 30.0),
        (start - 48.0, -30.0),
    ] {
        let result = signature(x, wind);
        assert!(result.1 > 0 && result.3 > 0);
        assert_eq!(
            result,
            signature(x, wind),
            "snowfall is not deterministic at {x}"
        );
    }
}
#[test]
#[ignore = "manual isolated CPU timing"]
fn snowfall_tick_cost() {
    let mut times = Vec::new();
    for run in 0..7 {
        let (mut world, physics, camera) = fixture(896.0);
        let mut snow = Snow::default();
        let mut pours = Vec::new();
        for tick in 0..120 {
            snow.step(&mut world, &physics, camera, tick, 30.0, &[], &mut pours);
            pours.clear();
        }
        let t = std::time::Instant::now();
        for tick in 120..480 {
            snow.step(&mut world, &physics, camera, tick, 30.0, &[], &mut pours);
            pours.clear();
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / 360.0;
        if run > 0 {
            times.push(us);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "SNOWFALL CPU opt1 us/tick median={:.3} worst={:.3}",
        times[times.len() / 2],
        times.last().unwrap()
    );
}

#[test]
fn invalid_snowfall_recipes_are_rejected_before_simulation() {
    use strata_native::weather_data::{SnowfallProfile, WeatherProfile};
    let edits: [fn(&mut SnowfallProfile); 8] = [
        |p| p.spawn_limit = 0,
        |p| p.spawn_limit = 4096,
        |p| p.attempts_per_tick = 17,
        |p| p.speed_variants = 0,
        |p| p.lifetime = f32::NAN,
        |p| p.blanket_depth = [5, 4],
        |p| p.blanket_depth = [0, 9],
        |p| p.initial_fall_speed = f32::INFINITY,
    ];
    for edit in edits {
        let mut p = WeatherProfile::default();
        edit(&mut p.snow);
        assert!(p.compile(|_| true).is_err());
    }
    let mut p = WeatherProfile::default();
    p.snow.blanket_depth = [0, 0];
    p.snow.enabled = false;
    assert!(p.compile(|_| true).is_ok());
}

#[test]
fn snowfall_uses_custom_recipe_and_region() {
    use std::{path::Path, process::Command};
    if let Some(root) = std::env::var_os("STRATA_SNOW_RECIPE_TEST") {
        strata_native::game_data::initialize(Some(Path::new(&root)), None).unwrap();
        let (mut world, physics, camera) = fixture(2048.0);
        let mut snow = Snow::default();
        let mut pours = Vec::new();
        for tick in 0..5 {
            snow.step(&mut world, &physics, camera, tick, 0.0, &[], &mut pours);
        }
        assert!(!snow.flakes.is_empty() && snow.flakes.len() <= 5);
        assert!(snow.flakes.iter().all(|f| f.life <= 9.0));
        assert!(
            world.chunks.values().all(|c| !c.cells.contains(&21)),
            "disabled initial blanket still generated snow"
        );
        return;
    }
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let dst = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy(&e.path(), &dst);
            } else {
                std::fs::copy(e.path(), dst).unwrap();
            }
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata"),
        tmp.path(),
    );
    let path = tmp.path().join("world.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["snow_region"] = serde_json::json!([2048, 2480]);
    v["weather"]["snow"]["blanket_depth"] = serde_json::json!([0, 0]);
    v["weather"]["snow"]["attempts_per_tick"] = 1.into();
    v["weather"]["snow"]["lifetime"] = 9.into();
    std::fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "snowfall_uses_custom_recipe_and_region",
            "--nocapture",
        ])
        .env("STRATA_SNOW_RECIPE_TEST", tmp.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
