//! Finite analytical-basis and gas integration checks on real GPU storage.
use crate::{capture, gas::GasForcing, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    engine::{
        fields::{Channel, Fields, RadialSource},
        material::FieldResponse,
    },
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
            texture: &gpu.environment.fields.texture,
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
fn resolve(q: [f32; 4], magnetic: f32) -> [f32; 2] {
    let a = [q[0] + q[2] * magnetic, q[1] + q[3] * magnetic];
    let limit = (6000.0 / a[0].hypot(a[1]).max(0.0000001)).min(1.0);
    a.map(|v| v * limit)
}
fn analytical(gpu: &mut Renderer) -> Result<f32> {
    let mut fields = Fields::default();
    fields.replace(
        (1..=128)
            .map(|i| RadialSource {
                id: i,
                position: [
                    (i % 16) as f32 * 61.0 - 220.5,
                    (i / 16) as f32 * 71.0 - 140.5,
                ],
                radius: 120.0,
                core_radius: 4.0,
                strength: if i % 3 == 0 { -6000.0 } else { 6000.0 },
                channel: if i % 2 == 0 {
                    Channel::Acceleration
                } else {
                    Channel::Magnetic
                },
                owner: Some(i % 3),
            })
            .collect(),
    )?;
    let mut error = 0.0f32;
    for (n, origin) in [[-128, -64], [64, 0], [128, 128], [-64, 64], [640, 512]]
        .into_iter()
        .enumerate()
    {
        if n == 2 {
            fields.replace(
                fields
                    .sources()
                    .iter()
                    .map(|s| RadialSource {
                        strength: -s.strength,
                        ..*s
                    })
                    .collect(),
            )?;
        }
        gpu.environment.fields.prepare(&gpu.queue, &fields, origin);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.fields.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        let bytes = read_field(gpu)?;
        for y in (origin[1]..origin[1] + 512).step_by(9) {
            for x in (origin[0]..origin[0] + 512).step_by(9) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let at = ((y.rem_euclid(512) * 512 + x.rem_euclid(512)) * 16) as usize;
                let basis = if gpu.environment.fields.active {
                    vector(&bytes[at..at + 16])
                } else {
                    [0.0; 4]
                };
                ensure!(basis.into_iter().all(f32::is_finite), "nonfinite basis");
                for magnetic in [0.0, 0.25, 1.0, 16.0] {
                    let expected = fields.acceleration(p, FieldResponse { magnetic }, None);
                    let actual = resolve(basis, magnetic);
                    for i in 0..2 {
                        let d = (actual[i] - expected[i]).abs();
                        error = error.max(d);
                        ensure!(
                            d <= 0.05,
                            "GPU basis mismatch {p:?} response={magnetic}: {actual:?}/{expected:?}"
                        );
                    }
                }
            }
        }
        let before = (
            gpu.environment.fields.dispatches,
            gpu.environment.fields.uploaded_bytes,
            gpu.environment.fields.baked_texels,
        );
        gpu.environment.fields.prepare(&gpu.queue, &fields, origin);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.fields.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        ensure!(
            before
                == (
                    gpu.environment.fields.dispatches,
                    gpu.environment.fields.uploaded_bytes,
                    gpu.environment.fields.baked_texels
                ),
            "stable field did work"
        );
    }
    fields.replace(vec![])?;
    gpu.environment.fields.prepare(&gpu.queue, &fields, [0; 2]);
    ensure!(!gpu.environment.fields.active, "empty fields active");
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
    strength: f32,
    magnetic: Option<f32>,
    heat: f32,
    repeats: bool,
    seed: bool,
    domain: bool,
) -> Result<(Vec<u8>, f32)> {
    let mut s = scene();
    if domain {
        s.camera = [104.0, 64.0];
    }
    gpu.reset_world(0);
    if strength != 0.0 {
        s.physics.fields.replace(vec![RadialSource {
            id: 1,
            position: if domain {
                [556.0, 180.0]
            } else {
                [350.0, 180.0]
            },
            radius: if domain { 24.0 } else { 256.0 },
            core_radius: 4.0,
            strength,
            channel: if magnetic.is_some() {
                Channel::Magnetic
            } else {
                Channel::Acceleration
            },
            owner: None,
        }])?;
    }
    let mut gas = vec![[0.0f32; 4]; 512 * 512];
    if seed {
        let centre = if domain { 40 } else { 200 };
        for y in 170..190 {
            for x in centre - 10..centre + 10 {
                let density = (1.0
                    - ((x as f32 - centre as f32).hypot(y as f32 - 180.0) / 10.0).min(1.0))
                    * 0.8;
                gas[y * 512 + x] = [density, heat * density, 0.0, 0.0];
            }
        }
    }
    gpu.queue
        .write_buffer(&gpu.environment.gas.field, 0, bytemuck::cast_slice(&gas));
    let mut dispatches = 0;
    for tick in 1..=30 {
        s.tick = tick;
        for repeat in 0..if repeats { 4 } else { 1 } {
            gpu.synchronize_environment(&mut s)?;
            if let Some(response) = magnetic {
                // Synthetic material response independent of the frozen game defaults.
                let origin = s.camera.map(|v| (v as i32 - 16).div_euclid(64) * 64);
                gpu.environment
                    .fields
                    .prepare(&gpu.queue, &s.physics.fields, origin);
                gpu.environment.gas.prepare(
                    &gpu.queue,
                    s.camera,
                    tick,
                    &[],
                    [&[]; 9],
                    GasForcing {
                        air: Default::default(),
                        wind: [0.0; 4],
                        origin,
                        radial: (strength != 0.0).then_some([response, response]),
                    },
                );
            }
            let before = gpu.environment.fields.dispatches;
            gpu.environment.advance(&gpu.device, &gpu.queue);
            dispatches += gpu.environment.fields.dispatches - before;
            if repeat > 0 {
                ensure!(
                    gpu.environment.gas.field.size() == 512 * 512 * 16,
                    "gas layout changed"
                );
            }
        }
    }
    // Default material path must reuse the cache; synthetic override explicitly resets
    // it through environment's nonresponsive default and is checked analytically instead.
    if magnetic.is_none() {
        ensure!(
            dispatches == u64::from(strength != 0.0),
            "field rebuilt on stable ticks"
        );
    }
    let bytes = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.gas.field,
        512 * 512 * 16,
    )?;
    let mut mass = 0.0;
    let mut moment = 0.0;
    for (i, b) in bytes.as_chunks::<16>().0.iter().enumerate() {
        let q = vector(b);
        ensure!(q.iter().all(|v| v.is_finite()), "nonfinite gas");
        mass += q[0];
        moment += q[0] * (i % 512) as f32;
    }
    Ok((bytes, moment / mass.max(0.00001)))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let error = analytical(&mut gpu)?;
    let base = transport(&mut gpu, 0.0, None, 0.0, false, true, false)?;
    let attracted = transport(&mut gpu, 600.0, None, 0.0, false, true, false)?;
    let repelled = transport(&mut gpu, -600.0, None, 0.0, false, true, false)?;
    ensure!(
        attracted.1 > base.1 + 5.0 && repelled.1 < base.1 - 5.0,
        "gas ignored field: base {} / {} / {}",
        base.1,
        attracted.1,
        repelled.1
    );
    let repeated = transport(&mut gpu, 600.0, None, 0.0, true, true, false)?;
    ensure!(
        attracted.0 == repeated.0,
        "presentations advanced field impulse"
    );
    let ignored = transport(&mut gpu, 600.0, Some(0.0), 0.0, false, true, false)?;
    ensure!(ignored.0 == base.0, "nonmagnetic smoke responded");
    let selected = transport(&mut gpu, 600.0, Some(1.0), 0.0, false, true, false)?;
    ensure!(selected.1 > base.1 + 5.0, "magnetic material ignored field");
    let hot_base = transport(&mut gpu, 0.0, None, 1.0, false, true, false)?;
    let hot = transport(&mut gpu, 600.0, None, 1.0, false, true, false)?;
    ensure!(hot.1 > hot_base.1 + 5.0, "hot gas ignored field");
    let empty = transport(&mut gpu, 600.0, None, 0.0, false, false, false)?;
    ensure!(
        empty.0.as_chunks::<16>().0.iter().all(|b| {
            let q = vector(b);
            q[0] == 0.0 && q[1] == 0.0
        }),
        "field emitted smoke/heat"
    );
    let domain_base = transport(&mut gpu, 0.0, None, 0.0, false, true, true)?;
    let domain = transport(&mut gpu, 600.0, None, 0.0, false, true, true)?;
    ensure!(domain.0 == domain_base.0, "toroidal alias outside window");
    println!(
        "GPU GAS FIELDS PASS: basis max error {error:.6} px/s2; smoke shifts {:.2}/{:.2}px; hot gas {:.2}px; magnetic selection; cached/static/presentation parity; no emission; alias guard",
        attracted.1 - base.1,
        repelled.1 - base.1,
        hot.1 - hot_base.1
    );
    Ok(())
}

pub fn bench() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    println!(
        "GPU FIELD CACHE {}: 512x512 rgba32float = 4 MiB; 3 warmup + 20 samples; CPU pack/upload/encode + GPU completion; no gas solver",
        gpu.adapter_name
    );
    for count in [0, 1, 128] {
        let initial = (0..count)
            .map(|i| RadialSource {
                id: i + 1,
                position: [40.0 + (i % 16) as f32 * 28.0, 40.0 + (i / 16) as f32 * 52.0],
                radius: 256.0,
                core_radius: 4.0,
                strength: 600.0,
                channel: if i % 2 == 0 {
                    Channel::Acceleration
                } else {
                    Channel::Magnetic
                },
                owner: None,
            })
            .collect::<Vec<_>>();
        for mode in ["revision/full", "move64/strip", "static"] {
            gpu.environment.fields.reset();
            let mut fields = Fields::default();
            fields.replace(initial.clone())?;
            let mut times = vec![];
            let mut texels = 0;
            let mut bytes = 0;
            let mut dispatches = 0;
            for n in 0..23 {
                let start = std::time::Instant::now();
                if mode == "revision/full" {
                    fields.replace(
                        initial
                            .iter()
                            .map(|s| RadialSource {
                                strength: if n % 2 == 0 { s.strength } else { -s.strength },
                                ..*s
                            })
                            .collect(),
                    )?;
                }
                let origin = if mode == "move64/strip" && n % 2 != 0 {
                    [64, 0]
                } else {
                    [0; 2]
                };
                let before = (
                    gpu.environment.fields.baked_texels,
                    gpu.environment.fields.uploaded_bytes,
                    gpu.environment.fields.dispatches,
                );
                gpu.environment.fields.prepare(&gpu.queue, &fields, origin);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                gpu.environment.fields.encode(&mut encoder);
                gpu.queue.submit([encoder.finish()]);
                gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
                let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                if n >= 3 {
                    times.push(elapsed);
                    texels += gpu.environment.fields.baked_texels - before.0;
                    bytes += gpu.environment.fields.uploaded_bytes - before.1;
                    dispatches += gpu.environment.fields.dispatches - before.2;
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{count} distinct sources, {mode}: p50 {:.3} p95 {:.3} max {:.3} ms; {dispatches} passes / {texels} baked texels / {bytes} uploaded bytes over 20 samples",
                times[9], times[18], times[19]
            );
        }
    }
    Ok(())
}
