//! Exercise the same cloud functions as the sky fragment shader on the GPU.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use wgpu::util::DeviceExt;
const W: usize = 400;
const H: usize = 240;
struct CloudTest {
    pipeline: wgpu::ComputePipeline,
    uniform: wgpu::Buffer,
    output: wgpu::Buffer,
    read: wgpu::Buffer,
    bind: wgpu::BindGroup,
}
impl CloudTest {
    fn new(gpu: &Renderer) -> Self {
        let uniform = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cloud fixtures"),
                contents: bytemuck::cast_slice(&[0.0f32; 8]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let output = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud pixels"),
            size: (W * H * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud readback"),
            size: (W * H * 16) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let source = format!(
            "fn palette(m:u32)->vec3<f32>{{return vec3<f32>(0);}}\n{}\n{}\n{}",
            include_str!("rock.wgsl"),
            include_str!("cloud.wgsl"),
            r#"
struct CloudParams {position:vec4<f32>,lighting:vec4<f32>};
@group(0) @binding(0) var<uniform> cp:CloudParams;
@group(0) @binding(1) var<storage,read_write> result:array<vec4<u32>>;
@compute @workgroup_size(8,8) fn check(@builtin(global_invocation_id) id:vec3<u32>) {
 if id.x>=400u||id.y>=240u{return;}
 let q=vec2<f32>(id.xy)+cp.position.xy;
 var cloud=procedural_clouds(q,i32(cp.position.z),cp.position.w,cp.lighting.x);

 result[id.y*400u+id.x]=vec4<u32>(vec3<u32>(round(cloud.rgb*255.0)),u32(cloud.a));
}"#
        );
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("procedural cloud diagnostics"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("cloud diagnostics"),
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
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        Self {
            pipeline,
            uniform,
            output,
            read,
            bind,
        }
    }
    fn sample(
        &self,
        gpu: &Renderer,
        origin: [f32; 2],
        seed: u32,
        seconds: f32,
        night: bool,
    ) -> Result<Vec<[u32; 4]>> {
        let params = [
            origin[0],
            origin[1],
            seed as f32,
            seconds,
            if night { 1.0 } else { 0.0 },
            0.0,
            0.0,
            0.0,
        ];
        self.sample_params(gpu, params)
    }
    fn sample_params(&self, gpu: &Renderer, params: [f32; 8]) -> Result<Vec<[u32; 4]>> {
        gpu.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&params));
        let mut e = gpu.device.create_command_encoder(&Default::default());
        {
            let mut p = e.begin_compute_pass(&Default::default());
            p.set_pipeline(&self.pipeline);
            p.set_bind_group(0, &self.bind, &[]);
            p.dispatch_workgroups(50, 30, 1);
        }
        e.copy_buffer_to_buffer(&self.output, 0, &self.read, 0, (W * H * 16) as u64);
        gpu.queue.submit([e.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        self.read
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        gpu.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(20)),
        })?;
        rx.recv()??;
        let data = self.read.slice(..).get_mapped_range()?;
        let result = data
            .as_chunks::<16>()
            .0
            .iter()
            .map(|c| {
                std::array::from_fn(|i| u32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()))
            })
            .collect();
        drop(data);
        self.read.unmap();
        Ok(result)
    }
}
fn preview(path: &str, data: &[[u32; 4]], night: bool) -> Result<()> {
    let mut pixels = vec![0u8; W * 2 * H * 2 * 3];
    for y in 0..H {
        for x in 0..W {
            let p = data[y * W + x];
            let t = y as f32 / H as f32;
            let background = if night {
                [20.0 + 13.0 * t, 39.0 + 18.0 * t, 53.0 + 18.0 * t]
            } else {
                [89.0 + 24.0 * t, 153.0 + 26.0 * t, 180.0 + 18.0 * t]
            };
            let rgb: [u8; 3] = std::array::from_fn(|c| {
                if p[3] > 0 {
                    p[c] as u8
                } else {
                    background[c] as u8
                }
            });
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = ((y * 2 + dy) * W * 2 + x * 2 + dx) * 3;
                    pixels[i..i + 3].copy_from_slice(&rgb);
                }
            }
        }
    }
    capture::write_ppm(path, (W * 2) as u32, (H * 2) as u32, &pixels)
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let test = CloudTest::new(&gpu);
    let day = test.sample(&gpu, [0.0, -65.0], 137, 0.0, false)?;
    ensure!(
        day == test.sample(&gpu, [0.0, -65.0], 137, 0.0, false)?,
        "same world seed changed cloud shapes"
    );
    let other = test.sample(&gpu, [0.0, -65.0], 138, 0.0, false)?;
    ensure!(
        day.iter().zip(&other).filter(|(a, b)| a != b).count() > 2000,
        "cloud seeds lack variation"
    );
    let moving = test.sample(&gpu, [0.0, -65.0], 137, 20.0, false)?;
    ensure!(
        day.iter().zip(&moving).filter(|(a, b)| a != b).count() > 1000,
        "sky volume did not drift"
    );
    let streamed = test.sample(&gpu, [128.0, -65.0], 137, 0.0, false)?;
    for y in 0..H {
        for x in 0..W - 128 {
            ensure!(
                streamed[y * W + x] == day[y * W + x + 128],
                "clouds depend on chunk-local coordinates"
            );
        }
    }
    let night = test.sample(&gpu, [0.0, -65.0], 137, 0.0, true)?;
    let tones = day
        .iter()
        .filter(|p| p[3] > 0)
        .map(|p| [p[0], p[1], p[2]])
        .collect::<std::collections::HashSet<_>>();
    let covered = day.iter().filter(|p| p[3] > 0).count();
    ensure!(
        tones.len() == 3 && covered > 1000 && covered < W * H,
        "clouds lack open sky or shaded volume: {covered} pixels, {} tones",
        tones.len()
    );
    ensure!(
        day.iter()
            .zip(&night)
            .all(|(a, b)| a[3] == b[3] && a[..3].iter().zip(&b[..3]).all(|(x, y)| y <= x)),
        "night cloud lighting changed silhouettes or brightened clouds"
    );
    // Adjacent world pixels retain detail instead of sharing coarse 2x2 blocks.
    let mut detailed_blocks = 0;
    for y in (1..H - 1).step_by(2) {
        for x in (0..W - 1).step_by(2) {
            let p = day[y * W + x];
            if p != day[y * W + x + 1] || p != day[(y + 1) * W + x] || p != day[(y + 1) * W + x + 1]
            {
                detailed_blocks += 1;
            }
        }
    }
    ensure!(detailed_blocks > 100, "clouds still use coarse 2x2 blocks");
    preview("/tmp/strata-clouds-day.ppm", &day, false)?;
    preview("/tmp/strata-clouds-night.ppm", &night, true)?;
    celestial_occlusion(&mut gpu, &test)?;
    println!(
        "GPU CLOUDS PASS: {covered} cloud pixels · {} volume tones · seeded shapes · continuous volume drift · stable across chunks · day/night",
        tones.len()
    );
    Ok(())
}

fn celestial_occlusion(gpu: &mut Renderer, test: &CloudTest) -> Result<()> {
    use strata_native::{physics::Physics, simulation::Simulation};
    let mut s = Simulation::new(137);
    s.physics = Physics::new(30.0, 1100.0);
    s.teleport(30.0, 1100.0);
    s.camera = [0.0, 1024.0];
    s.free_camera = true;
    s.weather.enabled = false;
    for cy in 7..11 {
        for cx in 0..5 {
            s.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| s.world.terrain.generate(cx, cy));
        }
    }
    let mut seconds = None;
    for t in [1.0, 40.0, 80.0, 120.0, 240.0, 400.0, 800.0] {
        let probe = test.sample(gpu, [0.0, 0.0], 137, t, false)?;
        let count = (24..59)
            .flat_map(|y| (277..312).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                (x as f32 - 294.0).hypot(y as f32 - 41.0) <= 17.0 && probe[y * W + x][3] > 0
            })
            .count();
        if count > 100 {
            seconds = Some(t);
            break;
        }
    }
    let seconds = seconds.ok_or_else(|| {
        anyhow::anyhow!("cloud volume never crossed the celestial body in diagnostic times")
    })?;
    for night in [false, true] {
        s.night = night;
        let clouds = test.sample(gpu, [0.0, 0.0], 137, seconds, night)?;
        let frame = capture::read_frame_at(gpu, &mut s, [160.0, 1100.0], seconds)?;
        if !night {
            capture::write_ppm("/tmp/strata-clouds-world.ppm", 800, 600, &frame)?;
        }
        let mut count = 0;
        for y in 24..59 {
            for x in 277..312 {
                if (x as f32 - 294.0).hypot(y as f32 - 41.0) > 17.0 {
                    continue;
                }
                let p = clouds[y * W + x];
                if p[3] == 0 {
                    continue;
                }
                let i = (y * 2 * 800 + x * 2) * 3;
                ensure!(
                    (0..3).all(|c| (frame[i + c] as i32 - p[c] as i32).abs() <= 1),
                    "celestial body drew over a cloud at {x},{y}, night={night}"
                );
                count += 1;
            }
        }
        ensure!(
            count > 100,
            "occlusion fixture must cover the celestial body"
        );
    }
    println!("GPU OCCLUSION PASS: clouds cover sun and moon");
    Ok(())
}
