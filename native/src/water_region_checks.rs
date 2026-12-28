//! Exact GPU comparisons for current-region activity after visiting a wet region.
use crate::{audit_checks, capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{simulation::Simulation, world::World};
fn scene(case: usize) -> Simulation {
    let mut s = audit_checks::scene(137);
    for cy in 0..3 {
        for cx in 4..8 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.background.fill(0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    // A sealed pool stays resident to the left even while the current region is dry.
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    for y in 120..281 {
        s.world.set(250, y, 2);
    }
    if matches!(case, 1 | 5) {
        let (k, i) = World::location(if case == 1 { 351 } else { 200 }, 200);
        if case == 1 {
            let mut m = vec![0; 128 * 128 * 2];
            m[i] = 22.0f32.to_bits();
            s.world.water_momentum.insert(k, m);
        } else {
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0 / 4096.0;
        }
    } else {
        for y in 170..280 {
            for x in 41..250 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
    }
    s
}
fn fields(gpu: &Renderer) -> Result<Vec<u8>> {
    capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        64 * 128 * 128 * 4 * 5,
    )
}
fn command(gpu: &Renderer) -> Result<u32> {
    let (buffer, offset) = gpu.environment.water.diagnostic_activity();
    let bytes = capture::read_storage_range(&gpu.device, &gpu.queue, buffer, offset, 4)?;
    Ok(u32::from_le_bytes(bytes[..4].try_into().unwrap()))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    synthetic_grid(&gpu)?;
    for serialized in [false, true] {
        for case in 0..6 {
            let mut reference = Vec::new();
            for (run, old) in [true, true, false].into_iter().enumerate() {
                gpu.reset_world(137);
                gpu.environment.water.reference_region_water_steps = old;
                let mut s = scene(case);
                for n in 0..24 {
                    s.tick = 137 + n + if case == 4 && n >= 8 { 7 } else { 0 };
                    if case != 5 {
                        s.camera = [if (8..16).contains(&n) { 384.0 } else { 0.0 }, 0.0];
                    }
                    if case == 2 && n == 10 {
                        s.water_pours.push([520, 270, 2, 400]);
                    }
                    if case == 3 && n == 8 {
                        // Poisoned wet CPU checkpoint remains untouched; only GPU state is drained.
                        let mut e = gpu.device.create_command_encoder(&Default::default());
                        e.clear_buffer(&gpu.environment.water.buffer, 0, Some(1048576 * 4));
                        gpu.queue.submit([e.finish()]);
                        let (k, i) = World::location(520, 200);
                        let slot = (k.1.rem_euclid(8) * 8 + k.0.rem_euclid(8)) as usize;
                        gpu.queue.write_buffer(
                            &gpu.environment.water.buffer,
                            ((3 * 1048576 + slot * 16384 + i) * 4) as u64,
                            &1.0f32.to_bits().to_le_bytes(),
                        );
                    }
                    gpu.advance_environment(&mut s)?;
                    gpu.advance_environment(&mut s)?;
                    let observed = if serialized || matches!(n, 8 | 10 | 15 | 23) {
                        command(&gpu)?
                    } else {
                        0
                    };
                    if !old {
                        if case == 0 && n == 15 {
                            ensure!(
                                observed == 0,
                                "dry view with resident wet pool did not sleep"
                            );
                        }
                        if case == 0 && n == 23 {
                            ensure!(observed == 1, "return to pool did not wake in same tick");
                        }
                        if case == 2 && n == 10 {
                            ensure!(observed == 1, "GPU pour was not included in activity");
                        }
                        if case == 3 && n == 8 {
                            ensure!(observed == 1, "wave-only state was ignored");
                        }
                        if case == 3 && n == 15 {
                            ensure!(
                                observed == 0,
                                "obsolete CPU checkpoint kept empty GPU region active"
                            );
                        }
                        if case == 5 && n == 15 {
                            ensure!(observed == 1, "one liquid unit was rounded away");
                        }
                    }
                    if n == 15 || n == 23 {
                        let state = (
                            fields(&gpu)?,
                            capture::read_storage(
                                &gpu.device,
                                &gpu.queue,
                                &gpu.environment.water.dynamic_mask,
                                64 * 128 * 128 * 4,
                            )?,
                            capture::read_storage(
                                &gpu.device,
                                &gpu.queue,
                                &gpu.environment.water.hydro,
                                ((crate::water::SPLASH_BASE + crate::water::SPLASH_COUNT * 2) * 16)
                                    as u64,
                            )?,
                        );
                        if run == 0 {
                            reference.push(state);
                        } else {
                            let expected = &reference[usize::from(n == 23)];
                            if state != *expected {
                                for (name, actual, want) in [
                                    ("fields", &state.0, &expected.0),
                                    ("mask", &state.1, &expected.1),
                                    ("hydro", &state.2, &expected.2),
                                ] {
                                    if let Some(at) =
                                        actual.iter().zip(want).position(|(a, b)| a != b)
                                    {
                                        let word = at / 4;
                                        let offset = word * 4;
                                        eprintln!(
                                            "REGION mismatch run={run} case={case} tick={n} {name} word={word} actual={} expected={}",
                                            u32::from_le_bytes(
                                                actual[offset..offset + 4].try_into().unwrap()
                                            ),
                                            u32::from_le_bytes(
                                                want[offset..offset + 4].try_into().unwrap()
                                            )
                                        );
                                    }
                                }
                            }
                            ensure!(
                                state == *expected,
                                "GPU regional state differs, case {case}, tick {n}"
                            );
                        }
                    }
                }
            }
            println!(
                "WATER REGION case {case}: exact five fields, mask and hydro, immediate activation"
            );
        }
    }
    gpu.environment.water.reference_region_water_steps = false;
    println!(
        "GPU WATER REGIONS PASS: resident wet pool outside view, return, momentum, wave-only state, GPU pour, one unit, poisoned CPU mirror, catch-up and pause"
    );
    Ok(())
}

pub fn bench() -> Result<()> {
    use std::time::{Duration, Instant};
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    println!(
        "WATER REGION BENCH {}: fixed ticks, environment submission + GPU wait, 16 warm + 64 measured, no render/UI",
        gpu.adapter_name
    );
    for (mode, name) in [
        "visited pool, dry current region",
        "wet pool",
        "single water unit",
        "dry stored momentum",
    ]
    .iter()
    .enumerate()
    {
        for old in [true, false] {
            gpu.reset_world(137);
            gpu.environment.water.reference_region_water_steps = old;
            let mut s = scene(match mode {
                2 => 5,
                3 => 1,
                _ => 0,
            });
            gpu.advance_environment(&mut s)?;
            if mode == 0 {
                s.camera = [384.0, 0.0];
            }
            let mut times = Vec::new();
            for n in 1..=80 {
                s.tick = 137 + n;
                let start = Instant::now();
                gpu.advance_environment(&mut s)?;
                gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(20)),
                })?;
                if n > 16 {
                    times.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{name}: reference={old} p50={:.3} p95={:.3} activity={}",
                times[32],
                times[60],
                command(&gpu)?
            );
        }
    }
    gpu.environment.water.reference_region_water_steps = false;
    Ok(())
}

// Engine-only layout: three planes, four-pixel chunks, non-water words, partial groups.
fn synthetic_grid(gpu: &Renderer) -> Result<()> {
    use strata_native::engine::gpu_activity::{GpuActivity, Query};
    let make = |size, usage| {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("synthetic activity regression"),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let data = make(
        256 * 3 * 4,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    );
    let tags = make(
        16 * 16,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    );
    let output = make(
        16,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
    );
    let tag_data: Vec<[i32; 4]> = (0..16).map(|n| [n % 4, n / 4, 1, 0]).collect();
    gpu.queue
        .write_buffer(&tags, 0, bytemuck::cast_slice(&tag_data));
    let mut query = GpuActivity::new(&gpu.device, &data, &tags, &output);
    for plane in 0..3 {
        for point in [[0, 0], [15, 14], [8, 7], [7, 8], [3, 3], [4, 4], [15, 15]] {
            let mut words = vec![0u32; 256 * 3];
            let slot = (point[1] / 4) * 4 + point[0] / 4;
            let at = slot * 16 + (point[1] % 4) * 4 + point[0] % 4;
            words[plane * 256 + at] = 1;
            gpu.queue
                .write_buffer(&data, 0, bytemuck::cast_slice(&words));
            query.prepare(
                &gpu.queue,
                Query {
                    rect: [-2, -3, 17, 15],
                    grid: [4, 4, 256, 3],
                    bounds: [16, 16, 0, 0],
                },
            );
            let mut e = gpu.device.create_command_encoder(&Default::default());
            query.encode(&mut e, &output);
            gpu.queue.submit([e.finish()]);
            let bytes = capture::read_storage(&gpu.device, &gpu.queue, &output, 4)?;
            ensure!(
                u32::from_le_bytes(bytes.try_into().unwrap()) == u32::from(point[1] < 15),
                "synthetic grid missed plane={plane} point={point:?}"
            );
        }
    }
    // Same physical slots, different world tags: old nonzero data must not count.
    query.prepare(
        &gpu.queue,
        Query {
            rect: [16, 0, 32, 16],
            grid: [4, 4, 256, 3],
            bounds: [32, 16, 0, 0],
        },
    );
    let mut e = gpu.device.create_command_encoder(&Default::default());
    query.encode(&mut e, &output);
    gpu.queue.submit([e.finish()]);
    ensure!(
        capture::read_storage(&gpu.device, &gpu.queue, &output, 4)? == [0; 4],
        "stale slot tags counted"
    );
    println!(
        "GPU GRID ACTIVITY PASS: synthetic three-plane layout, partial groups, bounds, tags and exact one-bit witnesses"
    );
    Ok(())
}
