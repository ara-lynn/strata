//! CPU-only world recipe diagnostics and explicit creation of a new, separate map.
use anyhow::{Context, Result, ensure};
use strata_native::{
    save::Snapshot,
    simulation::Simulation,
    terrain::{HEIGHT, Terrain, WIDTH},
};
pub fn run(destination: Option<&std::path::Path>) -> Result<()> {
    let start = std::time::Instant::now();
    let terrain = Terrain::new(137);
    let island = terrain.island.as_ref().context("island recipe disabled")?;
    let width = 1024usize;
    let height = 320usize;
    let mut pixels = vec![0u8; width * height * 3];
    let mut water = 0usize;
    let mut lava = 0usize;
    for y in 0..height {
        for x in 0..width {
            let wx = x as i32 * 16;
            let wy = y as i32 * 16;
            let (m, b, w) = island.sample(wx, wy);
            let c = if m == 18 {
                lava += 1;
                [246, 88, 23]
            } else if w > 0.0 {
                water += 1;
                [44, 139, 185]
            } else if m != 0 {
                strata_native::catalog::get().definition(m).color
            } else if b != 0 {
                [29, 38, 43]
            } else if wy < terrain.surface(wx) {
                [127, 178, 197]
            } else {
                [8, 13, 22]
            };
            let i = (y * width + x) * 3;
            pixels[i..i + 3].copy_from_slice(&c);
        }
    }
    crate::capture::write_ppm(
        "/tmp/strata-island-overview.ppm",
        width as u32,
        height as u32,
        &pixels,
    )?;
    println!(
        "OVERHANGS: {} · sample {:?}",
        island.ledges.len(),
        island.ledges.iter().take(6).collect::<Vec<_>>()
    );
    let peak = island.surface.iter().min().unwrap();
    let gorge = island.surface.iter().max().unwrap();
    ensure!(
        *peak < 400 && *gorge > 2500 && water > 100 && lava > 100,
        "island recipe does not contain required landmarks or liquids"
    );
    let mut timings = Vec::new();
    for cy in [3, 9, 16, 24, 32, 38] {
        for cx in [0, 6, 31, 63, 86, 120, 127] {
            let at = std::time::Instant::now();
            let _ = terrain.generate(cx, cy);
            timings.push(at.elapsed().as_secs_f64() * 1000.0);
        }
    }
    timings.sort_by(f64::total_cmp);
    println!(
        "ISLAND PASS: {WIDTH}x{HEIGHT} · peak y={peak} · gorge y={gorge} · water/lava coarse samples {water}/{lava} · {} noise pools · no tunnel links · chunk median {:.3} ms · setup+overview {:.2} s",
        island.pools.len(),
        timings[timings.len() / 2],
        start.elapsed().as_secs_f64()
    );
    if let Some(path) = destination {
        ensure!(!path.exists(), "refusing to overwrite an existing map");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let sim = Simulation::new(137);
        ensure!(sim.player.x == WIDTH as f32 / 2.0, "spawn is not centered");
        Snapshot::capture(&sim)?.write(path)?;
        let check = Snapshot::read(path)?.restore()?;
        ensure!(
            check.world.terrain.generation_version() == 7 && check.player.x == WIDTH as f32 / 2.0,
            "new island checkpoint failed validation"
        );
        println!("NEW ISLAND MAP: {}", path.display());
    }
    Ok(())
}

pub fn scenes() -> Result<()> {
    let mut gpu = pollster::block_on(crate::renderer::Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.physics = strata_native::physics::Physics::new(8192.0, 1100.0);
    sim.weather.enabled = false;
    sim.night = false;
    sim.free_camera = true;
    let island = sim.world.terrain.island.as_ref().unwrap().clone();
    let [edge, top, _, _, _] = island
        .ledges
        .iter()
        .copied()
        .max_by_key(|v| v[3] * v[4])
        .context("no cliff overhang")?;
    sim.world.bootstrap(edge, top);
    sim.teleport(edge as f32, (top - 22) as f32);
    sim.camera = [(edge - 180).max(0) as f32, (top - 80).max(0) as f32];
    // Populate the whole capture, not only the player's 48px bootstrap neighbourhood.
    for cy in (sim.camera[1] as i32).div_euclid(128)..=(sim.camera[1] as i32 + 300).div_euclid(128)
    {
        for cx in
            (sim.camera[0] as i32).div_euclid(128)..=(sim.camera[0] as i32 + 400).div_euclid(128)
        {
            sim.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| sim.world.terrain.generate(cx, cy));
        }
    }
    let frame =
        crate::capture::read_frame(&mut gpu, &mut sim, [(edge + 100) as f32, (top + 40) as f32])?;
    crate::capture::write_ppm("/tmp/strata-island-overhang.ppm", 800, 600, &frame)?;
    let x = island.profile.gorge[0] - island.profile.gorge[1] * 35 / 100;
    let floor = sim.world.terrain.surface(x);
    sim.world.bootstrap(x, floor);
    sim.teleport(x as f32, (floor - 19) as f32);
    sim.camera = [(x - 190) as f32, (floor - 250) as f32];
    for _ in 0..160 {
        sim.world.stream(sim.camera);
        sim.step(
            &Default::default(),
            [x as f32 + 100.0, floor as f32],
            1.0 / 60.0,
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let frame = crate::capture::read_frame(&mut gpu, &mut sim, [x as f32 + 100.0, floor as f32])?;
    crate::capture::write_ppm("/tmp/strata-island-gorge-forest.ppm", 800, 600, &frame)?;
    println!(
        "ISLAND SCENES PASS: real overhang near {edge},{top}; forest floor near {x},{floor}, {} visible tree roots",
        sim.forest.roots.len()
    );
    Ok(())
}
