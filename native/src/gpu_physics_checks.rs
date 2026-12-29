//! First GPU transport backend: executable checks and a sparse-readback visual report.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::{path::Path, time::Instant};
use strata_native::engine::gpu_particles::{GpuParticles, MotionMaterial, Particle};
fn read(g: &Renderer, s: &GpuParticles) -> Result<Vec<Particle>> {
    let data = capture::read_storage(&g.device, &g.queue, &s.states, (s.count() * 32) as u64)?;
    Ok(data
        .as_chunks::<32>()
        .0
        .iter()
        .map(|b| bytemuck::pod_read_unaligned::<Particle>(b))
        .collect())
}
fn advance(g: &Renderer, s: &mut GpuParticles, n: u32) {
    let mut e = g.device.create_command_encoder(&Default::default());
    s.encode_steps(&mut e, n);
    g.queue.submit([e.finish()]);
}
fn particle(id: u32, pos: [f32; 2], v: [f32; 2], mat: u32) -> Particle {
    Particle {
        motion: [pos[0], pos[1], v[0], v[1]],
        meta: [mat, id, 0, 0],
    }
}
fn materials() -> [MotionMaterial; 256] {
    std::array::from_fn(|_| MotionMaterial {
        dynamics: [0.0, 0.0, 10000.0, 10000.0],
        contact: [0.0, 0.0, 0.85, 0.0],
    })
}
pub fn run(report: Option<&Path>) -> Result<()> {
    let g = pollster::block_on(Renderer::new(None))?;
    println!("GPU ADAPTER: {}", g.adapter_name);
    let mut s = GpuParticles::new(&g.device, [512, 384], 65536)?;
    let mut grid = vec![0u32; 512 * 384];
    let mut table = materials();
    for y in 0..384 {
        grid[y * 512 + 64] = 2;
    }
    table[1].dynamics[1] = 1200.0;
    let input = [
        particle(1, [20.5, 20.5], [0.0, 0.0], 1),
        particle(2, [62.5, 40.5], [2000.0, 0.0], 2),
        particle(3, [511.5, 30.5], [500.0, 0.0], 2),
    ];
    s.load(&g.queue, [0, 0], &grid, &table, &input)?;
    advance(&g, &mut s, 1);
    let a = read(&g, &s)?;
    ensure!(
        (a[0].motion[1] - (20.5 + 1200.0 / 3600.0)).abs() < 1e-4
            && (a[0].motion[3] - 20.0).abs() < 1e-4,
        "gravity integration mismatch"
    );
    ensure!(
        a[1].motion[0] < 64.0 && a[1].motion[2].abs() < 1e-4 && a[1].meta[2] & 1 != 0,
        "fast particle crossed a one-cell wall"
    );
    ensure!(
        a[2].motion == input[2].motion && a[2].meta[2] == 4,
        "unknown boundary lost or advanced a particle"
    );
    let before = read(&g, &s)?;
    advance(&g, &mut s, 0);
    ensure!(
        before == read(&g, &s)? && s.steps == 1,
        "pause advances GPU physics"
    );
    // Invalid replacement must leave the previous live GPU population intact.
    let before = read(&g, &s)?;
    let mut duplicate = input;
    duplicate[1].meta[1] = duplicate[0].meta[1];
    ensure!(
        s.load(&g.queue, [0, 0], &grid, &table, &duplicate).is_err(),
        "duplicate stable ID accepted"
    );
    let mut invalid = table;
    invalid[1].contact[2] = -1.0;
    ensure!(
        s.load(&g.queue, [0, 0], &grid, &invalid, &input).is_err(),
        "negative friction accepted"
    );
    ensure!(
        before == read(&g, &s)?,
        "failed upload changed live particle state"
    );
    // A diagonal trajectory touching the side of a corner must hit the side cell.
    grid.fill(0);
    grid[10 * 512 + 11] = 2;
    table[2].dynamics[1] = 0.0;
    s.load(
        &g.queue,
        [0, 0],
        &grid,
        &table,
        &[particle(4, [10.5, 10.5], [60.0, 60.0], 2)],
    )?;
    advance(&g, &mut s, 1);
    let corner = read(&g, &s)?;
    ensure!(
        corner[0].motion[0] < 11.0,
        "diagonal shot tunneled through a corner"
    );
    grid[11 * 512 + 10] = 2;
    s.load(
        &g.queue,
        [0, 0],
        &grid,
        &table,
        &[particle(6, [10.5, 10.5], [600.0, 600.0], 2)],
    )?;
    advance(&g, &mut s, 180);
    let corner = read(&g, &s)?;
    ensure!(
        corner[0].motion[0] < 11.0 && corner[0].motion[1] < 11.0,
        "two-sided corner embedded a particle: {:?}",
        corner[0]
    );
    // Surface friction comes from the pair, including a sliding continuation after CCD.
    let mut distance = Vec::new();
    for (surface, mu) in [(2, 0.85), (13, 0.03)] {
        grid.fill(0);
        for x in 0..512 {
            grid[200 * 512 + x] = surface;
        }
        table[surface as usize].contact[2] = mu;
        table[1].dynamics[1] = 1200.0;
        s.load(
            &g.queue,
            [0, 0],
            &grid,
            &table,
            &[particle(5, [100.0, 199.5], [100.0, 0.0], 1)],
        )?;
        advance(&g, &mut s, 60);
        distance.push(read(&g, &s)?[0].motion[0]);
    }
    ensure!(
        distance[1] > distance[0] + 30.0,
        "ice does not slide: {distance:?}"
    );
    grid.fill(0);
    table[2] = materials()[2];
    table[2].dynamics[2] = 50.0;
    s.load(
        &g.queue,
        [0, 0],
        &grid,
        &table,
        &[particle(11, [20.5, 30.5], [1000.0, 0.0], 2)],
    )?;
    advance(&g, &mut s, 1);
    ensure!(
        (read(&g, &s)?[0].motion[2] - 50.0).abs() < 1e-4,
        "terminal speed mismatch"
    );
    table[2] = materials()[2];
    table[2].contact[0] = 6.0;
    s.load(
        &g.queue,
        [0, 0],
        &grid,
        &table,
        &[particle(12, [20.5, 30.5], [1000.0, 0.0], 2)],
    )?;
    advance(&g, &mut s, 1);
    ensure!(
        (read(&g, &s)?[0].motion[2] - 1000.0 * (-0.1f32).exp()).abs() < 1e-3,
        "air drag mismatch"
    );
    for y in 0..384 {
        grid[y * 512 + 64] = 2;
    }
    table[2] = materials()[2];
    table[2].contact[1] = 0.5;
    s.load(
        &g.queue,
        [0, 0],
        &grid,
        &table,
        &[particle(13, [62.5, 30.5], [240.0, 0.0], 2)],
    )?;
    advance(&g, &mut s, 1);
    ensure!(
        (read(&g, &s)?[0].motion[2] + 120.0).abs() < 1e-3,
        "restitution mismatch"
    );
    println!(
        "GPU TRANSPORT PASS: gravity/drag/terminal speed/restitution, supercover CCD, 1px wall/corner, surface friction, pause, unknown boundary"
    );
    // Real map collision cells, generated once; no World/CPU stepping during the run.
    let mut world = strata_native::world::World::new(137);
    let x = 512;
    let surface = world.terrain.surface(x);
    let origin = [x - 128, surface - 160];
    for cy in origin[1].div_euclid(128)..=(origin[1] + 383).div_euclid(128) {
        for cx in origin[0].div_euclid(128)..=(origin[0] + 511).div_euclid(128) {
            let c = world.terrain.generate(cx, cy);
            world.chunks.insert((cx, cy), c);
        }
    }
    for y in 0..384 {
        for x in 0..512 {
            let m = world.get(origin[0] + x, origin[1] + y).unwrap_or(2);
            grid[y as usize * 512 + x as usize] =
                if strata_native::reactive_liquids::solid_material(m) {
                    u32::from(m)
                } else {
                    0
                };
        }
    }
    let catalog = strata_native::catalog::get();
    for (i, m) in table.iter_mut().enumerate() {
        let p = catalog.material(i as u8);
        m.dynamics = [
            0.0,
            p.acceleration[0] + p.acceleration[1] * 0.5,
            p.terminal_speed[0] + p.terminal_speed[1] * 0.5,
            p.terminal_speed[0] + p.terminal_speed[1] * 0.5,
        ];
        m.contact = [0.0, 0.12, p.friction, 0.0];
    }
    let mut empty = Vec::new();
    for y in 8..130 {
        for x in 48..464 {
            if grid[y * 512 + x] == 0 {
                empty.push([
                    origin[0] as f32 + x as f32 + 0.5,
                    origin[1] as f32 + y as f32 + 0.5,
                ]);
            }
        }
    }
    ensure!(
        !empty.is_empty(),
        "generated scene has no free launch cells"
    );
    let input: Vec<_> = (0..65536)
        .map(|i| {
            let pos = empty[i % empty.len()];
            particle(
                i as u32 + 1,
                pos,
                [((i * 73 % 48) as f32) - 24.0, 0.0],
                [3, 4, 5, 7, 21][i % 5],
            )
        })
        .collect();
    s.load(&g.queue, origin, &grid, &table, &input)?;
    advance(&g, &mut s, 60);
    let batch = read(&g, &s)?;
    ensure!(
        batch.len() == input.len()
            && batch
                .iter()
                .zip(&input)
                .all(|(a, b)| a.meta[..2] == b.meta[..2] && a.motion.iter().all(|v| v.is_finite())),
        "GPU ownership lost particles or identities"
    );
    s.load(&g.queue, origin, &grid, &table, &input)?;
    for _ in 0..60 {
        advance(&g, &mut s, 1);
    }
    let separate = read(&g, &s)?;
    ensure!(
        batch == separate,
        "physics depends on command/render batching"
    );
    s.load(&g.queue, origin, &grid, &table, &input)?;
    let begin = Instant::now();
    advance(&g, &mut s, 180);
    let final_state = read(&g, &s)?;
    let elapsed = begin.elapsed().as_secs_f64() * 1000.0;
    ensure!(
        final_state
            .iter()
            .zip(&input)
            .all(|(a, b)| a.meta[..2] == b.meta[..2] && a.motion.iter().all(|v| v.is_finite())),
        "long run changed the particle population"
    );
    let initial_y = input.iter().map(|p| f64::from(p.motion[1])).sum::<f64>() / input.len() as f64;
    let final_y = final_state
        .iter()
        .map(|p| f64::from(p.motion[1]))
        .sum::<f64>()
        / final_state.len() as f64;
    ensure!(
        final_y > initial_y + 30.0,
        "generated population did not actually fall: {initial_y} -> {final_y}"
    );
    for a in &final_state {
        let x = a.motion[0].floor() as i32 - origin[0];
        let y = a.motion[1].floor() as i32 - origin[1];
        if (0..512).contains(&x) && (0..384).contains(&y) {
            ensure!(
                grid[(y * 512 + x) as usize] == 0,
                "particle embedded in generated rock: {:?}, cell=({x},{y})",
                a
            );
        }
    }
    println!(
        "GPU POPULATION PASS: 65536 persistent particles, 180 ticks, exact IDs/count, static generated terrain; batching byte-identical; {elapsed:.2} ms including submit/final readback (not frame FPS)"
    );
    if let Some(path) = report {
        let snapshots = [&input, &batch, &final_state].map(|frame| {
            frame
                .iter()
                .step_by(4)
                .map(|p| {
                    [
                        p.motion[0] - origin[0] as f32,
                        p.motion[1] - origin[1] as f32,
                        p.meta[0] as f32,
                    ]
                })
                .collect::<Vec<_>>()
        });
        let colors: Vec<_> = (0..256)
            .map(|i| {
                catalog
                    .materials
                    .iter()
                    .find(|m| u32::from(m.id) == i)
                    .map_or([100, 100, 100], |m| m.color)
            })
            .collect();
        let payload = serde_json::json!({"grid":grid,"frames":snapshots,"colors":colors});
        let html = include_str!("gpu_physics_report.html")
            .replace("__DATA__", &serde_json::to_string(&payload)?);
        std::fs::write(path, html)?;
        println!("GPU REPORT: {}", path.display());
    }
    Ok(())
}
