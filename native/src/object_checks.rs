//! Compare spatially indexed rendering against the full object loop on the GPU.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    outcrops::{RockForm, RockPlane, rock_raster},
    physics::{PX, Physics},
    simulation::Simulation,
    vegetation::tree_raster,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.physics = Physics::new(190.0, 1200.0);
    sim.camera = [0.3, 1024.7];
    sim.free_camera = true;
    sim.weather.enabled = false;
    for cy in 8..11 {
        for cx in 0..4 {
            let mut c = sim.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            sim.world.chunks.insert((cx, cy), c);
        }
    }
    for i in 0..24 {
        let x = 8 + i % 8 * 54;
        let y = 1140 + i / 8 * 80;
        let id = sim
            .physics
            .make_tree(
                tree_raster(x, y, 100, 137 + i as u32),
                [x as f32, y as f32],
                i % 2 == 0,
            )
            .unwrap();
        let prop = sim.physics.props.iter_mut().find(|p| p.id == id).unwrap();
        sim.physics.scene.bodies[prop.handle]
            .set_rotation(rapier2d::prelude::Rotation::new(i as f32 * 0.28), false);
        prop.foliage = [0.0, 0.0, 25.0, 0.0, 8.0, -6.0, 0.0, 0.0];
    }
    for i in 0..12 {
        sim.physics
            .make_outcrop(
                rock_raster(
                    [20 + i * 35, 1280],
                    40,
                    50,
                    137 + i as u32,
                    RockForm::Boulder,
                ),
                if i % 2 == 0 {
                    RockPlane::Background
                } else {
                    RockPlane::Foreground
                },
                true,
            )
            .unwrap();
    }
    if std::env::args().any(|a| a == "--rock-perf-test") {
        return fixed_rock_benchmark(&mut gpu, &mut sim);
    }
    if std::env::args().any(|a| a == "--perf-test") {
        return benchmark(&mut gpu, &mut sim);
    }
    for phase in 0..3 {
        if phase == 1 {
            let prop = &mut sim.physics.props[0];
            let r = prop.raster.as_mut().unwrap();
            for (i, m) in r.cells.iter_mut().enumerate() {
                if i % 3 == 0 {
                    *m = 0;
                }
            }
            if let Some(rig) = &mut prop.skeleton {
                for v in &mut rig.grid {
                    v[0] += 4.0;
                    v[1] -= 6.0;
                }
            }
            sim.physics.scene.bodies[prop.handle].set_translation(
                rapier2d::prelude::Vector::new(210.0 / PX, 1180.0 / PX),
                false,
            );
        }
        if phase == 2 {
            sim.camera = [80.9, 1040.1];
            gpu.reset_world(sim.tick);
        }
        // Warm caches before comparing identical frozen scenes.
        gpu.reference_objects = false;
        capture::read_frame(&mut gpu, &mut sim, [180.0, 1180.0])?;
        let indexed = capture::read_frame(&mut gpu, &mut sim, [180.0, 1180.0])?;
        gpu.reference_objects = true;
        let reference = capture::read_frame(&mut gpu, &mut sim, [180.0, 1180.0])?;
        let differences = indexed
            .iter()
            .zip(&reference)
            .filter(|(a, b)| a != b)
            .count();
        ensure!(
            differences == 0,
            "indexed render differs at {differences} channels, phase {phase}"
        );
    }
    println!(
        "GPU OBJECT PASS: indexed and full-loop frames are pixel-identical · rotated trees · moving foliage · all rock planes · damaged textures · skeleton updates · camera movement · cache reset"
    );
    Ok(())
}

fn benchmark(gpu: &mut Renderer, sim: &mut Simulation) -> Result<()> {
    for i in 0..60 {
        sim.physics
            .make_outcrop(
                rock_raster(
                    [50 + i % 12 * 26, 1290 - i / 12 * 12],
                    120,
                    110,
                    290 + i as u32,
                    RockForm::Boulder,
                ),
                if i % 2 == 0 {
                    RockPlane::Background
                } else {
                    RockPlane::Foreground
                },
                true,
            )
            .unwrap();
    }
    gpu.reference_shading = false;
    capture::read_frame(gpu, sim, [180.0, 1180.0])?;
    let optimized = capture::read_frame(gpu, sim, [180.0, 1180.0])?;
    gpu.reference_shading = true;
    let original = capture::read_frame(gpu, sim, [180.0, 1180.0])?;
    ensure!(
        optimized == original,
        "crowded benchmark changed rendered pixels"
    );
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("object throughput benchmark"),
        size: wgpu::Extent3d {
            width: gpu.config.width,
            height: gpu.config.height,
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
        "PERF {}: {} objects; 400x300 world; frozen scene, full-quality lighting",
        gpu.adapter_name,
        sim.physics.props.len()
    );
    for reference in [true, false, true, false] {
        gpu.reference_objects = false;
        gpu.reference_shading = reference;
        let mut prepare = Vec::new();
        let mut render = Vec::new();
        for frame in 0..22 {
            let start = std::time::Instant::now();
            gpu.prepare_with_environment(sim, [180.0, 1180.0], 1.0)?;
            let cpu = start.elapsed().as_secs_f64() * 1000.0;
            let start = std::time::Instant::now();
            let command = gpu.draw(&view);
            gpu.submit(command);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
            if frame >= 6 {
                prepare.push(cpu);
                render.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        prepare.sort_by(f64::total_cmp);
        render.sort_by(f64::total_cmp);
        println!(
            "{}: median CPU prepare {:.3} ms; encode + submit + GPU completion {:.3} ms",
            if reference {
                "all overlapping objects shaded"
            } else {
                "visible object shaded"
            },
            prepare[8],
            render[8]
        );
    }
    Ok(())
}

fn fixed_rock_benchmark(gpu: &mut Renderer, sim: &mut Simulation) -> Result<()> {
    sim.physics = Physics::new(190.0, 1200.0);
    for (x, seed) in [(160, 137), (330, 178)] {
        sim.physics
            .make_outcrop(
                rock_raster([x, 1390], 400, 420, seed, RockForm::Cliff),
                RockPlane::Actor,
                true,
            )
            .unwrap();
    }
    sim.tick = 2;
    gpu.environment.water.reference_fixed_buoyancy = false;
    let optimized = capture::read_frame(gpu, sim, [180.0, 1180.0])?;
    gpu.environment.water.reference_fixed_buoyancy = true;
    sim.tick += 2;
    let reference = capture::read_frame(gpu, sim, [180.0, 1180.0])?;
    ensure!(
        optimized == reference,
        "fixed-rock optimization changed rendered pixels"
    );
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fixed cliff physics benchmark"),
        size: wgpu::Extent3d {
            width: gpu.config.width,
            height: gpu.config.height,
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
        "FIXED ROCK PERF {}: two 400x420 anchored cliffs; live water steps, exact pixel match",
        gpu.adapter_name
    );
    for reference in [true, false, true, false] {
        gpu.environment.water.reference_fixed_buoyancy = reference;
        let mut samples = Vec::new();
        for frame in 0..14 {
            sim.tick += 2;
            gpu.prepare_with_environment(sim, [180.0, 1180.0], 1.0)?;
            let start = std::time::Instant::now();
            let command = gpu.draw(&view);
            gpu.submit(command);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
            if frame >= 4 {
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{}: median encode + submit + GPU completion {:.3} ms",
            if reference {
                "including fixed-cliff buoyancy"
            } else {
                "dynamic-only buoyancy"
            },
            samples[5]
        );
    }
    Ok(())
}
