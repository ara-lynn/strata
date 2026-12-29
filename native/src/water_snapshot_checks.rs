//! Compare all physical GPU state with full snapshots, including offscreen readers.
use crate::{audit_checks, capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use strata_native::{
    physics::{BodyKind, MAX_BODIES, PX},
    simulation::Simulation,
    world::World,
};
fn scene(case: usize) -> Simulation {
    let mut s = audit_checks::scene(137);
    if case == 0 {
        s.physics
            .spawn_custom(BodyKind::Crate, 360.0, 100.0, [256.0, 40.0])
            .unwrap();
    }
    if case == 1 {
        for c in s.world.chunks.values_mut() {
            c.water.fill(0.0);
        }
        for x in 41..359 {
            for y in if x == 201 { 93 } else { 96 }..280 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
        s.camera = [0.0, 128.0];
    }
    if case == 2 {
        for cy in 0..3 {
            for cx in 8..12 {
                let mut c = s.world.terrain.generate(cx, cy);
                c.cells.fill(0);
                c.water.fill(0.0);
                c.background.fill(0);
                c.anchors.fill(0);
                s.world.chunks.insert((cx, cy), c);
            }
        }
        for x in 1064..1384 {
            s.world.set(x, 280, 2);
        }
        for y in 120..281 {
            s.world.set(1064, y, 2);
            s.world.set(1383, y, 2);
        }
        for x in 1065..1383 {
            for y in 185..280 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
    }
    s
}
fn cell(x: i32, y: i32) -> usize {
    let (k, i) = World::location(x, y);
    (k.1.rem_euclid(8) * 8 + k.0.rem_euclid(8)) as usize * 16384 + i
}
fn state(gpu: &Renderer) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    Ok((
        capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            1048576 * 4 * 5,
        )?,
        capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.dynamic_mask,
            1048576 * 4,
        )?,
        capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.hydro,
            ((crate::water::SPLASH_BASE + crate::water::SPLASH_COUNT * 2) * 16) as u64,
        )?,
    ))
}
pub fn run() -> Result<()> {
    compare(false)
}
pub fn wave_reads() -> Result<()> {
    compare(true)
}
fn compare(reads: bool) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    generic_copy(&gpu)?;
    for case in 0..3 {
        let mut reference = Vec::new();
        for (run, full) in [true, true, false].into_iter().enumerate() {
            gpu.reset_world(137);
            gpu.environment.water.reference_full_snapshots = !reads && full;
            gpu.environment.water.reference_wave_reads = reads && full;
            let mut s = scene(case);
            gpu.advance_environment(&mut s)?;
            if case == 1 {
                gpu.queue.write_buffer(
                    &gpu.environment.water.buffer,
                    ((3 * 1048576 + cell(201, 87)) * 4) as u64,
                    &1.0f32.to_bits().to_le_bytes(),
                );
            }
            for n in 1..=16 {
                let next_tick = 137 + n + if n >= 12 { 7 } else { 0 };
                s.tick = next_tick - 1;
                while !gpu.environment_ready(&mut s)? {
                    gpu.device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_secs(20)),
                    })?;
                }
                s.tick = next_tick;
                match case {
                    0 => {
                        s.camera = [if n < 9 { 384.0 } else { 0.0 }, 0.0];
                        let handle = s.physics.props[0].handle;
                        let body = &mut s.physics.scene.bodies[handle];
                        let y = if n <= 8 {
                            152.0 + (n - 1) as f32 * 10.0
                        } else {
                            222.0 - (n - 8) as f32 * 5.0
                        };
                        body.set_translation(
                            rapier2d::prelude::Vector::new(360.0 / PX, y / PX),
                            false,
                        );
                        body.set_linvel(
                            rapier2d::prelude::Vector::new(
                                0.0,
                                if n <= 8 { 600.0 / PX } else { -300.0 / PX },
                            ),
                            false,
                        );
                    }
                    1 => s.camera[1] = if n < 9 { 128.0 } else { 0.0 },
                    2 => s.camera[0] = if (n / 4) % 2 == 0 { 0.0 } else { 1024.0 },
                    _ => unreachable!(),
                }
                if n == 7 {
                    s.water_pours.push([s.camera[0] as i32 + 180, 150, 2, 400]);
                }
                if n == 11 {
                    s.water_pours
                        .push([s.camera[0] as i32 + 210, 200, 3, -4096]);
                }
                gpu.advance_environment(&mut s)?;
                if n % 3 == 0 {
                    gpu.advance_environment(&mut s)?;
                }
                if n == 1 && case == 0 {
                    let q = capture::read_storage_range(
                        &gpu.device,
                        &gpu.queue,
                        &gpu.environment.water.hydro,
                        (MAX_BODIES * 16) as u64,
                        16,
                    )?;
                    ensure!(
                        f32::from_le_bytes(q[8..12].try_into().unwrap()) > 0.0,
                        "offscreen impact fixture did not trigger"
                    );
                }
                if n == 1 && case == 1 {
                    let q = capture::read_storage_range(
                        &gpu.device,
                        &gpu.queue,
                        &gpu.environment.water.buffer,
                        ((3 * 1048576 + cell(200, 96)) * 4) as u64,
                        4,
                    )?;
                    ensure!(
                        f32::from_le_bytes(q.try_into().unwrap()).abs() > 0.01,
                        "nine-pixel halo fixture did not trigger"
                    );
                }
                if n % 4 == 0 {
                    let actual = state(&gpu)?;
                    if run == 0 {
                        reference.push(actual);
                    } else {
                        let expected = &reference[(n / 4 - 1) as usize];
                        if actual != *expected {
                            for (name, a, b) in [
                                ("fields", &actual.0, &expected.0),
                                ("mask", &actual.1, &expected.1),
                                ("hydro", &actual.2, &expected.2),
                            ] {
                                if let Some(at) = a.iter().zip(b).position(|(x, y)| x != y) {
                                    eprintln!(
                                        "SNAPSHOT mismatch case={case} run={run} tick={n} {name} byte={at}"
                                    );
                                }
                            }
                        }
                        ensure!(
                            actual == *expected,
                            "regional snapshot changed physical GPU state"
                        );
                    }
                }
            }
        }
        println!(
            "WATER SNAPSHOT case {case}: exact five fields/mask/hydro, reads={reads}, two reference repeats"
        );
    }
    gpu.environment.water.reference_full_snapshots = false;
    gpu.environment.water.reference_wave_reads = false;
    println!(
        "GPU WATER SNAPSHOT PASS: offscreen swept hull, nine-pixel wave halo, slot reuse, catch-up and pause"
    );
    Ok(())
}
pub fn bench() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    println!(
        "WATER SNAPSHOT BENCH {}: environment + GPU wait, no render/UI, 16 warm + 64 measured",
        gpu.adapter_name
    );
    for (mode, name) in [
        "wet pool",
        "dry after pool",
        "upper water edge",
        "large hull",
    ]
    .iter()
    .enumerate()
    {
        for full in [true, false] {
            gpu.reset_world(137);
            gpu.environment.water.reference_full_snapshots = full;
            let mut s = scene(match mode {
                2 => 1,
                3 => 0,
                _ => 3,
            });
            gpu.advance_environment(&mut s)?;
            if mode == 1 {
                s.camera = [512.0, 0.0];
            }
            let bytes = gpu.environment.water.snapshot_bytes_copied;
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
            let traffic =
                (gpu.environment.water.snapshot_bytes_copied - bytes) as f64 / 80.0 / 1048576.0;
            println!(
                "{name}: full={full} p50={:.3} p95={:.3} snapshot_MiB_per_tick={traffic:.3}",
                times[32], times[60]
            );
        }
    }
    gpu.environment.water.reference_full_snapshots = false;
    Ok(())
}

fn generic_copy(gpu: &Renderer) -> Result<()> {
    use strata_native::engine::snapshot_ranges::{SlotRuns, tagged_slots};
    let words = 256 * 4 + 4;
    let source_words: Vec<u32> = (0..words)
        .map(|i| (i as u32).wrapping_mul(747796405) ^ 0x9137a52b)
        .collect();
    let mut expected = vec![0xa5a5a5a5u32; words];
    let make = |size, usage| {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("synthetic tagged copy"),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let source = make(
        (words * 4) as u64,
        wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    let destination = make(
        (words * 4) as u64,
        wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
    );
    let residents = [
        (0, [0, 0]),
        (1, [1, 0]),
        (2, [2, 0]),
        (3, [7, 0]),
        (4, [0, 1]),
        (6, [2, 1]),
        (7, [3, 1]),
        (8, [0, 2]),
        (9, [1, 2]),
        (10, [2, 2]),
        (11, [3, 2]),
        (12, [0, 3]),
        (13, [1, 3]),
        (14, [2, 3]),
        (15, [3, 3]),
    ];
    gpu.queue
        .write_buffer(&source, 0, bytemuck::cast_slice(&source_words));
    gpu.queue
        .write_buffer(&destination, 0, bytemuck::cast_slice(&expected));
    let queries = [
        ([-2, -1, 18, 15], 1usize, 2usize),
        ([4, 4, 12, 12], 0, 1),
        ([0, 0, 4, 4], 3, 1),
    ];
    let mut e = gpu.device.create_command_encoder(&Default::default());
    for (rect, first, count) in queries {
        let mask = tagged_slots(rect, 4, residents);
        for field in first..first + count {
            for (slot, n) in SlotRuns::new(mask) {
                let at = field * 256 + slot * 16;
                let size = n * 16;
                e.copy_buffer_to_buffer(
                    &source,
                    (at * 4) as u64,
                    &destination,
                    (at * 4) as u64,
                    (size * 4) as u64,
                );
            }
        }
        // Independent reference: enumerate every physical slot's logical cells.
        for (slot, key) in residents {
            let intersects = (0..16).any(|i| {
                let x = key[0] * 4 + i % 4;
                let y = key[1] * 4 + i / 4;
                x >= rect[0] && x < rect[2] && y >= rect[1] && y < rect[3]
            });
            if intersects {
                for field in first..first + count {
                    let at = field * 256 + slot * 16;
                    expected[at..at + 16].copy_from_slice(&source_words[at..at + 16]);
                }
            }
        }
    }
    gpu.queue.submit([e.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &destination, (words * 4) as u64)?;
    for (i, (actual, expected)) in bytes.as_chunks::<4>().0.iter().zip(expected).enumerate() {
        ensure!(
            u32::from_le_bytes(*actual) == expected,
            "generic slot copy differs at word {i}"
        );
    }
    println!(
        "GPU SLOT COPY PASS: selected fields/slots, negative rectangles, aliased keys, untouched slots and metadata"
    );
    Ok(())
}
