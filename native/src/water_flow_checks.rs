//! Real-GPU acceptance of conservative water forcing; not used by the game loop.
use crate::{capture, renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use strata_native::{
    engine::flows::FlowSource, physics::Physics, save::Snapshot, simulation::Simulation,
    terrain::AREA, world::World,
};
const FIELD: usize = 64 * AREA;
type Cell = (i32, i32, u32, u32, u32);
struct State {
    cells: Vec<Cell>,
    volume: u64,
    centre: [f64; 2],
    max_speed: f32,
}
fn source(velocity: [f32; 2]) -> FlowSource {
    FlowSource {
        id: 1,
        position: [200.0, 120.0],
        radius: 400.0,
        velocity,
        influence: 1.0,
        owner: None,
    }
}
fn scene(wall: bool) -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.free_camera = true;
    s.camera = [64.0; 2];
    s.wind = 0.0;
    s.weather.enabled = false;
    s.world.chunks.clear();
    for y in 0..5 {
        for x in 0..5 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            c.background.fill(0);
            c.modified = true;
            s.world.chunks.insert((x, y), c);
        }
    }
    for x in 79..=360 {
        s.world.set(x, 40, 2);
        s.world.set(x, 260, 2);
    }
    for y in 40..=260 {
        s.world.set(79, y, 2);
        s.world.set(360, y, 2);
        if wall {
            s.world.set(256, y, 2);
        }
    }
    for y in 80..100 {
        for x in 180..220 {
            let (key, i) = World::location(x, y);
            s.world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
        }
    }
    s
}
fn read(gpu: &Renderer) -> Result<State> {
    let bytes = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 3 * 4) as u64,
    )?;
    let words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    let mut cells = Vec::new();
    let mut volume = 0;
    let mut moment = [0.0; 2];
    let mut max_speed = 0.0f32;
    for (slot, key) in gpu.environment.water.resident_keys() {
        // Bootstrap may retain negative sky chunks; WGSL valid() excludes them.
        if key.0 < 0
            || key.1 < 0
            || key.0 >= strata_native::terrain::WIDTH / 128
            || key.1 >= strata_native::terrain::HEIGHT / 128
        {
            continue;
        }
        for i in 0..AREA {
            let at = slot * AREA + i;
            let n = words[at];
            let vx = words[FIELD + at];
            let vy = words[FIELD * 2 + at];
            ensure!(
                f32::from_bits(vx).is_finite() && f32::from_bits(vy).is_finite(),
                "nonfinite water momentum"
            );
            max_speed = max_speed
                .max(f32::from_bits(vx).abs())
                .max(f32::from_bits(vy).abs());
            let x = key.0 * 128 + (i % 128) as i32;
            let y = key.1 * 128 + (i / 128) as i32;
            volume += u64::from(n);
            moment[0] += f64::from(n) * f64::from(x);
            moment[1] += f64::from(n) * f64::from(y);
            cells.push((x, y, n, vx, vy));
        }
    }
    cells.sort_unstable_by_key(|c| (c.1, c.0));
    Ok(State {
        cells,
        volume,
        centre: moment.map(|x| x / (volume.max(1) as f64)),
        max_speed,
    })
}
fn advance(gpu: &mut Renderer, s: &mut Simulation, n: u64, repeats: bool) -> Result<()> {
    for _ in 0..n {
        s.tick += 1;
        gpu.advance_environment(s)?;
        if repeats {
            for _ in 0..3 {
                gpu.advance_environment(s)?;
            }
        }
    }
    Ok(())
}
fn run_case(
    gpu: &mut Renderer,
    velocity: Option<[f32; 2]>,
    wall: bool,
    repeats: bool,
    n: u64,
) -> Result<(Simulation, State)> {
    let mut s = scene(wall);
    gpu.reset_world(0);
    if let Some(v) = velocity {
        s.physics.flows.replace(vec![source(v)])?;
    }
    let before = gpu.environment.water.flow_steps;
    advance(gpu, &mut s, n, repeats)?;
    let state = read(gpu)?;
    ensure!(
        state.volume == 800 * u64::from(UNIT),
        "water volume changed: {}",
        state.volume
    );
    ensure!(
        state.max_speed <= 240.001,
        "water exceeded velocity cap: {}",
        state.max_speed
    );
    ensure!(
        gpu.environment.water.flow_steps - before == if velocity.is_some() { n } else { 0 },
        "water flow was applied more than once per fixed tick"
    );
    Ok((s, state))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    // Isolate one impulse from transport, diffusion and gravity exchanges.
    let mut isolated = scene(false);
    // At x%64=52 the old gas window misses the rightmost 32px of the water rect.
    isolated.camera = [52.0, 64.0];
    let (edge_key, edge_i) = World::location(470, 90);
    isolated.world.chunks.get_mut(&edge_key).unwrap().water[edge_i] = 1.0;
    isolated.physics.flows.replace(vec![source([120.0, 0.0])])?;
    gpu.reset_world(0);
    isolated.tick = 1;
    gpu.synchronize_environment(&mut isolated)?;
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    gpu.environment.flows.encode(&mut encoder);
    gpu.environment.water.diagnostic_flow(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    let exact = read(&gpu)?;
    let rate = strata_native::catalog::get()
        .material_profile(255)
        .flow_response
        .linear_drag;
    for x in [200, 470] {
        let cell = exact.cells.iter().find(|c| c.0 == x && c.1 == 90).unwrap();
        let expected = isolated
            .physics
            .flows
            .sample([x as f32 + 0.5, 90.5], None)
            .delta_velocity([0.0; 2], rate / 60.0);
        ensure!(
            expected[0] > 0.0 && (f32::from_bits(cell.3) - expected[0]).abs() < 0.0001,
            "incorrect one-step water impulse / shared-window edge at x={x}"
        );
    }
    ensure!(
        exact.volume == 801 * u64::from(UNIT),
        "force kernel modified volume"
    );
    let (_, baseline) = run_case(&mut gpu, None, false, false, 12)?;
    let (mut s, right) = run_case(&mut gpu, Some([120.0, 0.0]), false, false, 12)?;
    ensure!(
        right.centre[0] > baseline.centre[0] + 4.0,
        "water did not move right: {:?} vs {:?}",
        right.centre,
        baseline.centre
    );
    let all_before = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 5 * 4) as u64,
    )?;
    let count = gpu.environment.water.flow_steps;
    for _ in 0..3 {
        gpu.advance_environment(&mut s)?;
    }
    let all_after = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 5 * 4) as u64,
    )?;
    ensure!(
        all_before == all_after && count == gpu.environment.water.flow_steps,
        "paused water changed under a flow"
    );
    let (_, repeated) = run_case(&mut gpu, Some([120.0, 0.0]), false, true, 12)?;
    ensure!(
        right.cells == repeated.cells,
        "render-only frames changed water volume/momentum"
    );
    let (_, left) = run_case(&mut gpu, Some([-120.0, 0.0]), false, false, 12)?;
    ensure!(
        left.centre[0] < baseline.centre[0] - 4.0,
        "water did not respond to reversed flow"
    );
    let (_, up) = run_case(&mut gpu, Some([0.0, -120.0]), false, false, 12)?;
    ensure!(
        up.centre[1] < baseline.centre[1] - 4.0,
        "vertical water flow had no effect"
    );
    let (mut saved, sealed) = run_case(&mut gpu, Some([2000.0, 0.0]), true, false, 24)?;
    ensure!(
        sealed.cells.iter().all(|c| c.0 <= 256 || c.2 == 0),
        "water tunneled through a 1px wall at the chunk seam"
    );
    saved.physics.flows.replace(vec![])?;
    advance(&mut gpu, &mut saved, 10, false)?;
    let slowed = read(&gpu)?;
    ensure!(
        slowed.volume == sealed.volume && slowed.max_speed < sealed.max_speed * 0.8,
        "water impulse did not decay after removing the source"
    );
    // Save a newly enabled source before its first impulse. Loading/paused display
    // must keep the old momentum until a real fixed tick is accepted.
    saved.physics.flows.replace(vec![source([120.0, 0.0])])?;
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut saved.world)?;
    let snapshot = Snapshot::capture(&saved)?;
    let mut loaded = snapshot.restore()?;
    loaded.free_camera = true;
    let before_load_steps = gpu.environment.water.flow_steps;
    gpu.reset_world(loaded.tick);
    gpu.advance_environment(&mut loaded)?;
    let restored = read(&gpu)?;
    ensure!(
        restored.cells == slowed.cells && gpu.environment.water.flow_steps == before_load_steps,
        "checkpoint changed water volume/momentum at zero elapsed time: counts {} vs {}, volume {} vs {}, first diff {:?}",
        restored.cells.len(),
        slowed.cells.len(),
        restored.volume,
        slowed.volume,
        restored
            .cells
            .iter()
            .zip(&slowed.cells)
            .find(|(a, b)| a != b)
    );
    println!(
        "GPU WATER FLOW PASS: exact volume {} units · one impulse per tick · right shift {:.2}px · left shift {:.2}px · upward shift {:.2}px · 1px wall/chunk seam · pause/presentation parity · decay and momentum checkpoint",
        right.volume,
        right.centre[0] - baseline.centre[0],
        left.centre[0] - baseline.centre[0],
        up.centre[1] - baseline.centre[1]
    );
    Ok(())
}
