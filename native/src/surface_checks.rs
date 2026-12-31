use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{physics::Physics, simulation::Simulation, world::World};
use wgpu::util::DeviceExt;
pub(super) fn read_field(gpu: &Renderer) -> Result<Vec<[u32; 2]>> {
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diagnostic surface field"),
        size: 512 * 512 * 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut e = gpu.device.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu.surface_relief.field,
            mip_level: 0,
            origin: Default::default(),
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4096),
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
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(20)),
    })?;
    rx.recv()??;
    let data = read.slice(..).get_mapped_range()?;
    Ok(data
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| {
            [
                u32::from_le_bytes(b[..4].try_into().unwrap()),
                u32::from_le_bytes(b[4..].try_into().unwrap()),
            ]
        })
        .collect())
}
fn texture_compat(gpu: &Renderer) -> Result<()> {
    let cases: Vec<[f64; 5]> =
        serde_json::from_str(include_str!("../tests/stone-texture-compat.json"))?;
    let inputs: Vec<[f32; 4]> = cases
        .iter()
        .map(|c| [c[0] as f32, c[1] as f32, c[2] as f32, 0.0])
        .collect();
    let buffer = gpu
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("JS stone fixtures"),
            contents: bytemuck::cast_slice(&inputs),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let result = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("WGSL stone results"),
        size: cases.len() as u64 * 16,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let source = format!(
        "fn palette(m:u32)->vec3<f32>{{return vec3<f32>(0);}}\n{}\n{}",
        include_str!("rock.wgsl"),
        r#"
@group(0) @binding(0) var<storage,read> fixtures:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> results:array<vec4<f32>>;
@compute @workgroup_size(64) fn check(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=arrayLength(&fixtures){return;}let f=fixtures[id.x];results[id.x]=vec4<f32>(stone_detail(u32(f.x),f.yz),0,0);
}"#
    );
    let shader = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("JS to WGSL rock parity"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("stone compatibility"),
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
                resource: buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: result.as_entire_binding(),
            },
        ],
    });
    let mut e = gpu.device.create_command_encoder(&Default::default());
    {
        let mut p = e.begin_compute_pass(&Default::default());
        p.set_pipeline(&pipeline);
        p.set_bind_group(0, &bind, &[]);
        p.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
    }
    gpu.queue.submit([e.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &result, cases.len() as u64 * 16)?;
    let mut error = 0.0_f64;
    for (case, b) in cases.iter().zip(bytes.as_chunks::<16>().0) {
        let shade = f32::from_le_bytes(b[..4].try_into().unwrap()) as f64;
        let vein = f32::from_le_bytes(b[4..8].try_into().unwrap()) as f64;
        error = error.max((case[3] - shade).abs());
        ensure!(
            (case[3] - shade).abs() < 0.0005 && (case[4] - vein).abs() < 0.001,
            "JS stone mismatch {case:?}: {shade}, {vein}"
        );
    }
    println!(
        "PASS JS rock textures: {} reference samples, max shade error {error:.6}",
        cases.len()
    );
    Ok(())
}
fn underside(x: i32) -> i32 {
    1340 + (x as f32 * 0.025).sin().mul_add(5.0, 0.0).floor() as i32
        + 25
        + (x as f32 * 0.035).sin().mul_add(6.0, 0.0).floor() as i32
        - 1
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    texture_compat(&gpu)?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 8..13 {
        for cx in 0..5 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    for y in 1200..1600 {
        for x in 0..640 {
            s.world.set(x, y, 0);
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().background[i] = 2;
        }
    }
    for y in 1200..1240 {
        for x in 0..640 {
            s.world.set(x, y, 2);
        }
    }
    for x in 60..311 {
        let bottom = underside(x);
        let top = 1340 + (x as f32 * 0.025).sin().mul_add(5.0, 0.0).floor() as i32;
        for y in top..=bottom {
            s.world.set(x, y, 2);
        }
    }
    for y in 1490..1600 {
        for x in 0..640 {
            s.world.set(
                x,
                y,
                if x < 130 {
                    1
                } else if x < 250 {
                    6
                } else {
                    2
                },
            );
        }
    }
    for x in 340..365 {
        s.world.set(x, 1410, 2);
    }
    s.physics = Physics::new(1200.0, 1320.0);
    s.teleport(1200.0, 1320.0);
    s.camera = [0.0, 1260.0];
    s.night = true;
    s.free_camera = true;
    s.weather.enabled = false;
    let aim = [1250.0, 1320.0];
    let dark = capture::read_frame(&mut gpu, &mut s, aim)?;
    let field = read_field(&gpu)?;
    let origin = [-48, 1184];
    let lookup = |field: &[[u32; 2]], x: i32, y: i32| {
        field[((y - origin[1]) * 512 + x - origin[0]) as usize]
    };
    ensure!(
        lookup(&field, 350, 1410)[0] != u32::MAX,
        "one-pixel ledge disappeared from the distance field"
    );
    let edge = underside(160);
    let old = lookup(&field, 160, edge + 6);
    ensure!(
        old[0] != u32::MAX,
        "GPU distance field has no platform edge"
    );
    let point = [
        (old[0] & 65535) as i32 + origin[0],
        (old[0] >> 16) as i32 + origin[1],
    ];
    ensure!(
        (point[0] - 160).abs() < 3 && (point[1] - edge).abs() < 3,
        "nearest surface is wrong: {point:?}"
    );
    ensure!(
        (old[1] >> 8) & 255 > 220,
        "platform core lacks rear backing"
    );
    let end = lookup(&field, 60, underside(60) + 5);
    ensure!(
        (end[1] >> 8) & 255 < 180,
        "breakable platform end must expose a recess"
    );
    let energy = |image: &[u8], x: i32, y: i32| -> u64 {
        let mut total = 0;
        for yy in y - 2..=y + 2 {
            for xx in x - 3..=x + 3 {
                let i = (((yy - 1260) * 2) * 800 + xx * 2) as usize * 3;
                total += image[i..i + 3].iter().map(|v| *v as u64).sum::<u64>();
            }
        }
        total
    };
    s.effects.flash(
        [155.0, edge as f32 + 23.0],
        145.0,
        [1.0, 0.76, 0.35],
        3.0,
        10.0,
    );
    let lit = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        energy(&lit, 160, edge + 6) > energy(&dark, 160, edge + 6) * 3,
        "nearby light did not reveal rounded shoulder"
    );
    ensure!(
        energy(&lit, 160, edge - 1) > energy(&lit, 160, edge - 17),
        "wide platform contour is not readable"
    );
    capture::write_ppm("/tmp/strata-cave-relief-lit.ppm", 800, 600, &lit)?;
    s.camera[0] = 16.0;
    let scrolled = capture::read_frame(&mut gpu, &mut s, aim)?;
    for y in 1430..1460 {
        for x in 130..150 {
            let a = (((y - 1260) * 2) * 800 + x * 2) as usize * 3;
            let b = (((y - 1260) * 2) * 800 + (x - 16) * 2) as usize * 3;
            ensure!(
                lit[a..a + 3] == scrolled[b..b + 3],
                "fixed rear texture moved with the camera"
            );
        }
    }
    s.camera[0] = 0.0;
    s.effects = Default::default();
    let unlit = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        unlit == dark,
        "rounded shoulders glow after the source disappears"
    );
    s.effects.flash(
        [160.0, edge as f32 + 3.0],
        145.0,
        [1.0, 0.76, 0.35],
        3.0,
        10.0,
    );
    let close = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        energy(&close, 160, edge - 5) > energy(&dark, 160, edge - 5) * 2,
        "nearby light was absorbed per sample instead of penetrating the rock cut"
    );
    s.effects = Default::default();
    for y in edge - 12..=edge {
        for x in 148..173 {
            s.world.set(x, y, 0);
        }
    }
    let _ = capture::read_frame(&mut gpu, &mut s, aim)?;
    let edited = read_field(&gpu)?;
    ensure!(
        lookup(&edited, 160, edge + 6)[0] != old[0],
        "terrain edits did not invalidate cached contour"
    );
    capture::write_ppm("/tmp/strata-cave-relief-dark.ppm", 800, 600, &dark)?;
    backgrounds(&mut gpu)?;
    cave_preview(&mut gpu)?;
    println!(
        "GPU SURFACE PASS: broad contours, light-driven rounded shoulders, world-locked opaque rear, recessed breakable ends, cache invalidation"
    );
    Ok(())
}

fn backgrounds(gpu: &mut Renderer) -> Result<()> {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(30.0, 1100.0);
    s.teleport(30.0, 1100.0);
    s.camera = [0.0, 1024.0];
    s.weather.enabled = false;
    s.free_camera = true;
    for cy in 7..11 {
        for cx in 0..5 {
            s.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| s.world.terrain.generate(cx, cy));
        }
    }
    s.night = true;
    let mut night = Vec::new();
    let mut seconds = 0.0;
    let colors: [[u8; 3]; 7] = [
        [119, 139, 130],
        [141, 159, 142],
        [164, 180, 156],
        [188, 200, 172],
        [209, 216, 183],
        [226, 229, 196],
        [237, 240, 211],
    ];
    let mut tones = std::collections::HashSet::new();
    let mut count = 0;
    // Check lunar detail when drift has exposed the disk. Cloud occlusion
    // of the sun and moon is verified separately by --cloud-test.
    for frame in 0..32 {
        seconds = frame as f32 * 80.0;
        night = capture::read_frame_at(gpu, &mut s, [160.0, 1100.0], seconds)?;
        count = 0;
        tones.clear();
        for y in 22..=60 {
            for x in 275..=313 {
                if (x as f32 - 294.0).hypot(y as f32 - 41.0) > 19.0 {
                    continue;
                }
                let i = (y * 2 * 800 + x * 2) * 3;
                let pixel = &night[i..i + 3];
                if let Some(tone) = colors.iter().position(|c| {
                    c.iter()
                        .zip(pixel)
                        .all(|(a, b)| (*a as i32 - *b as i32).abs() <= 1)
                }) {
                    tones.insert(tone);
                    count += 1;
                }
            }
        }
        if count > 1050 && tones.len() >= 4 {
            break;
        }
    }
    ensure!(
        count > 1050 && tones.len() >= 4,
        "full moon lacks pixel detail: {count} pixels, {} tones",
        tones.len()
    );
    s.camera[0] = 127.0;
    let a = capture::read_frame_at(gpu, &mut s, [160.0, 1100.0], seconds)?;
    s.camera[0] = 128.0;
    let b = capture::read_frame_at(gpu, &mut s, [160.0, 1100.0], seconds)?;
    for y in 20..65 {
        for x in 258..303 {
            let i = (y * 2 * 800 + x * 2) * 3;
            ensure!(
                a[i..i + 3] == b[i..i + 3],
                "sky jumped at the chunk boundary"
            );
        }
    }
    s.camera[0] = 0.0;
    s.night = false;
    let day = capture::read_frame(gpu, &mut s, [160.0, 1100.0])?;
    ensure!(day != night, "day/night backgrounds are identical");
    capture::write_ppm("/tmp/strata-parallax-night.ppm", 800, 600, &night)?;
    capture::write_ppm("/tmp/strata-parallax-day.ppm", 800, 600, &day)?;
    println!(
        "PASS parallax sky: detailed full moon ({count} art pixels) · layered forest · no chunk-boundary jump"
    );
    Ok(())
}
fn cave_preview(gpu: &mut Renderer) -> Result<()> {
    let mut s = Simulation::new(137);
    s.weather.enabled = false;
    for cy in 8..14 {
        for cx in 0..6 {
            s.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| s.world.terrain.generate(cx, cy));
        }
    }
    let mut player = None;
    'find: for y in 1300..1480 {
        for x in 120..440 {
            if (0..20).all(|dy| (-4..=4).all(|dx| s.world.get(x + dx, y + dy) == Some(0)))
                && (20..40).any(|dy| s.world.solid(x, y + dy))
            {
                player = Some([x as f32, y as f32]);
                break 'find;
            }
        }
    }
    let p = player.ok_or_else(|| anyhow::anyhow!("no cave for preview"))?;
    s.teleport(p[0], p[1]);
    s.camera = [(p[0] - 190.0).max(0.0), p[1] - 80.0];
    s.free_camera = true;
    s.night = true;
    for _ in 0..20 {
        s.step(&Default::default(), [p[0] + 150.0, p[1] + 40.0], 1.0 / 60.0);
    }
    let frame = capture::read_frame(gpu, &mut s, [p[0] + 150.0, p[1] + 40.0])?;
    capture::write_ppm("/tmp/strata-native-cave.ppm", 800, 600, &frame)?;
    Ok(())
}
