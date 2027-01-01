//! GPU/CPU cellular identity oracle and native break-off scene.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    engine::block_partition as cells,
    physics::{PX, Physics},
    simulation::Simulation,
};
use wgpu::util::DeviceExt;
fn parity(gpu: &Renderer) -> Result<()> {
    let inputs: Vec<[i32; 8]> = (0..1024)
        .map(|i| {
            let legacy = i < 512;
            let scale = 1 + i % 2;
            let transform = if legacy {
                cells::Transform::new(scale as f32, 0.0)
            } else {
                cells::Transform::stretched(
                    [0.01, 0.1, 0.3, 1.7, 2.0][i as usize % 5],
                    [2.0, 0.1, 0.01, 0.05, 1.0][i as usize % 5],
                    [-180.0, -53.0, 37.0, 89.0, 135.0][i as usize % 5],
                )
            };
            let pos = if legacy {
                [(i * 37 % 601) - 180, (i * 71 % 419) - 130]
            } else {
                [(i * 137 % 18000) - 800, (i * 91 % 6000) - 400]
            };
            [
                pos[0],
                pos[1],
                if i % 2 == 0 { 137 } else { -1 },
                if legacy { scale } else { 0 },
                transform.matrix[0],
                transform.matrix[1],
                transform.matrix[2],
                transform.matrix[3],
            ]
        })
        .collect();
    let data = gpu
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cellular fixtures"),
            contents: bytemuck::cast_slice(&inputs),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let output = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cellular oracle"),
        size: inputs.len() as u64 * 48,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let shader=gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {label:Some("shared cellular identity"),source:wgpu::ShaderSource::Wgsl(format!("{}\n{}",include_str!("engine/block-partition.wgsl"),r#"
@group(0) @binding(0) var<storage,read> points:array<vec4<i32>>;
@group(0) @binding(1) var<storage,read_write> values:array<vec4<u32>>;
@compute @workgroup_size(64) fn check(@builtin(global_invocation_id) id:vec3<u32>) {
 if id.x*2u>=arrayLength(&points){return;}let p=points[id.x*2u];let m=points[id.x*2u+1u];
 var c=block_transformed(p.xy,bitcast<u32>(p.z),m);if p.w>0{c=block_sample(p.xy,bitcast<u32>(p.z),p.w);}
 values[id.x*3u]=vec4<u32>(bitcast<vec2<u32>>(c.key),bitcast<u32>(c.edge),c.hash);
 values[id.x*3u+1u]=bitcast<vec4<u32>>(c.bounds);
 values[id.x*3u+2u]=bitcast<vec4<u32>>(vec4<f32>(c.local,c.corner,0.0));
}"#).into())});
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("cell identity oracle"),
            layout: None,
            module: &shader,
            entry_point: Some("check"),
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
        pass.dispatch_workgroups(16, 1, 1);
    }
    gpu.queue.submit([e.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &output, inputs.len() as u64 * 48)?;
    for (p, b) in inputs.iter().zip(bytes.as_chunks::<48>().0) {
        let got: Vec<u32> = b
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        let expected = cells::transformed(
            [p[0], p[1]],
            p[2] as u32,
            cells::Transform {
                matrix: p[4..8].try_into().unwrap(),
            },
            true,
        );
        ensure!(
            got[0] as i32 == expected.key[0]
                && got[1] as i32 == expected.key[1]
                && got[3] == expected.hash,
            "CPU/GPU cellular identity mismatch {p:?}"
        );
        ensure!(
            (f32::from_bits(got[2]) - expected.edge).abs() < 0.0001,
            "CPU/GPU seam mismatch {p:?}"
        );
        ensure!(
            got[4..8].iter().map(|n| *n as i32).eq(expected.bounds),
            "CPU/GPU cell bounds mismatch"
        );
        ensure!(
            (f32::from_bits(got[10]) - expected.corner).abs() < 0.0002
                && f32::from_bits(got[8]) == expected.local[0]
                && f32::from_bits(got[9]) == expected.local[1],
            "CPU/GPU corner or local mismatch"
        );
    }
    println!(
        "CELLULAR GPU PARITY PASS: 1024 samples, rotated fractional scales, world edges/negative coordinates, exact IDs/hash/bounds/local and matching bisectors/corners"
    );
    Ok(())
}
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.world.structural_changes.clear();
    s.physics = Physics::new(80.0, 1490.0);
    s.teleport(80.0, 1490.0);
    s.camera = [0.0, 1280.0];
    s.free_camera = true;
    s.weather.enabled = false;
    s.night = true;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 8..13 {
        for cx in 0..5 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(2);
            c.anchors.fill(0);
            c.water.fill(0.0);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..600 {
        let roof = 1320 + (x as f32 * 0.023).sin().mul_add(10.0, 0.0) as i32;
        for y in 1200..roof {
            s.world.set(x, y, 2);
        }
        let floor = 1510 + (x as f32 * 0.032).sin().mul_add(9.0, 0.0) as i32;
        for y in floor..1660 {
            s.world.set(x, y, 2);
        }
    }
    for y in 1330..1500 {
        for x in 170..218 {
            if (y - 1350) * (y - 1350) / 500 + x < 235 {
                s.world.set(x, y, 2);
            }
        }
    }
    s.effects
        .flash([120.0, 1400.0], 260.0, [1.0, 0.77, 0.48], 4.5, 0.05);
    s.effects
        .flash([330.0, 1450.0], 200.0, [0.48, 0.7, 1.0], 3.0, 0.05);
    s
}
fn volume(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|m| **m != 0).count())
        .sum::<usize>()
        + s.physics.mineral_units()
        + s.grains.len()
        + s.physics.released_pixels.len()
}
fn skin_bytes(gpu: &Renderer) -> Result<Vec<u8>> {
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("skin readback"),
        size: 512 * 512 * 4,
        usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut e = gpu.device.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu.surface_relief.skin,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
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
    capture::read_storage(&gpu.device, &gpu.queue, &read, 512 * 512 * 4)
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(800, 600);
    parity(&gpu)?;
    let mut s = scene();
    let aim = [170.0, 1400.0];
    let image = capture::read_frame(&mut gpu, &mut s, aim)?;
    capture::write_ppm("/tmp/strata-cellular-before.ppm", 800, 600, &image)?;
    let builds = gpu.surface_relief.skin_builds;
    s.effects.flashes[0].position[0] += 15.0;
    capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        gpu.surface_relief.skin_builds == builds,
        "moving light rebakes stone skin"
    );
    s.effects.flashes[0].position[0] -= 15.0;
    let data = skin_bytes(&gpu)?;
    let origin = gpu.surface_relief.origin();
    let c = strata_native::catalog::get();
    let base = c.definition(2).color;
    let mut checked = 0;
    for y in 1290..1550 {
        for x in 10..390 {
            if s.world.get(x, y) != Some(2) {
                continue;
            }
            let i = ((y - origin[1]) * 512 + x - origin[0]) as usize * 4;
            if data[i..i + 3] == [0, 0, 0] {
                continue;
            }
            let expected = strata_native::stone_structure::color([x, y], 137, 1, base);
            let rgb = [
                (expected >> 16) as u8,
                (expected >> 8) as u8,
                expected as u8,
            ];
            ensure!(
                data[i..i + 3] == rgb,
                "GPU skin and fragment colors disagree at {x},{y}"
            );
            checked += 1;
        }
    }
    ensure!(checked > 1000, "missing edge stones");
    let before = volume(&s);
    let count = s.chip_stones([180.0, 1400.0], 32.0, false);
    ensure!(count > 20, "no cellular fragments");
    ensure!(volume(&s) == before, "chip changed volume");
    for p in &s.physics.props {
        let r = p.raster.as_ref().unwrap();
        let first = r.voxels()[0];
        let key = cells::sample([first.x, first.y], 137, 1).key;
        ensure!(
            r.voxels()
                .iter()
                .all(|v| cells::sample([v.x, v.y], 137, 1).key == key),
            "fragment crosses visible cellular joint"
        );
    }
    for tick in 0..24 {
        s.physics.step(
            &s.world,
            &mut s.player,
            strata_native::physics::PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    let frame = capture::read_frame(&mut gpu, &mut s, aim)?;
    capture::write_ppm("/tmp/strata-cellular-chipped.ppm", 800, 600, &frame)?;
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut s.world)?;
    let snap = strata_native::save::Snapshot::capture(&s)?;
    let restored = snap.restore()?;
    ensure!(
        restored.physics.mineral_units() == s.physics.mineral_units(),
        "saved fragments lost material"
    );
    for p in &mut s.physics.props {
        p.fracture_cooldown = 0.0;
    }
    let body = s.physics.props[0].handle;
    let point = s.physics.scene.bodies[body].translation() * PX;
    let n = s.physics.mineral_units();
    let gravel = s.physics.crack_rocks(point.x, point.y, 40.0, 24000);
    ensure!(
        !gravel.is_empty() && gravel.iter().all(|g| g.mat == 4),
        "second hit does not produce gravel"
    );
    ensure!(
        gravel.len() + s.physics.mineral_units() == n,
        "second hit changes volume"
    );
    // The plain-pixel mode must retain library IDs above31, independently of tree flags.
    let r = strata_native::fracture::Raster::from_full_voxels(
        &(0..10)
            .flat_map(|y| {
                (0..10).map(move |x| strata_native::fracture::Voxel {
                    x: 270 + x,
                    y: 1380 + y,
                    mat: 200,
                })
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut r = r;
    r.colors = vec![0xd67845; r.cells.len()];
    let id = s.physics.spawn_raster(r).unwrap();
    let instances = s.physics.instances([0.0, 1280.0]);
    ensure!(
        instances
            .iter()
            .any(|b| b.meta[0] == id as f32 && b.art[3] == 2.0),
        "library raster is not in eight-bit material mode"
    );
    capture::read_frame(&mut gpu, &mut s, aim)?;
    println!(
        "CELLULAR STONE GPU PASS: {checked} cached pixels match CPU colors · exact cells become bodies · source UV/colors preserved · save/restore · second impact gravel · conserved volume"
    );
    pattern_edits(&mut gpu)?;
    Ok(())
}

fn pattern_edits(gpu: &mut Renderer) -> Result<()> {
    use strata_native::{catalog, stone_structure::Profile};
    let previous = catalog::get();
    let mut file: catalog::MaterialFile = serde_json::from_str(catalog::MATERIALS_JSON)?;
    file.materials = previous.materials.clone();
    let mut s = scene();
    gpu.reset_world(s.tick);
    capture::read_frame(gpu, &mut s, [170.0, 1400.0])?;
    for (name, profile) in [
        (
            "small_rotated",
            Profile {
                size: Some(0.75),
                rotation: 37.0,
                rounding: 0.85,
                joint_width: 1.4,
                vein_contrast: 0.7,
                vein_depth: 1.3,
                seed: 731,
                ..Default::default()
            },
        ),
        (
            "large_rotated",
            Profile {
                size: Some(1.8),
                rotation: -63.0,
                rounding: 0.35,
                joint_width: 0.7,
                vein_contrast: 0.9,
                vein_depth: 0.6,
                seed: 111,
                ..Default::default()
            },
        ),
        (
            "tiny",
            Profile {
                size: Some(0.1),
                seed: 7,
                ..Default::default()
            },
        ),
        (
            "flat",
            Profile {
                size: Some(0.8),
                width: 2.0,
                height: 0.25,
                rotation: 17.0,
                rounding: 0.7,
                ..Default::default()
            },
        ),
        (
            "off",
            Profile {
                enabled: false,
                ..Default::default()
            },
        ),
        ("restored", Profile::default()),
    ] {
        file.materials
            .iter_mut()
            .find(|m| m.id == 2)
            .unwrap()
            .stone_structure = Some(profile);
        let next = catalog::Catalog::parse(&serde_json::to_string(&file)?, catalog::OBJECTS_JSON)?;
        catalog::validate_update(&next)?;
        catalog::install(next);
        let builds = gpu.surface_relief.skin_builds;
        let frame = capture::read_frame(gpu, &mut s, [170.0, 1400.0])?;
        ensure!(
            gpu.surface_relief.skin_builds > builds,
            "pattern edit did not invalidate cache"
        );
        capture::write_ppm(
            &format!("/tmp/strata-stone-pattern-{name}.ppm"),
            800,
            600,
            &frame,
        )?;
        let data = skin_bytes(gpu)?;
        let origin = gpu.surface_relief.origin();
        let pattern = profile.compile();
        let base = catalog::get().definition(2).color;
        let mut pixels = 0;
        for y in 1290..1550 {
            for x in 10..390 {
                if s.world.get(x, y) != Some(2) {
                    continue;
                }
                let i = ((y - origin[1]) * 512 + x - origin[0]) as usize * 4;
                if !profile.enabled {
                    ensure!(
                        data[i..i + 3] == [0, 0, 0],
                        "disabled pattern retains cached color"
                    );
                    continue;
                }
                if data[i..i + 3] == [0, 0, 0] {
                    continue;
                }
                let expected = pattern.color([x, y], 137, base);
                ensure!(
                    data[i..i + 3]
                        == [
                            (expected >> 16) as u8,
                            (expected >> 8) as u8,
                            expected as u8
                        ],
                    "custom pattern CPU/GPU color mismatch {name} at {x},{y}"
                );
                if [[1, 0], [-1, 0], [0, 1], [0, -1]]
                    .iter()
                    .any(|d| s.world.get(x + d[0], y + d[1]) == Some(0))
                {
                    let expected_height = pattern.surface([x, y], 137, base).1;
                    ensure!(
                        (f32::from(data[i + 3]) - expected_height * 255.0).abs() <= 1.1,
                        "CPU/GPU bevel depth mismatch {name} at {x},{y}"
                    );
                }
                pixels += 1;
            }
        }
        if profile.enabled {
            ensure!(pixels > 1000, "custom pattern has no edge pixels");
            let pieces =
                strata_native::stone_structure::impact(&s.world, [180.0, 1400.0], 32.0, true, 1);
            ensure!(
                !pieces.is_empty(),
                "rotated pattern did not detach a complete cell"
            );
            for raster in pieces {
                let key = pattern
                    .sample([raster.voxels()[0].x, raster.voxels()[0].y], 137, false)
                    .key;
                for v in raster.voxels() {
                    ensure!(
                        pattern.sample([v.x, v.y], 137, false).key == key,
                        "fracture crossed a visible cell"
                    );
                    let i = (v.y - raster.origin[1]) as usize * raster.width
                        + (v.x - raster.origin[0]) as usize;
                    ensure!(
                        raster.colors[i] == pattern.color([v.x, v.y], 137, base),
                        "fragment lost custom pattern"
                    );
                }
            }
        } else {
            ensure!(
                s.chip_stones([180.0, 1400.0], 32.0, false) == 0,
                "disabled pattern still uses patterned fracture"
            );
        }
        let b = gpu.surface_relief.skin_builds;
        s.effects.flashes[0].position[0] += 3.0;
        capture::read_frame(gpu, &mut s, [170.0, 1400.0])?;
        ensure!(
            gpu.surface_relief.skin_builds == b,
            "moving light rebuilds a custom pattern"
        );
        println!(
            "PATTERN EDIT GPU PASS {name}: {pixels} matching colors · cache refresh · fracture follows cells · light reuses cache"
        );
    }
    let id = (96..=253)
        .find(|id| !catalog::get().contains(*id))
        .expect("test material ID");
    let mut granite = file.materials.iter().find(|m| m.id == 2).unwrap().clone();
    granite.id = id;
    granite.key = "pattern_test_granite".into();
    granite.name = "Pattern test granite".into();
    granite.color = [150, 110, 125];
    granite.stone_structure = Some(Profile {
        size: Some(0.6),
        rotation: 55.0,
        rounding: 0.9,
        seed: 117,
        joint_width: 0.7,
        ..Default::default()
    });
    file.materials.push(granite);
    let next = catalog::Catalog::parse(&serde_json::to_string(&file)?, catalog::OBJECTS_JSON)?;
    catalog::validate_update(&next)?;
    catalog::install(next);
    for y in 1280..1580 {
        for x in 0..200 {
            if s.world.get(x, y) == Some(2) {
                s.world.set(x, y, id);
            }
        }
    }
    let frame = capture::read_frame(gpu, &mut s, [170.0, 1400.0])?;
    capture::write_ppm(
        "/tmp/strata-stone-pattern-independent.ppm",
        800,
        600,
        &frame,
    )?;
    let bytes = skin_bytes(gpu)?;
    let origin = gpu.surface_relief.origin();
    let live = catalog::get();
    let mut counts = [0usize; 2];
    for y in 1290..1550 {
        for x in 10..390 {
            let Some(mat) = s.world.get(x, y) else {
                continue;
            };
            if mat != 2 && mat != id {
                continue;
            }
            let i = ((y - origin[1]) * 512 + x - origin[0]) as usize * 4;
            if bytes[i..i + 3] == [0, 0, 0] {
                continue;
            }
            let expected =
                live.stone_pattern(mat)
                    .unwrap()
                    .color([x, y], 137, live.definition(mat).color);
            ensure!(
                bytes[i..i + 3]
                    == [
                        (expected >> 16) as u8,
                        (expected >> 8) as u8,
                        expected as u8
                    ],
                "independent material patterns shared parameters"
            );
            counts[usize::from(mat == id)] += 1;
        }
    }
    ensure!(
        counts.iter().all(|n| *n > 1000),
        "missing one of the independent material patterns"
    );
    println!(
        "INDEPENDENT PATTERNS GPU PASS: materials 2/{id}, {} + {} exact colors in one frame",
        counts[0], counts[1]
    );
    Ok(())
}

pub fn bench() -> Result<()> {
    use std::time::{Duration, Instant};
    fn p(v: &mut [f64], q: f64) -> f64 {
        v.sort_by(f64::total_cmp);
        v[((v.len() as f64 * q).ceil() as usize).saturating_sub(1)]
    }
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(400, 300);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stone benchmark"),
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
        "CELLULAR BENCH {}: 40 warmup +160 frames, GPU wait, reference/new alternating",
        gpu.adapter_name
    );
    for mode in ["light", "camera", "edit"] {
        for reference in [true, false, true, false] {
            let mut s = scene();
            gpu.reset_world(s.tick);
            gpu.reference_stone_texture = reference;
            capture::read_frame(&mut gpu, &mut s, [180.0, 1400.0])?;
            let mut full = Vec::new();
            let mut cpu = Vec::new();
            let mut cold = Vec::new();
            let mut warm = Vec::new();
            let builds = gpu.surface_relief.skin_builds;
            for n in 0..200 {
                let t = Instant::now();
                if mode == "camera" {
                    s.camera[0] = n as f32 * 0.8;
                }
                if mode == "edit" {
                    s.world
                        .set(225 + n % 100, 1500, if n % 2 == 0 { 2 } else { 0 });
                }
                s.effects.flashes[0].position[0] = 120.0 + (n as f32 * 0.03).sin() * 25.0;
                gpu.synchronize_environment(&mut s)?;
                gpu.prepare(&s, [180.0, 1400.0], 1.0)?;
                let prep = t.elapsed().as_secs_f64() * 1000.0;
                let b = gpu.surface_relief.contour_builds;
                let cmd = gpu.draw(&view);
                gpu.submit(cmd);
                gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(20)),
                })?;
                if n >= 40 {
                    let elapsed = t.elapsed().as_secs_f64() * 1000.0;
                    full.push(elapsed);
                    cpu.push(prep);
                    if gpu.surface_relief.contour_builds > b {
                        cold.push(elapsed)
                    } else {
                        warm.push(elapsed)
                    }
                }
            }
            let c = if cold.is_empty() {
                0.0
            } else {
                p(&mut cold, 0.5)
            };
            let w = if warm.is_empty() {
                0.0
            } else {
                p(&mut warm, 0.5)
            };
            println!(
                "{mode} {}: p50 {:.3} p95 {:.3} ms, CPU {:.3}; cached {w:.3} rebuild {c:.3}; skin builds {}",
                if reference { "reference" } else { "cellular" },
                p(&mut full, 0.5),
                p(&mut full, 0.95),
                p(&mut cpu, 0.5),
                gpu.surface_relief.skin_builds - builds
            );
        }
    }
    for radius in [20.0, 48.0] {
        let mut times = Vec::new();
        let mut max = 0;
        for _ in 0..12 {
            let mut s = scene();
            let t = Instant::now();
            let count = s.chip_stones([180.0, 1400.0], radius, false);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            max = max.max(count);
        }
        println!(
            "CHIP CPU radius {radius}: p50 {:.3} p95 {:.3} ms, max removed {max} pixels",
            p(&mut times, 0.5),
            p(&mut times, 0.95)
        );
    }
    Ok(())
}
