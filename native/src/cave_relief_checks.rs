//! Real GPU oracle for rear-wall relief, cache lifetime, masks and frame cost.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use strata_native::{
    editor::{Editor, MapTool, TerrainLayer},
    physics::Physics,
    simulation::Simulation,
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.world.water_thermal.clear();
    s.world.water_momentum.clear();
    s.physics = Physics::new(1000.0, 1000.0);
    s.teleport(1000.0, 1000.0);
    s.camera = [0.0, 1280.0];
    s.free_camera = true;
    s.weather.enabled = false;
    s.night = true;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 8..14 {
        for cx in 0..6 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(2);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..640 {
        let roof = 1320 + (x as f32 * 0.031).sin().mul_add(11.0, 0.0) as i32;
        for y in 1200..roof {
            s.world.set(x, y, 2);
        }
        let floor = 1530 + (x as f32 * 0.024).sin().mul_add(9.0, 0.0) as i32;
        for y in floor..1660 {
            s.world.set(x, y, 2);
        }
    }
    for x in 90..295 {
        let y = 1434 + (x as f32 * 0.033).sin().mul_add(7.0, 0.0) as i32;
        for yy in y..y + 18 {
            s.world.set(x, yy, 2);
        }
    }
    for y in 1375..1440 {
        for x in 205..229 {
            s.world.set(x, y, 2);
        }
    }
    light(&mut s, 150.0);
    s
}
fn light(s: &mut Simulation, x: f32) {
    s.effects = Default::default();
    s.effects
        .flash([x, 1380.0], 210.0, [1.0, 0.73, 0.33], 3.0, 0.05);
    s.effects
        .flash([325.0, 1500.0], 145.0, [0.33, 0.61, 1.0], 2.0, 0.05);
}
fn heights(gpu: &Renderer) -> Result<([i32; 2], Vec<f32>)> {
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diagnostic relief"),
        size: 512 * 512 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut e = gpu.device.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu.surface_relief.rear.field,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2048),
                rows_per_image: Some(512),
            },
        },
        wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([e.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &buf, 512 * 512 * 4)?;
    Ok((
        gpu.surface_relief.origin(),
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
    ))
}
fn at(h: &([i32; 2], Vec<f32>), x: i32, y: i32) -> f32 {
    h.1[((y - h.0[1]) * 512 + x - h.0[0]) as usize]
}
fn sample(frame: &[u8], x: usize, y: usize) -> &[u8] {
    let i = (y * 400 + x) * 3;
    &frame[i..i + 3]
}
fn filter_contract(gpu: &Renderer) -> Result<()> {
    let relief = strata_native::engine::gpu_relief::GpuRelief::new(&gpu.device, [64, 8]);
    let input: Vec<f32> = (0..512)
        .map(|i| match i % 64 {
            0..=30 => -2.0,
            31 => -1e20,
            _ => 8.0,
        })
        .collect();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &relief.field,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&input),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(256),
            rows_per_image: Some(8),
        },
        wgpu::Extent3d {
            width: 64,
            height: 8,
            depth_or_array_layers: 1,
        },
    );
    let result = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mask filter oracle"),
        size: 2048,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut e = gpu.device.create_command_encoder(&Default::default());
    relief.encode(&mut e);
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &relief.field,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &result,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(8),
            },
        },
        wgpu::Extent3d {
            width: 64,
            height: 8,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([e.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &result, 2048)?;
    for (i, (expected, b)) in input.iter().zip(bytes.as_chunks::<4>().0).enumerate() {
        let got = f32::from_le_bytes(*b);
        ensure!(
            if *expected < -1e10 {
                got == *expected
            } else {
                (got - *expected).abs() < 0.00001
            },
            "masked filter crosses gap or changes plane at {i}: expected {expected}, got {got}"
        );
    }
    println!(
        "MASKED FILTER GPU PASS: arbitrary 64x8 extent · negative heights · one-pixel opening separates two plateaus · exact mask, stable borders"
    );
    Ok(())
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(400, 300);
    filter_contract(&gpu)?;
    gpu.disable_bloom = true;
    let mut s = scene();
    let aim = [1000.0, 1000.0];
    gpu.reference_cave_relief = true;
    let old = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        gpu.surface_relief.rear_builds == 0,
        "reference computes unused rear height"
    );
    gpu.reference_cave_relief = false;
    let new = capture::read_frame(&mut gpu, &mut s, aim)?;
    let h = heights(&gpu)?;
    let count = gpu.surface_relief.rear_builds;
    ensure!(count == 1, "first frame did not build height exactly once");
    ensure!(old != new, "new lighting is identical to legacy");
    for y in 0..300 {
        for x in 0..400 {
            if s.world
                .get(x as i32, y as i32 + 1280)
                .is_some_and(|m| m != 0)
            {
                ensure!(
                    sample(&old, x, y) == sample(&new, x, y),
                    "rear relief changed foreground cut at {x},{y}"
                );
            }
        }
    }
    ensure!(h.1.iter().all(|v| v.is_finite()), "invalid height");
    let mut curvature = 0.0f32;
    for y in 1340..1370 {
        for x in 35..185 {
            let a = at(&h, x - 1, y);
            let b = at(&h, x, y);
            let c = at(&h, x + 1, y);
            curvature = curvature.max((a - 2.0 * b + c).abs());
        }
    }
    ensure!(
        curvature < 0.3,
        "rear height has an abrupt ridge: {curvature}"
    );
    capture::write_ppm("/tmp/strata-cave-rear-before.ppm", 400, 300, &old)?;
    capture::write_ppm("/tmp/strata-cave-rear-after.ppm", 400, 300, &new)?;
    light(&mut s, 215.0);
    let moved = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        moved != new && gpu.surface_relief.rear_builds == count,
        "moving light rebuilds geometry or does not illuminate wall"
    );
    for camera in [16.0, 127.7, 128.2] {
        s.camera[0] = camera;
        capture::read_frame(&mut gpu, &mut s, aim)?;
        let scrolled = heights(&gpu)?;
        for y in 1330..1510 {
            for x in 150..340 {
                ensure!(
                    (at(&h, x, y) - at(&scrolled, x, y)).abs() < 0.0001,
                    "relief jumps at camera/chunk seam: {camera} {x} {y}"
                );
            }
        }
    }
    s.camera[0] = 0.0;
    light(&mut s, 150.0);
    capture::read_frame(&mut gpu, &mut s, aim)?;
    let mut editor = Editor::default();
    editor.set_terrain_layer(TerrainLayer::BackgroundOnly);
    editor.material = 0;
    editor.tool = MapTool::Rectangle;
    editor.begin(&mut s, [120.0, 1350.0]);
    editor.drag(&mut s, [143.0, 1373.0]);
    editor.end(&mut s);
    let before = gpu.surface_relief.rear_builds;
    capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        gpu.surface_relief.rear_builds == before + 1,
        "background-only erase did not rebuild relief"
    );
    let erased = heights(&gpu)?;
    ensure!(
        at(&erased, 130, 1360) < -1e10,
        "filter filled an erased opening"
    );
    editor.undo(&mut s);
    let restored = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(restored == new, "Undo left a stale mask/lighting trail");
    editor.begin(&mut s, [128.0, 1350.0]);
    editor.drag(&mut s, [128.0, 1373.0]);
    editor.end(&mut s);
    capture::read_frame(&mut gpu, &mut s, aim)?;
    let slit = heights(&gpu)?;
    ensure!(
        at(&slit, 128, 1360) < -1e10
            && at(&slit, 127, 1360) > -1e10
            && at(&slit, 129, 1360) > -1e10,
        "single-pixel background slit loses its mask"
    );
    editor.undo(&mut s);
    editor.set_terrain_layer(TerrainLayer::GroundOnly);
    editor.begin(&mut s, [140.0, 1410.0]);
    editor.drag(&mut s, [170.0, 1470.0]);
    editor.end(&mut s);
    let before = gpu.surface_relief.rear_builds;
    capture::read_frame(&mut gpu, &mut s, aim)?;
    let cut = heights(&gpu)?;
    ensure!(
        gpu.surface_relief.rear_builds == before + 1
            && (at(&cut, 155, 1440) - at(&h, 155, 1440)).abs() > 0.5,
        "foreground excavation does not rebuild shoulder"
    );
    editor.undo(&mut s);
    let restored = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(restored == new, "ground Undo leaves stale lighting");
    let before = gpu.surface_relief.rear_builds;
    gpu.editor_light = true;
    let work = capture::read_frame(&mut gpu, &mut s, aim)?;
    light(&mut s, 280.0);
    let work_moved = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        gpu.surface_relief.rear_builds == before,
        "editing computes invisible relief"
    );
    for y in 60..90 {
        for x in 20..60 {
            ensure!(
                sample(&work, x, y) == sample(&work_moved, x, y),
                "lamp changes unlit editor wall"
            );
        }
    }
    gpu.editor_light = false;
    capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        gpu.surface_relief.rear_builds == before + 1,
        "Test did not activate current relief"
    );
    println!(
        "CAVE REAR GPU PASS: unchanged foreground · curvature {curvature:.5} · cached moving lights · world/chunk seams · background erase/Undo · unlit editing/Test; 2 MiB height/scratch"
    );
    Ok(())
}
fn percentile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() as f64 * q).ceil() as usize).saturating_sub(1)]
}
pub fn bench() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(400, 300);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("relief benchmark"),
        size: wgpu::Extent3d {
            width: 400,
            height: 300,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: gpu.config.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    println!(
        "CAVE RELIEF BENCH {}: 400x300, fixed geometry, 40 warmup + 160 measured, GPU wait included; alternating legacy/new",
        gpu.adapter_name
    );
    for mode in ["moving light", "camera", "geometry edit"] {
        for reference in [true, false, true, false] {
            let mut s = scene();
            gpu.reset_world(s.tick);
            gpu.reference_cave_relief = reference;
            gpu.editor_light = false;
            capture::read_frame(&mut gpu, &mut s, [1000.0, 1000.0])?;
            let mut total = Vec::new();
            let mut cpu = Vec::new();
            let mut rebuild_total = Vec::new();
            let mut cached_total = Vec::new();
            let begin_count = gpu.surface_relief.rear_builds;
            for n in 0..200 {
                let begin = Instant::now();
                light(&mut s, 150.0 + (n as f32 * 0.05).sin() * 35.0);
                if mode == "camera" {
                    s.camera[0] = n as f32 * 0.9;
                }
                if mode == "geometry edit" {
                    let x = 80 + n % 200;
                    s.world.set(x, 1424, if n % 2 == 0 { 2 } else { 0 });
                }
                gpu.synchronize_environment(&mut s)?;
                gpu.prepare(&s, [1000.0, 1000.0], 1.0)?;
                let prep = begin.elapsed().as_secs_f64() * 1000.0;
                let before = gpu.surface_relief.contour_builds;
                let cmd = gpu.draw(&view);
                gpu.submit(cmd);
                gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(20)),
                })?;
                if n >= 40 {
                    let t = begin.elapsed().as_secs_f64() * 1000.0;
                    total.push(t);
                    cpu.push(prep);
                    if gpu.surface_relief.contour_builds > before {
                        rebuild_total.push(t)
                    } else {
                        cached_total.push(t)
                    }
                }
            }
            let p95 = percentile(&mut total, 0.95);
            let p50 = percentile(&mut total, 0.5);
            let cpu50 = percentile(&mut cpu, 0.5);
            let fresh = if rebuild_total.is_empty() {
                0.0
            } else {
                percentile(&mut rebuild_total, 0.5)
            };
            let cached = if cached_total.is_empty() {
                0.0
            } else {
                percentile(&mut cached_total, 0.5)
            };
            println!(
                "{mode} {}: p50 {p50:.3} p95 {p95:.3} ms; CPU {cpu50:.3}; cached p50 {cached:.3}; rebuilding p50 {fresh:.3}; rear builds {}",
                if reference { "legacy" } else { "new" },
                gpu.surface_relief.rear_builds - begin_count
            );
        }
    }
    Ok(())
}
