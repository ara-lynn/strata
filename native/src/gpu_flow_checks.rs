//! Finite diagnostics for analytical field caching and fixed-tick gas coupling.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    engine::flows::{FlowSource, Flows},
    physics::Physics,
    simulation::Simulation,
};
fn read_field(gpu: &Renderer) -> Result<Vec<u8>> {
    let size = 512 * 512 * 16;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diagnostic flow field"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu.environment.flows.texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(512 * 16),
                rows_per_image: Some(512),
            },
        },
        wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    capture::read_storage(&gpu.device, &gpu.queue, &buffer, size)
}
fn vector(bytes: &[u8]) -> [f32; 4] {
    std::array::from_fn(|i| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()))
}
fn check_field(gpu: &mut Renderer) -> Result<f32> {
    let mut flows = Flows::default();
    flows.replace(
        (1..=128)
            .map(|i| FlowSource {
                id: i,
                position: [
                    (i % 16) as f32 * 61.0 - 200.0,
                    (i / 16) as f32 * 67.0 - 100.0,
                ],
                radius: 100.0,
                velocity: [120.0, (i % 5) as f32 * 17.0 - 30.0],
                influence: 1.0,
                owner: Some(i % 3),
            })
            .collect(),
    )?;
    let mut error = 0.0f32;
    for (step, origin) in [[-128, -64], [64, 0], [128, 128], [-64, 64], [640, 512]]
        .into_iter()
        .enumerate()
    {
        if step == 2 {
            let changed = flows
                .sources()
                .iter()
                .map(|s| FlowSource {
                    velocity: s.velocity.map(|v| -v),
                    ..*s
                })
                .collect();
            flows.replace(changed)?;
        }
        gpu.environment.flows.prepare(&gpu.queue, &flows, origin);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.flows.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        let data = read_field(gpu)?;
        for y in (origin[1]..origin[1] + 512).step_by(9) {
            for x in (origin[0]..origin[0] + 512).step_by(9) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let expected = flows.sample(p, None);
                let i = ((y.rem_euclid(512) * 512 + x.rem_euclid(512)) * 16) as usize;
                // An inactive atlas is semantically zero; retained texels are never sampled.
                let actual = if gpu.environment.flows.active {
                    vector(&data[i..i + 16])
                } else {
                    [0.0; 4]
                };
                for (a, b) in actual[..3].iter().zip([
                    expected.velocity[0],
                    expected.velocity[1],
                    expected.coverage,
                ]) {
                    let e = (a - b).abs();
                    error = error.max(e);
                    ensure!(
                        e <= 0.001 + b.abs() * 0.00001,
                        "GPU flow mismatch at {p:?}: {actual:?} vs {expected:?}"
                    );
                }
            }
        }
        let n = gpu.environment.flows.dispatches;
        gpu.environment.flows.prepare(&gpu.queue, &flows, origin);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.flows.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        ensure!(
            n == gpu.environment.flows.dispatches,
            "stable field was rebaked"
        );
    }
    flows.replace(vec![])?;
    gpu.environment.flows.prepare(&gpu.queue, &flows, [0; 2]);
    ensure!(!gpu.environment.flows.active, "removed field stayed active");
    Ok(error)
}
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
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
            s.world.chunks.insert((x, y), c);
        }
    }
    s
}
fn transport(
    gpu: &mut Renderer,
    active: bool,
    heat: f32,
    repeats: bool,
    seed: bool,
) -> Result<(Vec<u8>, f32)> {
    transport_domain(gpu, active, heat, repeats, seed, false, false)
}
fn transport_domain(
    gpu: &mut Renderer,
    active: bool,
    heat: f32,
    repeats: bool,
    seed: bool,
    domain: bool,
    air: bool,
) -> Result<(Vec<u8>, f32)> {
    let mut s = scene();
    if domain {
        s.camera = [104.0, 64.0];
    }
    gpu.reset_world(0);
    if air {
        s.physics
            .spawn(strata_native::physics::BodyKind::Crate, 200.0, 180.0)
            .unwrap();
        let h = s.physics.props[0].handle;
        s.physics.scene.bodies[h]
            .set_linvel(rapier2d::prelude::Vector::new(520.0 / 16.0, 0.0), true);
        s.update_motion_wind();
        // Only the transported medium is tested; omit the emitter's solid mask.
        s.physics = Physics::new(20.0, 20.0);
    }
    if active {
        s.physics.flows.replace(vec![FlowSource {
            id: 1,
            position: if domain {
                [556.0, 180.0]
            } else {
                [200.0, 180.0]
            },
            radius: if domain { 24.0 } else { 160.0 },
            velocity: [140.0, 0.0],
            influence: 1.0,
            owner: None,
        }])?;
    }
    let mut field = vec![[0.0f32; 4]; 512 * 512];
    if seed {
        let centre = if domain { 40 } else { 200 };
        for y in 170..190 {
            for x in centre - 10..centre + 10 {
                let r = ((x as f32 - centre as f32).hypot(y as f32 - 180.0) / 10.0).min(1.0);
                field[y * 512 + x] = [(1.0 - r) * 0.8, heat * (1.0 - r), 0.0, 0.0];
            }
        }
    }
    gpu.queue
        .write_buffer(&gpu.environment.gas.field, 0, bytemuck::cast_slice(&field));
    let bench = std::env::args().any(|a| a == "--air-bench");
    if bench && air {
        let k = s.motion_wind.kernels[0];
        s.motion_wind.info[0] = 8.0;
        for n in 1..8 {
            s.motion_wind.kernels[n] = k;
            s.motion_wind.kernels[n].position[1] += (n as f32 - 4.0) * 5.0;
        }
    }
    let mut timings = Vec::new();
    let dispatches = gpu.environment.flows.dispatches;
    for tick in 1..=30 {
        s.tick = tick;
        if air {
            for k in &mut s.motion_wind.kernels[..s.motion_wind.info[0] as usize] {
                k.position[0] += 520.0 / 60.0;
            }
        }
        let start = std::time::Instant::now();
        gpu.advance_environment(&mut s)?;
        if bench {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(30)),
            })?;
            if tick > 5 {
                timings.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        if repeats {
            for _ in 0..3 {
                gpu.advance_environment(&mut s)?;
            }
        }
    }
    ensure!(
        gpu.environment.flows.dispatches - dispatches == u64::from(active),
        "flow field rebuilt during static ticks/presentations"
    );
    let data = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.gas.field,
        512 * 512 * 16,
    )?;
    let mut mass = 0.0;
    let mut moment = 0.0;
    for (i, b) in data.as_chunks::<16>().0.iter().enumerate() {
        let q = vector(b);
        ensure!(q.iter().all(|v| v.is_finite()), "nonfinite gas");
        mass += q[0];
        moment += q[0] * (i % 512) as f32;
    }
    if bench {
        timings.sort_by(f64::total_cmp);
        println!(
            "AIR TRANSPORT BENCH: air={} static_flow={} heat={heat} repeats={} n={} p50={:.3} p95={:.3} ms",
            s.motion_wind.info[0],
            active,
            repeats,
            timings.len(),
            timings[timings.len() / 2],
            timings[timings.len() * 95 / 100]
        );
    }
    Ok((data, moment / mass.max(0.0001)))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let error = check_field(&mut gpu)?;
    check_gas_render_origin(&mut gpu)?;
    let baseline = transport(&mut gpu, false, 0.0, false, true)?;
    let moved = transport(&mut gpu, true, 0.0, false, true)?;
    ensure!(
        moved.1 > baseline.1 + 10.0,
        "local flow did not carry smoke: {} vs {}",
        moved.1,
        baseline.1
    );
    let repeated = transport(&mut gpu, true, 0.0, true, true)?;
    ensure!(
        moved.0 == repeated.0,
        "render-only frames changed GPU gas transport"
    );
    let hot_base = transport(&mut gpu, false, 1.0, false, true)?;
    let hot_moved = transport(&mut gpu, true, 1.0, false, true)?;
    ensure!(
        hot_moved.1 > hot_base.1 + 10.0,
        "local flow did not carry hot gas"
    );
    let empty = transport(&mut gpu, true, 0.0, false, false)?;
    ensure!(
        empty.0.as_chunks::<16>().0.iter().all(|b| {
            let q = vector(b);
            q[0] == 0.0 && q[1] == 0.0
        }),
        "flow created smoke/heat from empty space"
    );
    let domain_base = transport_domain(&mut gpu, false, 0.0, false, true, true, false)?;
    let domain_field = transport_domain(&mut gpu, true, 0.0, false, true, true, false)?;
    ensure!(
        domain_base.0 == domain_field.0,
        "gas read an aliased texel outside the shared flow window"
    );
    let air_smoke = transport_domain(&mut gpu, false, 0.0, false, true, false, true)?;
    let air_repeat = transport_domain(&mut gpu, false, 0.0, true, true, false, true)?;
    let air_hot = transport_domain(&mut gpu, false, 1.0, false, true, false, true)?;
    let air_empty = transport_domain(&mut gpu, false, 0.0, false, false, false, true)?;
    ensure!(
        air_smoke.1 > baseline.1 + 3.0,
        "object air did not move smoke: {} vs {}",
        air_smoke.1,
        baseline.1
    );
    ensure!(
        air_hot.1 > hot_base.1 + 3.0,
        "object air did not move flame: {} vs {}",
        air_hot.1,
        hot_base.1
    );
    ensure!(
        air_smoke.0 == air_repeat.0,
        "render frames advanced object air transport"
    );
    ensure!(
        air_empty.0.as_chunks::<16>().0.iter().all(|b| {
            let q = vector(b);
            q[0] == 0.0 && q[1] == 0.0
        }),
        "object air emitted smoke or heat"
    );
    println!(
        "GPU OBJECT AIR PASS: smoke shift {:.2}px; flame shift {:.2}px; fixed-tick parity; no emission; persistent-flow cache unchanged",
        air_smoke.1 - baseline.1,
        air_hot.1 - hot_base.1
    );
    println!(
        "GPU GAS FLOW PASS: analytical field max error {error:.6} · signed rebases and cached overlap · smoke shift {:.2}px · hot-gas shift {:.2}px · fixed-tick/presentation parity · shared-window alias guard · no emission from flow",
        moved.1 - baseline.1,
        hot_moved.1 - hot_base.1
    );
    Ok(())
}

fn check_gas_render_origin(g: &mut Renderer) -> Result<()> {
    let mut s = scene();
    s.camera = [128.0; 2];
    g.reset_world(0);
    g.advance_environment(&mut s)?;
    let mut field = vec![[0.0f32; 4]; 512 * 512];
    // Gas origin is (64,64); this patch belongs to world (200,180),
    // screen (72,52), not the raw texture position (136,116).
    for y in 108..124 {
        for x in 128..144 {
            field[y * 512 + x] = [0.7, 0.95, 0.0, 0.0];
        }
    }
    g.queue
        .write_buffer(&g.environment.gas.field, 0, bytemuck::cast_slice(&field));
    let on = capture::read_frame(g, &mut s, [320.0, 240.0])?;
    let mut e = g.device.create_command_encoder(&Default::default());
    e.clear_buffer(&g.environment.gas.field, 0, None);
    g.queue.submit([e.finish()]);
    let off = capture::read_frame(g, &mut s, [320.0, 240.0])?;
    let mut changed = 0;
    for y in 42..62 {
        for x in 62..82 {
            let i = (y * 2 * 800 + x * 2) * 3;
            if on[i..i + 3] != off[i..i + 3] {
                changed += 1;
            }
        }
    }
    ensure!(
        changed > 50,
        "gas render origin/phase binding is stale: {changed} pixels at expected world position"
    );
    capture::write_ppm("/tmp/strata-object-air-fire.ppm", 800, 600, &on)?;
    println!(
        "GPU GAS RENDER ORIGIN PASS: {changed} pixels at expected world coordinates after camera rebase"
    );
    Ok(())
}
