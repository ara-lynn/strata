//! Real GPU regressions for explicit emission, visibility and colored halos.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fracture::Raster,
    glow::Glow,
    outcrops::RockPlane,
    physics::{BodyKind, Physics},
    simulation::Simulation,
    world::World,
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.camera = [0.0, 1024.0];
    s.free_camera = true;
    s.night = true;
    s.weather.enabled = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for y in 8..=11 {
        for x in 0..4 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((x, y), c);
        }
    }
    s
}
fn blue() -> Glow {
    Glow {
        intensity: 2.5,
        color: [20, 55, 255],
        radius: 12.0,
    }
}
fn difference(a: &[u8], b: &[u8], region: [usize; 4]) -> [u64; 3] {
    let mut out = [0; 3];
    for y in region[1]..region[3] {
        for x in region[0]..region[2] {
            let i = (y * 2 * 800 + x * 2) * 3;
            for c in 0..3 {
                out[c] += a[i + c].saturating_sub(b[i + c]) as u64;
            }
        }
    }
    out
}
fn pair(gpu: &mut Renderer, s: &mut Simulation) -> Result<(Vec<u8>, Vec<u8>)> {
    gpu.disable_bloom = true;
    let off = capture::read_frame(gpu, s, [320.0, 1230.0])?;
    gpu.disable_bloom = false;
    let on = capture::read_frame(gpu, s, [320.0, 1230.0])?;
    Ok((on, off))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let id = s.physics.spawn(BodyKind::Crate, 180.0, 1150.0).unwrap();
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(on == off, "zero emission changed the frame");
    s.physics.configure_glow(id, blue());
    let (on, off) = pair(&mut gpu, &mut s)?;
    let d = difference(&on, &off, [189, 120, 198, 133]);
    ensure!(
        d[2] > 20 && d[2] > d[0] * 2,
        "colored halo missing/wrong hue: {d:?}"
    );
    capture::write_ppm("/tmp/strata-glow-blue.ppm", 800, 600, &on)?;
    if std::env::args().any(|a| a == "--glow-bench") {
        benchmark(&mut gpu, &s)?;
    }
    println!(
        "PASS glow: intensity zero is exact, blue object creates a blue halo outside its silhouette"
    );
    for y in 1024..1324 {
        for x in 194..197 {
            s.world.set(x, y, 2);
        }
    }
    let (on, off) = pair(&mut gpu, &mut s)?;
    let d = difference(&on, &off, [198, 112, 215, 140]);
    ensure!(d == [0; 3], "glow crossed a three-pixel wall: {d:?}");
    ensure!(
        difference(&on, &off, [188, 120, 194, 133])[2] > 0,
        "wall fixture lost its visible source"
    );
    println!("PASS glow wall: no halo across thin opaque terrain");
    gpu.reset_world(0);
    let mut s = scene();
    let id = s.physics.spawn(BodyKind::Crate, 180.0, 1150.0).unwrap();
    s.physics.configure_glow(id, blue());
    s.physics
        .make_outcrop(
            Raster {
                width: 80,
                height: 80,
                origin: [140, 1110],
                cells: vec![2; 6400],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(on == off, "fully hidden object still emitted a halo");
    println!("PASS glow occlusion: foreground object removes the hidden source");
    gpu.reset_world(0);
    let mut s = scene();
    s.scenery.add_lamp(&mut s.physics, 220, 1150).unwrap();
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(on != off, "lantern flame has no glow");
    capture::write_ppm("/tmp/strata-glow-lamp.ppm", 800, 600, &on)?;
    gpu.reset_world(0);
    let mut s = scene();
    s.scenery.add_lamp(&mut s.physics, 220, 1150).unwrap();
    let (key, i) = World::location(220, 1145);
    s.world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(on == off, "submerged flame retained its halo");
    println!("PASS lantern: emissive flame, submerged flame stops emitting");
    gpu.reset_world(0);
    let mut s = scene();
    for n in 0..20 {
        s.scenery
            .add_lamp(&mut s.physics, 20 + n * 18, 1150)
            .unwrap();
    }
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(
        difference(&on, &off, [354, 110, 372, 128])[0] > 0,
        "lamp glow incorrectly depends on the sixteen point-light slots"
    );
    println!("PASS lantern budget: twentieth visible flame retains its glow");
    gpu.reset_world(0);
    let mut s = scene();
    for tick in 1..=20 {
        s.tick = tick;
        s.fire.sources = vec![strata_native::fire::FireSource {
            position: [170.0, 1140.0, 4.0, 1.0],
            flow: [50.0, -20.0, 0.0, 0.0],
        }];
        gpu.advance_environment(&mut s)?;
    }
    let (on, off) = pair(&mut gpu, &mut s)?;
    ensure!(on != off, "GPU flame has no halo");
    capture::write_ppm("/tmp/strata-glow-fire.ppm", 800, 600, &on)?;
    println!(
        "GPU GLOW PASS: {} · explicit HDR emission · colored blur · terrain and object occlusion · lamp and GPU flame",
        gpu.adapter_name
    );
    Ok(())
}
fn benchmark(gpu: &mut Renderer, s: &Simulation) -> Result<()> {
    use std::time::{Duration, Instant};
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glow render benchmark"),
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
    for disabled in [true, false] {
        gpu.disable_bloom = disabled;
        let mut ms = Vec::new();
        for n in 0..120 {
            let begin = Instant::now();
            gpu.prepare(s, [320.0, 1230.0], 1.0)?;
            let command = gpu.draw(&view);
            gpu.submit(command);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })?;
            if n >= 30 {
                ms.push(begin.elapsed().as_secs_f64() * 1000.0);
            }
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "GLOW BENCH enabled={} median={:.3}ms p95={:.3}ms p99={:.3}ms; 30 warmup + 90 frames, frozen scene, prepare+draw+GPU wait, no readback/VSync",
            !disabled, ms[45], ms[85], ms[89]
        );
    }
    gpu.disable_bloom = false;
    Ok(())
}
