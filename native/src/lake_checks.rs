//! Generated water bodies: immutable recipe, actual GPU water and visual captures.
use crate::{capture, renderer::Renderer};
use anyhow::{Context, Result, ensure};
use strata_native::{
    physics::Physics,
    reactive_liquids::LAVA,
    simulation::Simulation,
    terrain::{CHUNK, Terrain},
};
pub fn run() -> Result<()> {
    let t = Terrain::new(137);
    let line = t
        .hydrology
        .surface_line(340)
        .ok_or_else(|| anyhow::anyhow!("no demo lake"))?;
    let water = *t
        .hydrology
        .basins
        .iter()
        .find(|b| !b.lava)
        .ok_or_else(|| anyhow::anyhow!("game recipe has no water caverns"))?;
    let lava = *t
        .hydrology
        .basins
        .iter()
        .find(|b| b.lava)
        .ok_or_else(|| anyhow::anyhow!("game recipe has no lava caverns"))?;
    let p = strata_native::game_data::initial().world.landscape;
    let mountain = [
        p.mountain_lake_center,
        t.hydrology
            .surface_line(p.mountain_lake_center)
            .context("no mountain lake")?,
    ];
    let marsh_x = p.swamp_region[0] + 80;
    let marsh = [
        marsh_x,
        t.hydrology.surface_line(marsh_x).context("no marsh pool")?,
    ];
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for (name, center) in [
        ("surface", [340, line]),
        ("mountain", mountain),
        ("marsh", marsh),
        ("cavern", water.center),
        ("lava", lava.center),
    ] {
        let mut s = Simulation::new(137);
        s.physics = Physics::new(20.0, 20.0);
        s.free_camera = true;
        s.weather.enabled = false;
        s.night = false;
        s.camera = [center[0] as f32 - 200.0, center[1] as f32 - 130.0];
        s.world.chunks.clear();
        let cx = (s.camera[0] as i32).div_euclid(CHUNK);
        let cy = (s.camera[1] as i32).div_euclid(CHUNK);
        for y in cy - 1..=cy + 3 {
            for x in cx - 1..=cx + 4 {
                s.world
                    .chunks
                    .insert((x, y), s.world.terrain.generate(x, y));
            }
        }
        if name != "surface" {
            s.scenery
                .add_lamp(&mut s.physics, center[0] - 80, center[1] - 20);
        }
        gpu.reset_world(0);
        gpu.synchronize_environment(&mut s)?;
        let before = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            1048576 * 4,
        )?;
        let units = |b: &[u8]| {
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|v| u32::from_le_bytes(*v) as u64)
                .sum::<u64>()
        };
        let initial = units(&before);
        for tick in 1..=12 {
            s.tick = tick;
            gpu.advance_environment(&mut s)?;
        }
        let after = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            1048576 * 4,
        )?;
        ensure!(
            units(&after) == initial,
            "generated lake lost GPU volume: {name}"
        );
        if name == "lava" {
            ensure!(
                s.world
                    .chunks
                    .values()
                    .any(|c| c.cells.contains(&LAVA) && c.may_have_lava),
                "lava hint/material absent"
            );
        } else {
            let minimum = if name == "marsh" { 30 } else { 1000 };
            ensure!(initial > minimum * 4096, "lake too small: {name} {initial}");
        }
        let image = capture::read_frame(&mut gpu, &mut s, [center[0] as f32, center[1] as f32])?;
        capture::write_ppm(&format!("/tmp/strata-lake-{name}.ppm"), 800, 600, &image)?;
        println!(
            "LAKE {name} PASS: center {center:?}, {initial} water units preserved after 12 GPU ticks; /tmp/strata-lake-{name}.ppm"
        );
    }
    Ok(())
}
pub fn bench() -> Result<()> {
    let new = Terrain::new(137);
    let old = Terrain::with_version(137, 4).unwrap();
    let first = *new
        .hydrology
        .basins
        .first()
        .ok_or_else(|| anyhow::anyhow!("game recipe has no lake basins"))?;
    let lava = *new
        .hydrology
        .basins
        .iter()
        .find(|b| b.lava)
        .ok_or_else(|| anyhow::anyhow!("game recipe has no lava caverns"))?;
    println!(
        "LAKE GENERATION CPU: seed 137; 3 warmup + 30 samples; one 128x128 chunk, not a full frame"
    );
    for (name, center) in [
        ("surface", [340, new.surface(340)]),
        ("cavern", first.center),
        ("lava", lava.center),
        ("plain", [4096, 2000]),
    ] {
        for (version, t) in [(4, &old), (strata_native::terrain::GENERATOR_VERSION, &new)] {
            let mut times = vec![];
            let mut checksum = 0u64;
            for n in 0..33 {
                let start = std::time::Instant::now();
                let c = t.generate(center[0] / CHUNK, center[1] / CHUNK);
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                if n >= 3 {
                    times.push(ms);
                }
                checksum += c.cells.iter().map(|m| u64::from(*m)).sum::<u64>();
            }
            times.sort_by(f64::total_cmp);
            std::hint::black_box(checksum);
            println!(
                "{name} v{version}: p50 {:.3}, p95 {:.3}, max {:.3} ms",
                times[14], times[28], times[29]
            );
        }
    }
    Ok(())
}
