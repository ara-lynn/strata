//! Live GPU raster-exclusion checks. These are discrete-cell contacts, not pair CCD.
use crate::{
    gpu_grains_checks::{drain, setup, steps},
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::{
    engine::gpu_particles::Particle,
    simulation::{Grain, Simulation},
};
fn enqueue(s: &mut Simulation, x: f32, y: f32, vx: f32, vy: f32, seed: u32) -> Result<()> {
    ensure!(
        s.gpu_grains
            .enroll(Grain {
                x,
                y,
                vx,
                vy,
                seed,
                mat: 4,
                color: 0,
                ember: 0.0,
                burning: 0.0
            })
            .is_ok(),
        "exclusion fixture capacity exceeded"
    );
    Ok(())
}
pub(super) fn read(g: &Renderer, n: usize) -> Result<Vec<Particle>> {
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        (n * 32) as u64,
    )?;
    Ok(bytes
        .as_chunks::<32>()
        .0
        .iter()
        .map(|b| bytemuck::pod_read_unaligned(b))
        .collect())
}
pub(super) fn unique(particles: &[Particle]) -> Result<()> {
    let mut cells = std::collections::HashSet::new();
    for p in particles.iter().filter(|p| p.meta[1] != 0) {
        ensure!(
            p.motion.iter().all(|v| v.is_finite()),
            "invalid raster particle"
        );
        ensure!(
            cells.insert((p.motion[0].floor() as i32, p.motion[1].floor() as i32)),
            "two GPU grains occupy the same cell: {p:?}"
        );
    }
    Ok(())
}
pub fn run(g: &mut Renderer) -> Result<()> {
    let cancel = -1600.0 * (1.0 / 60.0);
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    enqueue(&mut s, 100.5, 150.5, 60.0, cancel, 1)?;
    enqueue(&mut s, 102.5, 150.5, -60.0, cancel, 2)?;
    // More than thirty-two connected swept bodies force raster fallback.
    enqueue(&mut s, 101.5, 151.5, 0.0, cancel, 3)?;
    enqueue(&mut s, 100.5, 152.5, 0.0, cancel, 4)?;
    enqueue(&mut s, 102.5, 152.5, 0.0, cancel, 5)?;
    for i in 0..28 {
        enqueue(&mut s, 101.5, 153.5 + i as f32, 0.0, cancel, 6 + i)?;
    }
    steps(g, &mut s, 1, true)?;
    let particles = read(g, 33)?;
    unique(&particles)?;
    ensure!(
        particles[0].motion[0].floor() == 101.0
            && particles[1].motion[0] == 102.5
            && particles[1].motion[2] == 0.0,
        "empty-cell contention did not select a stable winner/stop its rejected peer"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 33, "contention lost material");
    // Reuse the same buffers with newer slot generations; no old claim may remain.
    s.grains.clear();
    s.gpu_grains.enabled = true;
    enqueue(&mut s, 220.5, 150.5, 60.0, cancel, 3)?;
    enqueue(&mut s, 224.5, 150.5, -60.0, cancel, 4)?;
    g.advance_environment(&mut s)?;
    steps(g, &mut s, 1, true)?;
    let reused = read(g, 33)?;
    unique(&reused)?;
    ensure!(
        reused
            .iter()
            .filter(|p| p.meta[1] != 0)
            .all(|p| p.meta[1] > 65535 && p.motion[0] > 220.5 && p.motion[0] < 224.5),
        "stale raster occupancy survived slot reuse"
    );
    drain(g, &mut s)?;
    println!(
        "GPU EXCLUSION CLAIM PASS: stable endpoint winner, no overlap/loss, new generations do not inherit old claims"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    enqueue(&mut s, 100.5, 150.5, 60.0, cancel, 1)?;
    enqueue(&mut s, 101.5, 150.5, -60.0, cancel, 2)?;
    steps(g, &mut s, 1, true)?;
    let particles = read(g, 2)?;
    unique(&particles)?;
    ensure!(
        particles[0].motion[0] == 100.5
            && particles[1].motion[0] == 101.5
            && particles.iter().all(|p| p.motion[2].abs() < 0.0001),
        "head-on swap was accepted: {particles:?}"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 2, "cycle rejection lost particles");
    println!("GPU EXCLUSION CYCLE PASS: head-on swaps are rejected with normal velocity stopped");
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut ring = Vec::new();
    for x in 100..111 {
        ring.push([x as f32 + 0.5, 150.5, 60.0, 0.0]);
    }
    for y in 150..156 {
        ring.push([111.5, y as f32 + 0.5, 0.0, 60.0]);
    }
    for x in (101..112).rev() {
        ring.push([x as f32 + 0.5, 156.5, -60.0, 0.0]);
    }
    for y in (151..157).rev() {
        ring.push([100.5, y as f32 + 0.5, 0.0, -60.0]);
    }
    for (i, p) in ring.iter().enumerate() {
        enqueue(&mut s, p[0], p[1], p[2], p[3] + cancel, 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let cycle = read(g, 34)?;
    unique(&cycle)?;
    ensure!(
        cycle
            .iter()
            .zip(ring)
            .all(|(p, old)| p.motion[..2] == old[..2]),
        "crowded cycle passed raster dependencies"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 34, "crowded cycle lost mass");
    println!(
        "GPU EXCLUSION DENSE CYCLE PASS: thirty-four-way occupied cycle remains blocked above the closed-island limit"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    enqueue(&mut s, 100.5, 150.5, 60.0, cancel, 1)?;
    enqueue(&mut s, 101.5, 150.5, 0.0, cancel, 2)?;
    steps(g, &mut s, 1, true)?;
    let particles = read(g, 2)?;
    unique(&particles)?;
    ensure!(
        particles[0].motion[0] == 100.5 && particles[1].motion[0] == 101.5,
        "a lower ticket displaced a source-cell stayer"
    );
    drain(g, &mut s)?;
    println!(
        "GPU EXCLUSION STAYER PASS: an occupied source cell has precedence over incoming claims"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    // Above the exact collinear solver limit: keep testing raster rejection.
    for i in 0..33 {
        enqueue(
            &mut s,
            100.5 + i as f32,
            150.5,
            if i == 32 { 0.0 } else { 60.0 },
            cancel,
            1 + i,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let blocked = read(g, 33)?;
    unique(&blocked)?;
    ensure!(
        blocked
            .iter()
            .enumerate()
            .all(|(i, p)| p.motion[0] == 100.5 + i as f32 && p.motion[2] == 0.0),
        "blocked front did not reject the whole dependency chain"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 33, "blocked chain lost material");
    println!(
        "GPU EXCLUSION BLOCK PASS: a stationary front blocks 33-member raster chain without overlap"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..20 {
        enqueue(&mut s, 160.5, 236.5 + i as f32, 0.0, 60.0 + cancel, 100 + i)?;
    }
    steps(g, &mut s, 1, true)?;
    let column = read(g, 20)?;
    unique(&column)?;
    ensure!(
        column[..18].iter().all(|p| p.motion[2].abs() > 1.0),
        "exposed peer-supported column did not yield sideways"
    );
    drain(g, &mut s)?;
    ensure!(
        s.grains.len() + usize::from(s.world.get(160, 255) == Some(4)) == 20,
        "peer-supported slope lost material"
    );
    println!(
        "GPU EXCLUSION REPOSE PASS: peer-supported grains yield sideways without waiting for CPU layers"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let bench = std::env::args().any(|a| a == "--gpu-grain-contact-bench");
    let n = if bench {
        strata_native::gpu_grains::CAPACITY
    } else {
        8192
    };
    for i in 0..n {
        let row = i / 256;
        let column = i % 256;
        let x = 60 + if row % 2 == 0 { column } else { 255 - column };
        let y = 110 + row;
        let (vx, vy) = if column == 255 {
            (0.0, 60.0 + cancel)
        } else {
            (if row % 2 == 0 { 60.0 } else { -60.0 }, cancel)
        };
        enqueue(
            &mut s,
            x as f32 + 0.5,
            y as f32 + 0.5,
            vx,
            vy,
            10000 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let particles = read(g, n)?;
    unique(&particles)?;
    for (i, p) in particles.iter().enumerate() {
        let row = i / 256;
        let column = i % 256;
        let x = 60 + if row % 2 == 0 { column } else { 255 - column };
        let y = 110 + row;
        let expected = if column == 255 {
            (x, y + 1)
        } else {
            (if row % 2 == 0 { x + 1 } else { x - 1 }, y)
        };
        ensure!(
            (p.motion[0].floor() as usize, p.motion[1].floor() as usize) == expected,
            "long moving chain stopped at slot {i}: {:?}, expected {:?}",
            p.motion,
            expected
        );
    }
    ensure!(
        s.gpu_grains.leases.len() == n && s.gpu_grains.returned == 0,
        "moving chain fell back to CPU"
    );
    if bench {
        time_step(g, &mut s, &particles, "GPU EXCLUSION BENCH")?;
    }
    drain(g, &mut s)?;
    ensure!(s.grains.len() == n, "chain checkpoint lost material");
    println!(
        "GPU EXCLUSION CHAIN PASS: all {n} linked grains move without sequential propagation, overlap or CPU fallback"
    );
    Ok(())
}

pub fn benchmark() -> Result<()> {
    let mut g = pollster::block_on(Renderer::new(None))?;
    run(&mut g)?;
    crate::gpu_pair_checks::benchmark(&mut g)?;
    crate::gpu_island_checks::benchmark(&mut g)?;
    crate::gpu_chain_checks::benchmark(&mut g)?;
    crate::gpu_cluster_checks::benchmark(&mut g)?;
    crate::gpu_group_checks::benchmark(&mut g)?;
    crate::gpu_pinned_path_checks::benchmark(&mut g)
}
pub(super) fn time_step(
    g: &mut Renderer,
    s: &mut Simulation,
    initial: &[Particle],
    label: &str,
) -> Result<()> {
    let mut times = Vec::new();
    let initial_steps = g.environment.grains.as_ref().unwrap().steps;
    for sample in 0..24 {
        s.tick += 1;
        let gpu = g.environment.grains.as_mut().unwrap();
        gpu.prepare(s, &[])?;
        g.queue
            .write_buffer(&gpu.backend.states, 0, bytemuck::cast_slice(initial));
        // Reset/upload outside the timed region. No per-step particle readback.
        g.queue.submit([]);
        g.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        let started = std::time::Instant::now();
        let mut encoder = g.device.create_command_encoder(&Default::default());
        gpu.encode(&mut encoder);
        g.queue.submit([encoder.finish()]);
        g.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        if sample >= 4 {
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let final_state = read(g, initial.len())?;
    ensure!(
        g.environment.grains.as_ref().unwrap().steps == initial_steps + 24,
        "benchmark skipped GPU steps"
    );
    unique(&final_state)?;
    ensure!(
        final_state
            .iter()
            .zip(initial)
            .all(|(p, old)| p.meta[1] == old.meta[1]
                && if old.meta[2] & 65536 != 0 {
                    p.meta == old.meta && p.motion == old.motion
                } else {
                    p.meta[2] & 65536 == 0
                }),
        "benchmark changed held ownership/state or created pending CPU-return particles"
    );
    times.sort_by(f64::total_cmp);
    println!(
        "{label}: {} slots, 20 samples after 4 warmups; median {:.3} ms, p95 {:.3} ms, max {:.3} ms; collision/CCD/exclusion/submit/wait, no readback; not frame FPS",
        initial.len(),
        times[10],
        times[18],
        times[19]
    );
    Ok(())
}
