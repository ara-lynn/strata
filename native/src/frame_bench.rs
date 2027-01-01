//! Headless whole-frame measurement, with the native UI and fixed-tick environment.
use crate::{
    editor_ui::{self, Layout},
    renderer::Renderer,
};
use anyhow::Result;
use std::time::{Duration, Instant};
use strata_native::{
    editor::Editor,
    fire::FireSource,
    simulation::{Input, Simulation},
    terrain::CHUNK,
};

fn percentile(values: &mut [f64], p: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() as f64 * p).ceil() as usize).saturating_sub(1)]
}
fn forest() -> Simulation {
    let mut s = Simulation::new(137);
    s.camera = [2048.0, s.world.terrain.surface(2248) as f32 - 170.0];
    s.teleport(2248.0, s.world.terrain.surface(2248) as f32 - 19.0);
    s.free_camera = true;
    s.weather.enabled = false;
    // Prepare the initial route outside timing; ordinary streaming remains enabled
    // throughout movement, including integration of generated chunks.
    let cy = (s.camera[1] as i32).div_euclid(CHUNK);
    for y in cy - 4..=cy + 7 {
        for x in 12..=28 {
            s.world
                .chunks
                .entry((x, y))
                .or_insert_with(|| s.world.terrain.generate(x, y));
        }
    }
    s
}
pub fn run() -> Result<()> {
    if std::env::args().any(|a| a == "--hot-catalogue") {
        let root = strata_native::game_data::initial()
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("an external game pack is required"))?;
        strata_native::catalog::reload_library(root)?;
    }
    if std::env::args().any(|a| a == "--edit-catalogue") {
        let root = strata_native::game_data::initial()
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("external game pack required"))?;
        let mut file: strata_native::catalog::MaterialFile =
            strata_native::editor_assets::read_json(&root.join("catalog/materials.json"))?;
        if let Some(stone) = file.materials.iter_mut().find(|d| d.id == 2) {
            stone.color[0] = stone.color[0].saturating_add(1);
        }
        strata_native::editor_assets::merge_material_library(root, &mut file)?;
        let next = strata_native::catalog::Catalog::parse(
            &serde_json::to_string(&file)?,
            &strata_native::game_data::initial().objects,
        )?;
        strata_native::catalog::validate_update(&next)?;
        strata_native::catalog::install(next);
    }
    let _content_watcher = strata_native::content_reload::Watcher::start();
    let profile = std::env::args().any(|a| a == "--profile-frames");
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.reference_stone_texture = std::env::args().any(|a| a == "--reference-stone-texture");
    gpu.reference_cave_relief = std::env::args().any(|a| a == "--reference-cave-relief");
    let reference_all = std::env::args().any(|a| a == "--reference-frame-work");
    let reference_water =
        reference_all || std::env::args().any(|a| a == "--reference-water-passes");
    gpu.reference_player_shadows = reference_all;
    gpu.environment.water.reference_full_stamp = reference_water;
    gpu.environment.water.reference_full_exchange = reference_water;
    gpu.resize(1000, 800);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("whole-frame benchmark"),
        size: wgpu::Extent3d {
            width: 1000,
            height: 800,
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
        "FRAME {}: seed 137; 1000x800 native UI, 400x300 scene; 90 warmup + 300 measured; fixed tick 1/60; GPU completion included; no window/VSync",
        gpu.adapter_name
    );
    for scenario in ["forest travel", "water and fire", "editor terrain brush"] {
        let editing = scenario == "editor terrain brush";
        let mut sim = if scenario == "water and fire" {
            crate::audit_checks::scene(0)
        } else {
            forest()
        };
        if scenario == "water and fire" {
            sim.physics
                .spawn(strata_native::physics::BodyKind::Crate, 120.0, 140.0);
            sim.physics
                .spawn(strata_native::physics::BodyKind::Rock, 240.0, 140.0);
        }
        if std::env::args().any(|a| a == "--no-tree-prefetch") {
            sim.forest.set_prefetch_enabled(false);
        }
        gpu.reset_world(sim.tick);
        let mut editor = Editor::default();
        editor.enabled = editing;
        editor.paused = editing;
        let layout = Layout::new([1000, 800], 1.0, editing);
        gpu.ui_visible = true;
        gpu.editor_light = editing;
        gpu.set_viewport([layout.area.x, layout.area.y, layout.area.w, layout.area.h]);
        let mut total = Vec::new();
        let mut cpu = Vec::new();
        let mut max_bodies = 0;
        for frame in 0..390 {
            let begin = Instant::now();
            if scenario == "forest travel" {
                sim.camera[0] += 1.2;
            }
            sim.physics.stream_bodies_in_world(&sim.world, sim.camera);
            sim.world.stream(sim.camera);
            let streamed = Instant::now();
            let bodies_before = sim.physics.props.len();
            let aim = [sim.camera[0] + 220.0, sim.camera[1] + 150.0];
            let stepped;
            if editing {
                let x = sim.camera[0] as i32 + 100 + (frame % 80);
                let y = sim.world.terrain.surface(x) + 3;
                sim.world.set(x, y, if frame % 160 < 80 { 3 } else { 2 });
                stepped = Instant::now();
                gpu.synchronize_environment(&mut sim)?;
            } else {
                while !gpu.environment_ready(&mut sim)? {
                    gpu.device.poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_secs(20)),
                    })?;
                }
                sim.step(&Input::default(), aim, 1.0 / 60.0);
                if scenario == "water and fire" {
                    sim.fire.sources.push(FireSource {
                        position: [180.0, 125.0, 5.0, 1.0],
                        flow: [60.0, -15.0, 0.0, 0.0],
                    });
                }
                stepped = Instant::now();
                gpu.advance_environment(&mut sim)?;
            }
            let environment = Instant::now();
            let mut ui =
                editor_ui::build(&editor, &sim, &layout, [0.0, 0.0], "Benchmark", "", None);
            gpu.ui.prepare(&gpu.queue, &mut ui, [1000, 800], None, 0);
            let ui_done = Instant::now();
            gpu.prepare(&sim, aim, 1.0)?;
            let prepared = begin.elapsed().as_secs_f64() * 1000.0;
            let rendered = Instant::now();
            let cmd = gpu.draw(&view);
            gpu.submit(cmd);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })?;
            let elapsed = begin.elapsed().as_secs_f64() * 1000.0;
            if profile
                && (elapsed > 25.0
                    || stepped.duration_since(streamed).as_secs_f64() * 1000.0 > 6.0
                    || bodies_before != sim.physics.props.len())
            {
                let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1000.0;
                println!(
                    "STAGES {scenario} frame={frame} x={:.1} total={elapsed:.3} stream={:.3} step={:.3} environment={:.3} ui={:.3} prepare={:.3} gpu={:.3} bodies={}->{} terrain_bytes={}",
                    sim.camera[0],
                    ms(begin, streamed),
                    ms(streamed, stepped),
                    ms(stepped, environment),
                    ms(environment, ui_done),
                    ms(ui_done, rendered),
                    rendered.elapsed().as_secs_f64() * 1000.0,
                    bodies_before,
                    sim.physics.props.len(),
                    gpu.terrain_upload_bytes
                );
            }
            if frame >= 90 {
                total.push(elapsed);
                cpu.push(prepared);
            }
            max_bodies = max_bodies.max(sim.physics.props.len());
        }
        if profile {
            println!(
                "PREFETCH {scenario}: hits={} synchronous_fallback={}",
                sim.forest.prefetch_stats()[0],
                sim.forest.prefetch_stats()[1]
            );
        }
        let over = total.iter().filter(|&&v| v > 1000.0 / 60.0).count();
        let max = total.iter().copied().fold(0.0, f64::max);
        println!(
            "{scenario}: total p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} ms; CPU+encode p50 {:.3} ms; >16.67 ms {over}/300; max active bodies {max_bodies}; resident {}",
            percentile(&mut total, 0.5),
            percentile(&mut total, 0.95),
            percentile(&mut total, 0.99),
            max,
            percentile(&mut cpu, 0.5),
            sim.world.chunks.len()
        );
    }
    Ok(())
}

/// Paired measurement of the hot mass reduction, without shader or I/O costs.
pub fn catalog_bench() -> Result<()> {
    let catalog_lease = strata_native::catalog::get();
    let table = catalog_lease.material_table();
    let cells: Vec<u8> = (0..262144u32)
        .map(|i| ((i.wrapping_mul(374761393) ^ (i >> 7)) % 18) as u8)
        .collect();
    let legacy = |cells: &[u8]| -> f32 {
        cells
            .iter()
            .filter(|&&m| m != 0)
            .map(|&m| {
                let d = match m {
                    2 | 4 => 81.0,
                    6 | 7 => 63.0,
                    1 | 10 | 12 | 5 => 51.0,
                    8 | 15 => 18.0,
                    14 => 0.0,
                    17 => 12.0,
                    _ => 45.0,
                };
                d / 256.0
            })
            .sum()
    };
    let configured = |cells: &[u8]| -> f32 {
        cells
            .iter()
            .filter(|&&m| m != 0)
            .map(|&m| table[m as usize].density / 256.0)
            .sum()
    };
    anyhow::ensure!(
        legacy(&cells).to_bits() == configured(&cells).to_bits(),
        "benchmark requires the default density catalog"
    );
    let mut old = Vec::new();
    let mut new = Vec::new();
    for _ in 0..25 {
        let t = Instant::now();
        std::hint::black_box(legacy(std::hint::black_box(&cells)));
        old.push(t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        std::hint::black_box(configured(std::hint::black_box(&cells)));
        new.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "CATALOG CPU: 262144 material cells, alternating 25 pairs, exact mass; legacy match median {:.3} ms p95 {:.3} ms; dense table median {:.3} ms p95 {:.3} ms",
        percentile(&mut old, 0.5),
        percentile(&mut old, 0.95),
        percentile(&mut new, 0.5),
        percentile(&mut new, 0.95)
    );
    Ok(())
}
