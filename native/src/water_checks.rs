//! End-to-end tests execute the actual WGSL kernels on a real adapter.
use crate::{renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use strata_native::{
    simulation::Simulation,
    terrain::{AREA, CHUNK},
    world::World,
};

fn volume(world: &World) -> u64 {
    world
        .chunks
        .values()
        .flat_map(|c| &c.water)
        .map(|v| (*v * UNIT as f32).round() as u64)
        .sum()
}
fn amount(world: &World, x: i32, y: i32) -> u32 {
    let (k, i) = World::location(x, y);
    world
        .chunks
        .get(&k)
        .map_or(0, |c| (c.water[i] * UNIT as f32).round() as u32)
}
fn advance(gpu: &mut Renderer, sim: &mut Simulation, frames: u64) -> Result<()> {
    for _ in 0..frames {
        sim.tick += 1;
        gpu.prepare(sim, [160.0, 120.0], 0.0)?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.water.encode(&mut encoder);
        gpu.submit(encoder.finish());
    }
    Ok(())
}
fn checkpoint(gpu: &mut Renderer, sim: &mut Simulation) -> Result<()> {
    gpu.water.flush(&gpu.device, &gpu.queue, &mut sim.world)
}

pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    falling_stream(&mut gpu)?;
    gpu.reset_world();
    let mut sim = Simulation::new(137);
    sim.weather.enabled = false;
    sim.world.chunks.clear();
    sim.camera = [80.0, 0.0];
    for y in 0..3 {
        for x in 0..4 {
            let mut c = sim.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            sim.world.chunks.insert((x, y), c);
        }
    }
    for x in 103..=211 {
        sim.world.set(x, 158, 2);
    }
    for y in 90..158 {
        for x in [103, 148, 211] {
            sim.world.set(x, y, 2);
        }
    }
    for y in 118..158 {
        for x in 104..148 {
            let (k, i) = World::location(x, y);
            sim.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    // Loaded on the GPU, but outside the camera's simulation rectangle.
    sim.world.chunks.get_mut(&(0, 0)).unwrap().water[(30 * CHUNK + 30) as usize] = 0.25;
    let initial = volume(&sim.world);
    advance(&mut gpu, &mut sim, 40)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial,
        "water lost volume behind a closed dam"
    );
    let right: u64 = (90..158)
        .flat_map(|y| (149..211).map(move |x| (x, y)))
        .map(|(x, y)| amount(&sim.world, x, y) as u64)
        .sum();
    ensure!(right == 0, "pressure tunneled through a one-pixel wall");
    ensure!(
        amount(&sim.world, 30, 30) == 1024,
        "offscreen water was simulated"
    );
    let pixels = crate::capture::read_frame(&mut gpu, &mut sim, [148.0, 135.0])?;
    crate::capture::write_ppm("/tmp/strata-water-dam.ppm", 800, 600, &pixels)?;
    println!("PASS sealed basin: exact volume, no wall tunnelling, x/y chunk seams");

    for y in 90..158 {
        sim.world.set(148, y, 0);
    }
    advance(&mut gpu, &mut sim, 160)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial,
        "water lost volume after dam destruction"
    );
    let columns: Vec<u64> = (105..210)
        .map(|x| (90..158).map(|y| amount(&sim.world, x, y) as u64).sum())
        .collect();
    let min = *columns.iter().min().unwrap();
    let max = *columns.iter().max().unwrap();
    ensure!(min > 0, "water failed to cross the destroyed dam");
    ensure!(
        max - min < UNIT as u64 * 2,
        "surface did not level: column volume spread {} cells",
        (max - min) as f64 / UNIT as f64
    );
    println!(
        "PASS broken dam: flow and level surface, spread {:.3} cells",
        (max - min) as f64 / UNIT as f64
    );
    let pixels = crate::capture::read_frame(&mut gpu, &mut sim, [148.0, 135.0])?;
    crate::capture::write_ppm("/tmp/strata-water-flow.ppm", 800, 600, &pixels)?;

    // Insert solid material into a full pool: trapped volume must be displaced,
    // not silently overwritten by the CPU material upload.
    sim.world.set(117, 154, 2);
    advance(&mut gpu, &mut sim, 32)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial,
        "new solid material deleted water"
    );
    ensure!(
        amount(&sim.world, 117, 154) == 0,
        "water did not leave a newly solid cell"
    );
    println!("PASS solid displacement: no lost volume");

    advance(&mut gpu, &mut sim, 4)?;
    sim.camera = [1152.0, 0.0];
    gpu.prepare(&mut sim, [0.0, 0.0], 0.0)?;
    // Reverse immediately, without waiting for the outgoing map callbacks.
    sim.camera = [80.0, 0.0];
    gpu.prepare(&mut sim, [0.0, 0.0], 0.0)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial,
        "rapid camera reversal restored stale CPU water"
    );
    ensure!(
        sim.world.chunks.values().all(|c| !c.water_on_gpu),
        "water checkpoint ownership leaked"
    );
    advance(&mut gpu, &mut sim, 3)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial,
        "checkpoint reload changed volume"
    );
    println!("PASS streaming: async eviction, rapid return, exact checkpoint/reload");

    // A pour source adds a known, finite amount in empty air, including at a seam.
    sim.water_pours.push([128, 30, 0, 1024]);
    advance(&mut gpu, &mut sim, 1)?;
    checkpoint(&mut gpu, &mut sim)?;
    ensure!(
        volume(&sim.world) == initial + 1024,
        "GPU brush added the wrong amount"
    );
    println!("PASS GPU source: exact injected volume");
    ensure!(
        sim.world.chunks.values().all(|c| c.water.len() == AREA),
        "bad checkpoint dimensions"
    );
    println!(
        "GPU WATER PASS: {} · {}x{} chunks · {} integer units conserved",
        gpu.adapter_name, CHUNK, CHUNK, initial
    );
    Ok(())
}

fn falling_stream(gpu: &mut Renderer) -> Result<()> {
    let mut s = Simulation::new(137);
    s.camera = [0.0, 0.0];
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 20..70 {
        for x in 150..156 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    let mass = volume(&s.world);
    advance(gpu, &mut s, 8)?;
    checkpoint(gpu, &mut s)?;
    ensure!(volume(&s.world) == mass, "falling stream lost volume");
    let mut escaped = 0_u64;
    let mut wet_rows = [0_u32; 220];
    for y in 0..220 {
        for x in 100..210 {
            let v = amount(&s.world, x, y);
            if !(146..160).contains(&x) {
                escaped += v as u64;
            }
            if v > UNIT / 8 {
                wet_rows[y as usize] += 1;
            }
        }
    }
    ensure!(
        escaped < mass / 30,
        "wide pressure exchange scattered an airborne stream into a lattice: {} units",
        escaped
    );
    let rows: Vec<_> = wet_rows
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0)
        .map(|(y, _)| y)
        .collect();
    let span = rows.last().unwrap() - rows.first().unwrap() + 1;
    ensure!(
        rows.len() * 10 > span * 9,
        "falling stream has periodic dry rows"
    );
    let image = crate::capture::read_frame(gpu, &mut s, [350.0, 20.0])?;
    let mut parity = [0_u64; 2];
    let mut counts = [0_u64; 2];
    for y in rows[0] + 5..rows[rows.len() - 1] - 5 {
        let i = (y * 2 * 800 + 153 * 2) * 3;
        parity[y % 2] += image[i..i + 3].iter().map(|v| *v as u64).sum::<u64>();
        counts[y % 2] += 1;
    }
    let a = parity[0] as f64 / counts[0] as f64;
    let b = parity[1] as f64 / counts[1] as f64;
    ensure!(
        (a - b).abs() / (a + b).max(1.0) < 0.12,
        "falling water renders alternating bright bars: {a} / {b}"
    );
    crate::capture::write_ppm("/tmp/strata-water-stream.ppm", 800, 600, &image)?;
    println!("PASS falling stream: no airborne wide exchange, no periodic gaps, exact volume");
    Ok(())
}
