//! Exact comparisons and paired timings for GPU free-surface column heads.
use crate::{audit_checks, capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use strata_native::{
    physics::{BodyKind, PX},
    simulation::Simulation,
    world::World,
};
fn scene(case: usize) -> Simulation {
    let mut s = audit_checks::scene(137);
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    if case == 4 {
        for x in 41..359 {
            for y in 270..280 {
                wet(&mut s.world, x, y, 1.0);
            }
        }
        return s;
    }
    for x in 41..359 {
        let top = if case == 2 {
            160
        } else {
            170 + ((x as f32 * 0.071).sin() * 28.0) as i32
        };
        let capped = case == 1 && x % 64 < 32;
        if capped {
            s.world.set(x, 148, 2);
            for y in 149..158 {
                wet(&mut s.world, x, y, 1.0);
            }
        }
        let top = if capped { 159 + x % 17 * 2 } else { top };
        for y in top..280 {
            wet(
                &mut s.world,
                x,
                y,
                if case == 2 && y == top {
                    match x % 3 {
                        0 => 0.25,
                        1 => 0.5,
                        _ => 1.0,
                    }
                } else {
                    1.0
                },
            );
        }
    }
    if case == 2 {
        s.camera[1] = 176.0;
    }
    if case == 3 {
        for i in 0..5 {
            s.physics
                .spawn_custom(
                    BodyKind::Beam,
                    90.0 + i as f32 * 48.0,
                    180.0 + i as f32 * 11.0,
                    [40.0, 9.0],
                )
                .unwrap();
        }
    }
    s
}
fn wet(w: &mut World, x: i32, y: i32, fill: f32) {
    let (k, i) = World::location(x, y);
    w.chunks.get_mut(&k).unwrap().water[i] = fill;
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reference {
    ColumnCache,
    SurfaceSearch,
    WaveReads,
}
fn configure(gpu: &mut Renderer, mode: Reference, old: bool) {
    gpu.environment.water.reference_column_water_steps = mode == Reference::ColumnCache && old;
    gpu.environment.water.reference_serial_surface_search = mode == Reference::SurfaceSearch && old;
    gpu.environment.water.reference_wave_reads = mode == Reference::WaveReads && old;
}
pub fn run() -> Result<()> {
    compare(Reference::ColumnCache)
}
pub fn search() -> Result<()> {
    compare(Reference::SurfaceSearch)
}
pub fn wave_reads() -> Result<()> {
    compare(Reference::WaveReads)
}
fn compare(mode: Reference) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    repair_predicates(&gpu)?;
    for case in 0..6 {
        let mut reference = Vec::new();
        for (run, old) in [true, true, false].into_iter().enumerate() {
            gpu.reset_world(137);
            configure(&mut gpu, mode, old);
            let mut s = scene(case);
            for n in 1..=40 {
                let next_tick = 137 + n + if n >= 28 { 7 } else { 0 };
                // Match the fixed-step host contract before changing source geometry.
                s.tick = next_tick - 1;
                while !gpu.environment_ready(&mut s)? {
                    gpu.device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_secs(20)),
                    })?;
                }
                s.tick = next_tick;
                if case == 3 {
                    s.camera = [if n < 21 { 0.3 } else { 96.7 }, 16.4];
                    for (i, prop) in s.physics.props.iter().enumerate() {
                        let b = &mut s.physics.scene.bodies[prop.handle];
                        b.set_translation(
                            rapier2d::prelude::Vector::new(
                                (90.0 + i as f32 * 48.0 + n as f32 * 0.4) / PX,
                                (180.0 + i as f32 * 11.0) / PX,
                            ),
                            false,
                        );
                        b.set_rotation(
                            rapier2d::prelude::Rotation::new(n as f32 * 0.027 + i as f32 * 0.23),
                            false,
                        );
                        b.set_linvel(rapier2d::prelude::Vector::new(1.0, 4.0), false);
                    }
                }
                if case == 5 && n == 8 {
                    let mut e = gpu.device.create_command_encoder(&Default::default());
                    e.clear_buffer(&gpu.environment.water.buffer, 0, Some(1048576 * 4 * 5));
                    gpu.queue.submit([e.finish()]);
                }
                if n == 12 {
                    s.water_pours.push([240, 150, 3, 4096]);
                }
                if n == 24 {
                    s.water_pours.push([200, 180, 4, -4096]);
                }
                gpu.advance_environment(&mut s)?;
                if n % 5 == 0 {
                    gpu.advance_environment(&mut s)?;
                }
                if n % 10 == 0 {
                    let mut actual = state(&gpu)?;
                    if mode != Reference::ColumnCache {
                        actual.0.extend(capture::read_storage_range(
                            &gpu.device,
                            &gpu.queue,
                            &gpu.environment.water.buffer,
                            1048576 * 4 * 5,
                            512 * 4,
                        )?);
                    }
                    if run == 0 {
                        reference.push(actual);
                    } else {
                        let expected = &reference[(n / 10 - 1) as usize];
                        if actual != *expected {
                            for (label, a, b) in [
                                ("fields", &actual.0, &expected.0),
                                ("mask", &actual.1, &expected.1),
                                ("hydro", &actual.2, &expected.2),
                            ] {
                                if let Some(at) = a.iter().zip(b).position(|(x, y)| x != y) {
                                    eprintln!(
                                        "COLUMN mismatch case={case} run={run} tick={n} {label} byte={at}"
                                    );
                                }
                            }
                        }
                        ensure!(actual == *expected, "column cache changed physical state");
                    }
                }
            }
        }
        println!(
            "WATER COLUMNS case {case}: mode={mode:?}, exact fields/mask/hydro, two reference repeats"
        );
    }
    configure(&mut gpu, mode, false);
    println!(
        "GPU WATER COLUMNS PASS: mode={mode:?}, unequal levels, ceiling pockets, viewport rim, moving/rotated hulls, shallow water, dry/reawaken, pour/drain, catch-up and pause"
    );
    Ok(())
}
pub fn bench() -> Result<()> {
    measure(Reference::ColumnCache)
}
pub fn search_bench() -> Result<()> {
    measure(Reference::SurfaceSearch)
}
pub fn wave_reads_bench() -> Result<()> {
    measure(Reference::WaveReads)
}
fn measure(mode: Reference) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    println!(
        "WATER COLUMN BENCH {}: mode={mode:?}, environment + GPU wait, no render/UI, 16 warm + 64 measured",
        gpu.adapter_name
    );
    for (case, name) in [
        "unequal pool",
        "ceiling pockets",
        "viewport rim",
        "beam hulls",
        "shallow bottom pool",
        "dry after pool",
    ]
    .iter()
    .enumerate()
    {
        for old in [true, false] {
            gpu.reset_world(137);
            configure(&mut gpu, mode, old);
            let mut s = scene(case);
            let mut times = Vec::new();
            for n in 1..=80 {
                s.tick = 137 + n;
                if case == 5 && n == 9 {
                    let mut e = gpu.device.create_command_encoder(&Default::default());
                    e.clear_buffer(&gpu.environment.water.buffer, 0, Some(1048576 * 4 * 5));
                    gpu.queue.submit([e.finish()]);
                }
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
                "{name}: reference={old} p50={:.3} p95={:.3}",
                times[32], times[60]
            );
            if mode == Reference::WaveReads {
                let quiet = capture::read_storage_range(
                    &gpu.device,
                    &gpu.queue,
                    &gpu.environment.water.buffer,
                    1048576 * 4 * 3,
                    1048576 * 4 * 2,
                )?;
                ensure!(
                    quiet.iter().all(|&b| b == 0),
                    "wave batch benchmark requires a zero wave field"
                );
                let mut batches = Vec::new();
                for n in 0..40 {
                    let start = Instant::now();
                    let mut e = gpu.device.create_command_encoder(&Default::default());
                    for _ in 0..32 {
                        gpu.environment.water.diagnostic_wave_step(&mut e);
                    }
                    gpu.queue.submit([e.finish()]);
                    gpu.device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_secs(20)),
                    })?;
                    if n >= 8 {
                        batches.push(start.elapsed().as_secs_f64() * 1000.0 / 32.0);
                    }
                }
                batches.sort_by(f64::total_cmp);
                println!(
                    "WAVE BATCH {name}: reference={old} p50={:.4} p95={:.4} ms_per_pass, submit+wait / 32, 8 warm + 32 samples",
                    batches[16], batches[30]
                );
            }
        }
    }
    configure(&mut gpu, mode, false);
    Ok(())
}

// Independent engine test: arbitrary predicates, compared with a complete scan.
fn repair_predicates(gpu: &Renderer) -> Result<()> {
    const CASES: usize = 2048;
    let mut seed = 17u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed
    };
    let mut input = Vec::new();
    let mut expected = Vec::new();
    for case in 0..CASES {
        let mut rows = [0u32; 256];
        for row in &mut rows {
            *row = if case % 5 == 0 {
                0
            } else {
                u32::from(next() % 7 == 0)
            };
        }
        if case % 11 == 0 {
            rows.fill(0);
            rows[255] = 1;
        }
        if case % 13 == 0 {
            rows.fill(0);
            rows[64] = 1;
        }
        let previous = rows.iter().position(|&v| v != 0).map_or(-1, |i| i as i32);
        let lo = (next() % 256) as usize;
        let hi = if case % 2 == 0 {
            (lo + 1).min(255)
        } else {
            lo + (next() as usize % (256 - lo))
        };
        for row in &mut rows[lo..=hi] {
            *row = u32::from(case % 3 != 0 && next() % 3 == 0);
        }
        let replacement = (lo..=hi).find(|&i| rows[i] != 0).map_or(-1, |i| i as i32);
        expected.push(
            rows.iter()
                .position(|&v| v != 0)
                .map_or(u32::MAX, |i| i as u32),
        );
        input.extend([previous as u32, lo as u32, hi as u32, replacement as u32]);
        input.extend(rows);
    }
    let source = format!(
        "{}\n{}",
        include_str!("engine/first_match.wgsl"),
        r#"
@group(0) @binding(0) var<storage,read> cases:array<u32>;
@group(0) @binding(1) var<storage,read_write> heads:array<u32>;
@compute @workgroup_size(64)
fn check(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=arrayLength(&heads){return;}let base=id.x*260u;
    let plan=repair_first_match(bitcast<i32>(cases[base]),vec2<i32>(i32(cases[base+1u]),i32(cases[base+2u])),bitcast<i32>(cases[base+3u]));
    var found=plan.x;
    if plan.y>=0 {for(var row=plan.y;row<256;row++){if cases[base+4u+u32(row)]!=0u{found=row;break;}}}
    heads[id.x]=bitcast<u32>(found);
}
@compute @workgroup_size(64)
fn check_parallel(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let base=group.x*260u;
    let enabled=begin_first_match(lane,256,1u);
    if enabled==0u{return;}
    for(var row=i32(lane);row<256;row+=64) {
        if row>=first_match_bound(){break;}
        if cases[base+4u+u32(row)]!=0u{offer_first_match(row);break;}
    }
    let found=end_first_match(256);
    if lane==0u{heads[group.x]=bitcast<u32>(found);}
}"#
    );
    let shader = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("generic predicate cache regression"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let data = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: input.len() as u64 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let output = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: CASES as u64 * 4,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue
        .write_buffer(&data, 0, bytemuck::cast_slice(&input));
    for (entry, groups) in [
        ("check", (CASES as u32).div_ceil(64)),
        ("check_parallel", CASES as u32),
    ] {
        // A missing write must not reuse the preceding reference result.
        gpu.queue
            .write_buffer(&output, 0, bytemuck::cast_slice(&[u32::MAX - 1; CASES]));
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            });
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: data.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut e = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = e.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }
        gpu.queue.submit([e.finish()]);
        let bytes = capture::read_storage(&gpu.device, &gpu.queue, &output, CASES as u64 * 4)?;
        for (i, (actual, expected)) in bytes.as_chunks::<4>().0.iter().zip(&expected).enumerate() {
            ensure!(
                u32::from_le_bytes(*actual) == *expected,
                "generic first-match differs, entry {entry}, case {i}"
            );
        }
    }
    println!(
        "GPU FIRST MATCH PASS: 2048 arbitrary 256-row predicates: repair and parallel minimum vs complete scans, no material IDs"
    );
    Ok(())
}

#[cfg(test)]
mod thresholds {
    #[test]
    fn integer_surface_cutoffs_match_original_f32_predicate() {
        let unit = crate::water::UNIT;
        for n in (0..=unit * 8).chain([u32::MAX, u32::MAX - 1]) {
            let fill = (n as f32 / unit as f32).min(1.0);
            assert_eq!(fill >= 0.2, n >= unit.div_ceil(5), "n={n}");
            assert_eq!(fill < 0.2, n < unit.div_ceil(5), "n={n}");
            assert_eq!(fill > 0.6, n > unit * 3 / 5, "n={n}");
        }
    }
}
