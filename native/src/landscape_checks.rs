//! Finite CPU map inspection. No window, save writes or running-game control.
use anyhow::{Result, ensure};
use strata_native::{
    game_data,
    terrain::{CHUNK, HEIGHT, Terrain, WIDTH},
};
pub fn run() -> Result<()> {
    let p = game_data::initial().world.landscape;
    let start = std::time::Instant::now();
    let t = Terrain::new(game_data::initial().world.default_seed);
    let prepare = start.elapsed();
    ensure!(p.enabled, "v6 landscape disabled");
    ensure!(
        t.hydrology.surface_line(p.mountain_lake_center).is_some(),
        "mountain lake missing"
    );
    ensure!(t.hydrology.basins.iter().any(|b| b.lava), "no deep lava");
    let scale = 8usize;
    let width = WIDTH as usize / scale;
    let height = HEIGHT as usize / scale;
    let mut rgb = vec![0; width * height * 3];
    let mut chunks = Vec::new();
    let generation_start = std::time::Instant::now();
    for cy in 0..HEIGHT / CHUNK {
        for cx in 0..WIDTH / CHUNK {
            let begin = std::time::Instant::now();
            let c = t.generate(cx, cy);
            chunks.push(begin.elapsed().as_secs_f64() * 1000.0);
            for y in (0..CHUNK as usize).step_by(scale) {
                for x in (0..CHUNK as usize).step_by(scale) {
                    let gx = cx * CHUNK + x as i32;
                    let gy = cy * CHUNK + y as i32;
                    let i = y * CHUNK as usize + x;
                    let color = if c.water[i] > 0.0 {
                        [34, 123, 155]
                    } else {
                        match c.cells[i] {
                            18 => [250, 83, 21],
                            0 => {
                                if gy < t.surface(gx) {
                                    [114, 177, 202]
                                } else {
                                    [11, 16, 23]
                                }
                            }
                            2 => [77, 83, 88],
                            4 => [101, 103, 101],
                            6 => [111, 77, 57],
                            12 => [71, 111, 47],
                            _ => [92, 76, 53],
                        }
                    };
                    let at = ((gy as usize / scale) * width + gx as usize / scale) * 3;
                    rgb[at..at + 3].copy_from_slice(&color);
                }
            }
        }
    }
    crate::capture::write_ppm(
        "/tmp/strata-world-v6.ppm",
        width as u32,
        height as u32,
        &rgb,
    )?;
    chunks.sort_by(f64::total_cmp);
    println!(
        "LANDSCAPE PASS: seed={} rooms={} links={} intervals={} prepare={:.2}ms all_chunks={:.2}s chunk p50={:.3} p95={:.3} p99={:.3}ms; /tmp/strata-world-v6.ppm",
        t.seed,
        t.labyrinth.rooms.len(),
        t.labyrinth.links.len(),
        t.labyrinth.mask.interval_count(),
        prepare.as_secs_f64() * 1000.0,
        generation_start.elapsed().as_secs_f64(),
        chunks[chunks.len() / 2],
        chunks[chunks.len() * 95 / 100],
        chunks[chunks.len() * 99 / 100]
    );
    Ok(())
}
