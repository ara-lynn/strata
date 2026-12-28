//! Regressions and paired measurements for the state/environment refactoring.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use strata_native::{
    physics::{BodyKind, Physics},
    simulation::Simulation,
    world::World,
};
pub(crate) fn scene(tick: u64) -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.tick = tick;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 40..360 {
        s.world.set(x, 280, 2);
    }
    for y in 120..280 {
        for x in [40, 359] {
            s.world.set(x, y, 2);
        }
    }
    for y in 170..280 {
        for x in 41..359 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    s
}
fn wait(gpu: &Renderer) -> Result<()> {
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    Ok(())
}
fn volume_state(s: &Simulation) -> Vec<((i32, i32), Vec<u32>)> {
    let mut v: Vec<_> = s
        .world
        .chunks
        .iter()
        .map(|(&k, c)| (k, c.water.iter().map(|w| w.to_bits()).collect()))
        .collect();
    v.sort_by_key(|v| v.0);
    v
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene(101);
    let original = volume_state(&s);
    gpu.reset_world(s.tick);
    let prepared = gpu.body_preparations;
    gpu.prepare_with_environment(&mut s, [200.0, 180.0], 0.0)?;
    ensure!(
        gpu.body_preparations == prepared + 1,
        "body snapshot prepared more than once"
    );
    gpu.prepare(&s, [200.0, 180.0], 0.0)?;
    ensure!(
        gpu.body_preparations == prepared + 1,
        "presentation rebuilt the body snapshot"
    );
    println!("PASS body snapshot: one synchronization, presentation reuses uploaded data");
    let shared = s.world.chunks.shared(&(0, 0)).unwrap();
    gpu.synchronize_environment(&mut s)?;
    ensure!(
        s.world.chunks.is_current(&(0, 0), &shared),
        "clean terrain synchronization copied an immutable chunk"
    );
    println!(
        "PASS clean terrain: synchronization retains shared chunk versions without copy-on-write"
    );
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut s.world)?;
    ensure!(
        original == volume_state(&s),
        "paused restore advanced water without a CPU step"
    );
    println!("PASS paused restore: exact water bytes at saved tick 101");
    gpu.reset_world(s.tick);
    gpu.prepare_with_environment(&mut s, [200.0, 180.0], 0.0)?;
    #[cfg(debug_assertions)]
    {
        gpu.environment.water.fail_next_checkpoint = true;
        ensure!(
            gpu.environment
                .water
                .flush(&gpu.device, &gpu.queue, &mut s.world)
                .is_err(),
            "readback fault was not injected"
        );
        ensure!(
            !gpu.environment.water.checkpoint_ready(),
            "failed readback was falsely marked ready"
        );
        let edits: Vec<_> = s
            .world
            .chunks
            .iter()
            .map(|(&key, _)| (key.0 * 128, key.1 * 128))
            .collect();
        for &(x, y) in &edits {
            let key = World::location(x, y).0;
            s.world.chunks.get_mut(&key).unwrap().water[0] = 0.375;
        }
        gpu.environment
            .water
            .editor_upload(&gpu.queue, &s.world, &edits);
        let edited = volume_state(&s);
        gpu.environment
            .water
            .flush(&gpu.device, &gpu.queue, &mut s.world)?;
        ensure!(
            gpu.environment.water.checkpoint_ready(),
            "retry remained stuck"
        );
        ensure!(
            edited == volume_state(&s),
            "retry lost edits made after the readback error"
        );
        println!(
            "PASS checkpoint fault: retained bytes remapped, retry completed, later edits preserved"
        );
    }
    gpu.reset_world(0);
    s = scene(0);
    s.physics.spawn(BodyKind::Crate, 120.0, 170.0).unwrap();
    let before = gpu.environment.water.feedback_requests;
    for tick in (101..125).step_by(2) {
        s.tick = tick;
        gpu.prepare_with_environment(&mut s, [200.0, 180.0], 0.0)?;
        wait(&gpu)?;
    }
    ensure!(
        gpu.environment.water.feedback_requests - before == 12,
        "odd ticks skipped buoyancy: {}",
        gpu.environment.water.feedback_requests - before
    );
    println!("PASS elapsed hydro schedule: 12 updates on 12 odd ticks");
    let mut results = Vec::new();
    for render_each in [false, true] {
        gpu.reset_world(0);
        let mut s = scene(0);
        for tick in 1..=8 {
            s.tick = tick;
            gpu.advance_environment(&mut s)?;
            if render_each {
                let _ = capture::read_frame(&mut gpu, &mut s, [200.0, 180.0])?;
            }
        }
        if !render_each {
            let _ = capture::read_frame(&mut gpu, &mut s, [200.0, 180.0])?;
        }
        gpu.environment
            .water
            .flush(&gpu.device, &gpu.queue, &mut s.world)?;
        results.push(volume_state(&s));
    }
    ensure!(
        results[0] == results[1],
        "water depends on presentation cadence"
    );
    println!("PASS cadence: 8 fixed ticks, 1 vs 8 rendered frames, exact liquid state");
    gpu.reset_world(100);
    let mut one = scene(100);
    let before = capture::read_frame(&mut gpu, &mut one, [200.0, 180.0])?;
    one.world.set(110, 100, 8);
    let after = capture::read_frame(&mut gpu, &mut one, [200.0, 180.0])?;
    ensure!(
        gpu.terrain_upload_bytes == 16,
        "one cell uploaded {} bytes",
        gpu.terrain_upload_bytes
    );
    let at = (100 * 2 * 800 + 110 * 2) * 3;
    ensure!(
        before[at..at + 3] != after[at..at + 3],
        "partial terrain upload did not reach the GPU"
    );
    println!("PASS dirty upload: one material cell, 16 bytes, changed GPU image");
    let mut coupled = Vec::new();
    for render_each in [false, true] {
        gpu.reset_world(0);
        let mut model = scene(0);
        let id = model.physics.spawn(BodyKind::Crate, 120.0, 140.0).unwrap();
        for step in 0..60 {
            while !gpu.environment_ready(&mut model)? {
                wait(&gpu)?;
            }
            model.step(
                &strata_native::simulation::Input::default(),
                [200.0, 180.0],
                1.0 / 60.0,
            );
            gpu.advance_environment(&mut model)?;
            if render_each || step == 59 {
                let _ = capture::read_frame(&mut gpu, &mut model, [200.0, 180.0])?;
            }
        }
        gpu.environment
            .water
            .flush(&gpu.device, &gpu.queue, &mut model.world)?;
        coupled.push((model.physics.saved_prop(id).unwrap(), volume_state(&model)));
    }
    ensure!(
        coupled[0].0.position == coupled[1].0.position
            && coupled[0].0.velocity == coupled[1].0.velocity
            && coupled[0].1 == coupled[1].1,
        "coupled physics depends on render cadence: {:?} vs {:?}",
        coupled[0].0.position,
        coupled[1].0.position
    );
    println!(
        "PASS coupled cadence: 60 fixed ticks, 1 vs 60 frames, exact body position/velocity and liquid"
    );
    parity(&mut gpu)?;
    Ok(())
}
fn hydro(gpu: &mut Renderer, serial: bool) -> Result<[f32; 2]> {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    gpu.environment.water.diagnostic_hydro(&mut encoder, serial);
    gpu.queue.submit([encoder.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &gpu.environment.water.hydro, 16)?;
    Ok([
        f32::from_le_bytes(bytes[0..4].try_into().unwrap()),
        f32::from_le_bytes(bytes[4..8].try_into().unwrap()),
    ])
}
fn body(s: &mut Simulation, w: usize, h: usize, y: f32, angle: f32) -> u32 {
    let r = strata_native::fracture::Raster {
        width: w,
        height: h,
        origin: [200 - w as i32 / 2, y as i32 - h as i32 / 2],
        cells: vec![2; w * h],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    let id = s.physics.spawn_raster(r).unwrap();
    let prop = s.physics.props.iter().find(|p| p.id == id).unwrap();
    s.physics.scene.bodies[prop.handle].set_rotation(rapier2d::prelude::Rotation::new(angle), true);
    id
}
fn parity(gpu: &mut Renderer) -> Result<()> {
    for angle in [0.0, 0.35, 1.2] {
        gpu.reset_world(100);
        let mut s = scene(100);
        let id = body(&mut s, 80, 60, 170.0, angle);
        let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        s.physics.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::ZERO, true);
        gpu.synchronize_environment(&mut s)?;
        let a = hydro(gpu, true)?;
        let b = hydro(gpu, false)?;
        for axis in 0..2 {
            ensure!(
                (a[axis] - b[axis]).abs() <= 0.05 + a[axis].abs() * 0.0002,
                "hydro mismatch angle {angle}: {a:?} vs {b:?}"
            );
        }
        ensure!(b[0] > 0.0, "wet fixture had no immersion");
    }
    println!("PASS hydro parity: serial vs parallel, 3 rotations, unchanged sample footprint");
    Ok(())
}
pub fn bench() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    println!(
        "Adapter: {}; paired hydro dispatch + submit + GPU wait, dry and wet scenes, median of 7",
        gpu.adapter_name
    );
    for wet in [false, true] {
        for (w, h) in [(80.0, 80.0), (160.0, 110.0), (240.0, 220.0), (256.0, 240.0)] {
            gpu.reset_world(100);
            let mut s = scene(100);
            for c in s.world.chunks.values_mut() {
                c.water.fill(if wet { 1.0 } else { 0.0 });
            }
            body(&mut s, w as usize, h as usize, 150.0, 0.0);
            gpu.synchronize_environment(&mut s)?;
            let mut medians = Vec::new();
            for serial in [true, false] {
                let _ = hydro(&mut gpu, serial)?;
                let mut times = Vec::new();
                for _ in 0..7 {
                    let start = Instant::now();
                    let mut e = gpu.device.create_command_encoder(&Default::default());
                    gpu.environment.water.diagnostic_hydro(&mut e, serial);
                    gpu.queue.submit([e.finish()]);
                    wait(&gpu)?;
                    times.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(f64::total_cmp);
                medians.push(times[3]);
            }
            println!(
                "{} {w:.0}x{h:.0}: serial {:.3} ms; parallel {:.3} ms; {:.1}x",
                if wet { "wet" } else { "dry" },
                medians[0],
                medians[1],
                medians[0] / medians[1]
            );
        }
    }
    Ok(())
}

/// CPU-only checkpoint preparation measurement, separate from GPU timings.
pub fn state_bench() -> Result<()> {
    let mut s = scene(0);
    s.world.chunks.clear();
    for cy in 9..13 {
        for cx in 0..128 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let mut immediate = Vec::new();
    let mut deferred = Vec::new();
    for _ in 0..15 {
        let t = Instant::now();
        std::hint::black_box(strata_native::save::Snapshot::capture(&s)?);
        immediate.push(t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        let frozen = strata_native::save::Snapshot::capture_deferred(&s)?;
        deferred.push(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(frozen.finish()?);
    }
    immediate.sort_by(f64::total_cmp);
    deferred.sort_by(f64::total_cmp);
    println!(
        "512 modified chunks; main-thread synchronous packing: median {:.3} ms, p95 {:.3} ms; immutable preparation: median {:.3} ms, p95 {:.3} ms; packing moved to worker",
        immediate[7], immediate[14], deferred[7], deferred[14]
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    while s.world.chunks.len() > 160 && Instant::now() < deadline {
        s.world.stream([0.0, 1000.0]);
        std::thread::yield_now();
    }
    ensure!(
        s.world.archive_error.is_none(),
        "world archive error: {:?}",
        s.world.archive_error
    );
    ensure!(
        s.world.chunks.len() <= 160,
        "cold resident cache failed to drain: {}",
        s.world.chunks.len()
    );
    let raw_bytes: usize = s
        .world
        .chunks
        .values()
        .map(|c| c.cells.len() + c.background.len() + c.anchors.len() + c.water.len() * 4)
        .sum();
    println!(
        "Resident cache after streaming: {} chunks, {:.2} MiB primary arrays; cold edits remain in the temporary disk archive",
        s.world.chunks.len(),
        raw_bytes as f64 / 1048576.0
    );
    Ok(())
}
