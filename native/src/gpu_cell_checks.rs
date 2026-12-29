//! Native GPU proposal/compaction and live-cell regression checks.
use crate::{
    gpu_grains_checks::{count, drain, setup, steps},
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::engine::gpu_cell_release::{CellParams, CellPolicy, GpuCellRelease};
use wgpu::util::DeviceExt;
pub fn run(g: &mut Renderer) -> Result<()> {
    compaction(g)?;
    g.reset_world(0);
    let mut s = setup();
    for x in 120..136 {
        s.world.set(x, 180, 4);
    }
    g.advance_environment(&mut s)?;
    steps(g, &mut s, 4, true)?;
    ensure!(
        s.gpu_grains.cells.released == 16 && s.grains.is_empty() && count(&s) == 16,
        "hanging row was not transferred exactly once through GPU cells: released={} count={} CPU={}",
        s.gpu_grains.cells.released,
        count(&s),
        s.grains.len()
    );
    ensure!(
        (120..136).all(|x| s.world.get(x, 180) == Some(0)),
        "GPU row remained at chunk seam"
    );
    drain(g, &mut s)?;
    ensure!(count(&s) == 16, "checkpoint changed released cells");
    println!(
        "GPU CELLS SEAM PASS: 16 source cells across x=127/128 become GPU grains exactly once"
    );

    g.reset_world(0);
    let mut stale = setup();
    for x in 120..136 {
        stale.world.set(x, 180, 4);
    }
    g.advance_environment(&mut stale)?;
    steps(g, &mut stale, 2, true)?;
    for x in 110..146 {
        stale.world.set(x, 181, 2);
    }
    steps(g, &mut stale, 2, true)?;
    ensure!(
        stale.gpu_grains.cells.released == 0
            && count(&stale) == 16
            && stale.gpu_grains.cells.rejected >= 16,
        "changed support was ignored by GPU-cell confirmation"
    );
    drain(g, &mut stale)?;
    println!(
        "GPU CELLS STALE PASS: rebuilt support cancels pending release without subtracting source cells"
    );
    g.reset_world(0);
    let mut pending = setup();
    for x in 120..136 {
        pending.world.set(x, 180, 4);
    }
    g.advance_environment(&mut pending)?;
    steps(g, &mut pending, 2, true)?;
    drain(g, &mut pending)?;
    ensure!(
        pending.gpu_grains.cells.released == 0
            && pending.grains.is_empty()
            && count(&pending) == 16
            && (120..136).all(|x| pending.world.get(x, 180) == Some(4)),
        "checkpoint applied unconfirmed cell removals"
    );
    let snapshot = strata_native::save::Snapshot::capture(&pending)?;
    let bytes = serde_json::to_vec(&snapshot)?;
    let restored = serde_json::from_slice::<strata_native::save::Snapshot>(&bytes)?.restore()?;
    ensure!(
        count(&restored) == 16,
        "pending-cell snapshot lost material"
    );
    println!(
        "GPU CELLS CHECKPOINT PASS: pending proposals are discarded, original world cells survive restore"
    );
    // A long offscreen interval must not turn deferred work into permanent sleep.
    pending.tick += 120;
    pending.gpu_grains.enabled = true;
    g.reset_world(pending.tick);
    g.advance_environment(&mut pending)?;
    steps(g, &mut pending, 4, true)?;
    ensure!(
        pending.gpu_grains.cells.released == 16 && count(&pending) == 16,
        "deferred cells slept permanently after a delayed return"
    );
    drain(g, &mut pending)?;

    g.reset_world(0);
    let mut sleep = setup();
    for y in 220..256 {
        for x in 0..768 {
            sleep.world.set(x, y, 4);
        }
    }
    let n = count(&sleep);
    g.advance_environment(&mut sleep)?;
    steps(g, &mut sleep, 40, true)?;
    let scanned = g.environment.grains.as_ref().unwrap().cells.steps;
    steps(g, &mut sleep, 20, true)?;
    ensure!(
        g.environment.grains.as_ref().unwrap().cells.steps == scanned
            && sleep.gpu_grains.cells.released == 0
            && count(&sleep) == n,
        "stable heap never slept or lost material"
    );
    for y in 256..272 {
        for x in 200..208 {
            sleep.world.set(x, y, 0);
        }
    }
    steps(g, &mut sleep, 8, true)?;
    ensure!(
        sleep.gpu_grains.cells.released > 0
            && g.environment.grains.as_ref().unwrap().cells.steps > scanned
            && count(&sleep) == n,
        "support edit did not wake GPU heaps conservatively"
    );
    drain(g, &mut sleep)?;
    ensure!(count(&sleep) == n, "woken heap checkpoint lost material");
    println!(
        "GPU CELLS SLEEP PASS: {n} settled cells stop dispatches; a support edit wakes only active work"
    );

    g.reset_world(0);
    let mut overflow = setup();
    for y in (100..200).step_by(2) {
        for x in 100..200 {
            overflow.world.set(x, y, 4);
        }
    }
    g.advance_environment(&mut overflow)?;
    steps(g, &mut overflow, 4, true)?;
    ensure!(
        overflow.gpu_grains.cells.overflow > 0
            && overflow.gpu_grains.cells.released == 4095
            && count(&overflow) == 5000,
        "bounded GPU event prefix lost mass or was not used: overflow={} released={} count={}",
        overflow.gpu_grains.cells.overflow,
        overflow.gpu_grains.cells.released,
        count(&overflow)
    );
    drain(g, &mut overflow)?;
    ensure!(
        count(&overflow) == 5000,
        "overflow checkpoint lost source cells"
    );
    println!(
        "GPU CELLS OVERFLOW PASS: 4095 deterministic releases, deferred sources intact, exact 5000 units"
    );
    let mut original = setup();
    for y in (150..158).step_by(2) {
        for x in 120..184 {
            original.world.set(x, y, 4);
        }
    }
    let snapshot = serde_json::to_vec(&strata_native::save::Snapshot::capture(&original)?)?;
    let mut results = Vec::new();
    for wait_each in [true, false] {
        let mut s =
            serde_json::from_slice::<strata_native::save::Snapshot>(&snapshot)?.restore()?;
        s.gpu_grains.enabled = true;
        g.reset_world(s.tick);
        g.advance_environment(&mut s)?;
        steps(g, &mut s, 120, wait_each)?;
        drain(g, &mut s)?;
        ensure!(
            count(&s) == 256 && s.gpu_grains.cells.released > 0,
            "cell replay lost material or never used GPU releases"
        );
        let mut cells = Vec::new();
        for (&(cx, cy), c) in &s.world.chunks {
            for (i, m) in c.cells.iter().enumerate() {
                if *m == 4 {
                    cells.push((cx * 128 + (i % 128) as i32, cy * 128 + (i / 128) as i32));
                }
            }
        }
        cells.sort_unstable();
        let mut grains: Vec<_> = s
            .grains
            .iter()
            .map(|g| {
                (
                    g.seed,
                    [g.x.to_bits(), g.y.to_bits(), g.vx.to_bits(), g.vy.to_bits()],
                )
            })
            .collect();
        grains.sort_unstable();
        results.push((cells, grains));
    }
    ensure!(
        results[0] == results[1],
        "GPU cell evolution depends on polling frequency"
    );
    println!(
        "GPU CELLS REPLAY PASS: early/late readback is byte-identical for collapsing cells, exact 256 units"
    );
    Ok(())
}
fn compaction(g: &Renderer) -> Result<()> {
    let device = &g.device;
    let queue = &g.queue;
    let mut data = vec![0u32; 96 * 64];
    let index = |x: i32, y: i32| ((y - 96) * 96 + x - 96) as usize;
    let grid = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cell release fixture"),
        contents: bytemuck::cast_slice(&data),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });
    let mut policies = [CellPolicy {
        enabled: 0,
        depth: 0,
        period: 1,
        diagonal: 0,
    }; 256];
    policies[9] = CellPolicy {
        enabled: 1,
        depth: 2,
        period: 4,
        diagonal: 1,
    };
    let mut backend = GpuCellRelease::new(device, &grid, &policies, 16 * 16, 16)?;
    let active = [1u32; 224];
    let params = |tick: u64| CellParams {
        grid: [96, 96, 96, 64],
        rect: [120, 120, 16, 16],
        tiles: [3, 3, 2, 2],
        step: [tick as u32, 1, 0, 0],
    };
    for y in (120..136).step_by(2) {
        for x in 120..136 {
            data[index(x, y)] = 9;
        }
    }
    queue.write_buffer(&grid, 0, bytemuck::cast_slice(&data));
    let mut previous = None;
    for tick in [2, 4] {
        backend.prepare(queue, params(tick), &active, tick)?;
        let mut e = device.create_command_encoder(&Default::default());
        backend.encode(&mut e);
        queue.submit([e.finish()]);
        #[cfg(debug_assertions)]
        if tick == 4 {
            backend.inject_readback_failure();
        }
        backend.request(device, queue);
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        let mut result = backend.collect(tick + 2, true);
        if tick == 4 && cfg!(debug_assertions) {
            ensure!(
                result.is_err(),
                "cell readback fault injection was not exercised"
            );
            for _ in 0..3 {
                result = backend.collect(tick + 2, true);
                if result.as_ref().is_ok_and(|p| !p.is_empty()) {
                    break;
                }
                device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(30)),
                })?;
            }
        }
        let records = result?.pop().unwrap().1;
        ensure!(
            records.len() == 16 && records[15].meta[2] == 4,
            "overflow marker/count is invalid"
        );
        for (i, p) in records[..15].iter().enumerate() {
            ensure!(
                p.motion[..2] == [120.0 + i as f32, 134.0] && p.meta[0] == 9 && p.meta[2] == 1,
                "compacted prefix is not stable bottom-up order"
            );
        }
        if let Some(old) = previous {
            ensure!(old == records, "GPU compaction depends on execution order");
        }
        previous = Some(records);
    }
    let scans = backend.steps;
    backend.prepare(queue, params(6), &[0; 224], 6)?;
    ensure!(
        !backend.will_encode() && backend.steps == scans,
        "sleeping cells scheduled a compute pass"
    );
    // A one-pixel diagonal opening with a closed deeper row must respect period.
    data.fill(0);
    data[index(128, 127)] = 9;
    data[index(128, 128)] = 2;
    for x in 120..136 {
        data[index(x, 129)] = 2;
    }
    queue.write_buffer(&grid, 0, bytemuck::cast_slice(&data));
    for tick in [6, 8] {
        backend.prepare(queue, params(tick), &active, tick)?;
        let mut e = device.create_command_encoder(&Default::default());
        backend.encode(&mut e);
        queue.submit([e.finish()]);
        backend.request(device, queue);
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        let records = backend.collect(tick + 2, true)?.pop().unwrap().1;
        if tick == 6 {
            ensure!(records.is_empty(), "cell period was ignored");
        } else {
            ensure!(
                records.len() == 1
                    && records[0].motion[..2] == [128.0, 127.0]
                    && records[0].meta[2] == 3
                    && records[0].motion[2] == 1.0,
                "diagonal cell rule failed"
            );
        }
    }
    // An unresident neighbour is a barrier, never a free destination.
    data.fill(u32::MAX);
    data[index(128, 127)] = 9;
    queue.write_buffer(&grid, 0, bytemuck::cast_slice(&data));
    backend.prepare(queue, params(10), &active, 10)?;
    let mut e = device.create_command_encoder(&Default::default());
    backend.encode(&mut e);
    queue.submit([e.finish()]);
    backend.request(device, queue);
    device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(30)),
    })?;
    ensure!(
        backend.collect(12, true)?.pop().unwrap().1.is_empty(),
        "unknown cells were treated as air"
    );
    println!(
        "GPU CELLS BACKEND PASS: generic material 9, stable compaction/overflow, period, sleep and unknown boundaries"
    );
    Ok(())
}
