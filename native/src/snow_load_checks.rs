//! Reproducible headless load scenes; diagnostic only, never part of the game loop.
use crate::renderer::Renderer;
use anyhow::Result;
use std::time::{Duration, Instant};
use strata_native::{
    physics::Physics,
    simulation::{Grain, Simulation},
    vegetation::{TreeShape, tree_raster_variant},
};
fn scene(mode: usize) -> Simulation {
    let mut s = Simulation::new(137);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.night = false;
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 220.0);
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
    for y in 260..300 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    if mode <= 1 {
        for y in 60..260 {
            for x in 25..375 {
                s.world.set(x, y, if mode == 0 { 2 } else { 21 });
            }
        }
    } else if mode == 2 {
        for i in 0..12000 {
            s.grains.push(Grain {
                x: 30.5 + (i % 340) as f32,
                y: 20.5 + (i / 340) as f32,
                vx: 0.0,
                vy: 0.0,
                mat: 21,
                seed: i + 1,
                color: 0,
                ember: 0.0,
                burning: 0.0,
            });
        }
    } else {
        for i in 0..5 {
            let x = 50 + i * 75;
            let r = tree_raster_variant(x, 259, 220, 137 + i as u32, TreeShape::Forked, false);
            let origin = r.origin;
            let width = r.width;
            let height = r.height;
            let cells = r.cells.clone();
            let id = s.physics.make_tree(r, [x as f32, 259.0], false).unwrap();
            for yy in 0..height {
                for xx in 0..width {
                    if cells[yy * width + xx] == 14 && (xx + yy) % 3 == 0 {
                        let q = [
                            xx as f32 + 0.5 - width as f32 * 0.5,
                            yy as f32 + 0.5 - height as f32 * 0.5,
                        ];
                        for _ in 0..2 {
                            s.snow.stick(
                                id,
                                q,
                                [
                                    origin[0] as f32 + xx as f32 + 0.5,
                                    origin[1] as f32 + yy as f32 + 0.5,
                                ],
                            );
                        }
                    }
                }
            }
        }
    }
    s
}
fn percent(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("snow load benchmark"),
        size: wgpu::Extent3d {
            width: 800,
            height: 600,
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
        "SNOW LOAD {}: 400x300 scene, 800x600 output, fixed 1/60, GPU wait, 30 warm + 120 measured, no UI/VSync",
        gpu.adapter_name
    );
    for (mode, name) in [
        "stone bank 70000",
        "snow bank 70000",
        "snow particles 12000",
        "snow crowns",
    ]
    .iter()
    .enumerate()
    {
        let mut s = scene(mode);
        gpu.reset_world(s.tick);
        let mut cpu = Vec::new();
        let mut prep = Vec::new();
        let mut draw = Vec::new();
        let mut total = Vec::new();
        let mut max_grains = 0;
        let mut max_caps = 0;
        for frame in 0..150 {
            let begin = Instant::now();
            while !gpu.environment_ready(&mut s)? {
                gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(20)),
                })?;
            }
            let start = Instant::now();
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            let step = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            gpu.advance_environment(&mut s)?;
            gpu.prepare(&s, [380.0, 100.0], 1.0)?;
            let prepare = start.elapsed().as_secs_f64() * 1000.0;
            let start = Instant::now();
            let command = gpu.draw(&view);
            gpu.submit(command);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })?;
            if frame >= 30 {
                cpu.push(step);
                prep.push(prepare);
                draw.push(start.elapsed().as_secs_f64() * 1000.0);
                total.push(begin.elapsed().as_secs_f64() * 1000.0);
            }
            max_grains = max_grains.max(s.grains.len());
            max_caps = max_caps.max(s.snow.caps.len());
        }
        println!(
            "{name}: step50={:.3} prep50={:.3} gpuwait50={:.3} total50={:.3} total95={:.3} total99={:.3} max_grains={max_grains} max_caps={max_caps}",
            percent(&mut cpu, 0.5),
            percent(&mut prep, 0.5),
            percent(&mut draw, 0.5),
            percent(&mut total, 0.5),
            percent(&mut total, 0.95),
            percent(&mut total, 0.99)
        );
        let mut digest = 0u64;
        for (&(cx, cy), c) in &s.world.chunks {
            for (i, &mat) in c.cells.iter().enumerate() {
                if mat != 0 {
                    let v = (cx as u64).wrapping_mul(0x9e3779b97f4a7c15)
                        ^ (cy as u64).rotate_left(17)
                        ^ (i as u64).rotate_left(33)
                        ^ mat as u64;
                    digest = digest.wrapping_add(v.wrapping_mul(0xbf58476d1ce4e5b9));
                }
            }
        }
        for g in &s.grains {
            for v in [g.x, g.y, g.vx, g.vy] {
                digest = digest.rotate_left(11) ^ v.to_bits() as u64;
            }
            digest ^= g.mat as u64;
        }
        println!("STATE {name}: {digest:016x} grains={}", s.grains.len());
    }
    Ok(())
}
