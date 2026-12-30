//! Offscreen regressions for object/particle trails and expanding refractive rings.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    physics::{BodyKind, PX, Physics},
    simulation::{Grain, Simulation},
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.camera = [0.0, 1024.0];
    s.free_camera = true;
    s.weather.enabled = false;
    s.map_metadata.far_plan = Default::default();
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for y in 8..12 {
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
fn different(a: &[u8], b: &[u8], r: [usize; 4]) -> usize {
    let mut n = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let i = (y * 2 * 800 + x * 2) * 3;
            if a[i..i + 3] != b[i..i + 3] {
                n += 1;
            }
        }
    }
    n
}
fn max_delta(a: &[u8], b: &[u8], r: [usize; 4]) -> u8 {
    let mut result = 0;
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let i = (y * 2 * 800 + x * 2) * 3;
            for c in 0..3 {
                result = result.max(a[i + c].abs_diff(b[i + c]));
            }
        }
    }
    result
}
fn pair(gpu: &mut Renderer, s: &mut Simulation, motion: bool) -> Result<(Vec<u8>, Vec<u8>)> {
    gpu.disable_air_wakes = true;
    gpu.disable_motion_blur = true;
    gpu.disable_shockwaves = true;
    let off = capture::read_frame(gpu, s, [320.0, 1230.0])?;
    gpu.disable_motion_blur = !motion;
    gpu.disable_shockwaves = motion;
    let on = capture::read_frame(gpu, s, [320.0, 1230.0])?;
    Ok((on, off))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let id = s.physics.spawn(BodyKind::Crate, 180.0, 1150.0).unwrap();
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(on == off, "stationary scene acquired a trail");
    let handle = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[handle]
        .set_linvel(rapier2d::prelude::Vector::new(520.0 / PX, 0.0), false);
    let before = s.physics.saved_prop(id).unwrap();
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        different(&on, &off, [156, 116, 172, 137]) > 0,
        "fast body has no rear trail"
    );
    ensure!(
        different(&on, &off, [175, 120, 185, 132]) >= 20,
        "motion blur left the current body core sharp"
    );
    ensure!(
        max_delta(&on, &off, [175, 120, 185, 132]) >= 16,
        "body core blur is too faint"
    );
    let after = s.physics.saved_prop(id).unwrap();
    ensure!(
        before.position == after.position && before.velocity == after.velocity,
        "render changed physics"
    );
    capture::write_ppm("/tmp/strata-motion-body.ppm", 800, 600, &on)?;
    capture::write_ppm("/tmp/strata-motion-body-off.ppm", 800, 600, &off)?;
    for y in 1100..1200 {
        for x in 161..165 {
            s.world.set(x, y, 2);
        }
    }
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        different(&on, &off, [161, 100, 165, 160]) == 0,
        "body trail crossed opaque terrain"
    );
    s.physics
        .make_outcrop(
            strata_native::fracture::Raster {
                width: 100,
                height: 110,
                origin: [130, 1095],
                cells: vec![2; 11000],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            strata_native::outcrops::RockPlane::Foreground,
            true,
        )
        .unwrap();
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        on == off,
        "hidden body trail leaked through foreground object"
    );
    println!(
        "PASS motion body: stationary exact · directional trail · blurred core · terrain blocks · physics unchanged"
    );
    gpu.reset_world(0);
    let mut s = scene();
    let id = s
        .physics
        .spawn_custom(BodyKind::Beam, 200.0, 1150.0, [60.0, 8.0])
        .unwrap();
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_angvel(20.0, false);
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        different(&on, &off, [208, 110, 232, 122]) > 0,
        "rotation produced no trail beyond the current AABB"
    );
    println!("PASS motion rotation: angular velocity creates a curved silhouette trail");
    gpu.reset_world(0);
    let mut s = scene();
    s.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0xd87632,
        seed: 1,
        x: 140.0,
        y: 1150.0,
        vx: 1000.0,
        vy: 250.0,
        mat: 16,
    });
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        different(&on, &off, [122, 117, 140, 127]) > 0,
        "fast particle has no trail"
    );
    capture::write_ppm("/tmp/strata-motion-particles.ppm", 800, 600, &on)?;
    s.grains[0].vx = 180.0;
    s.grains[0].vy = -65.0;
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(
        different(&on, &off, [136, 126, 140, 131]) > 0,
        "ordinary explosion debris has no visible trail"
    );
    s.grains[0].vx = 0.0;
    s.grains[0].vy = 0.0;
    let (on, off) = pair(&mut gpu, &mut s, true)?;
    ensure!(on == off, "stationary particle changed");
    println!("PASS motion particles: diagonal directional stretch · stationary exact");
    gpu.reset_world(0);
    let mut actor = scene();
    actor.teleport(180.0, 1150.0);
    let (on, off) = pair(&mut gpu, &mut actor, true)?;
    ensure!(on == off, "stationary player changed");
    actor.player.vx = 650.0;
    let (on, off) = pair(&mut gpu, &mut actor, true)?;
    ensure!(
        different(&on, &off, [158, 120, 176, 154]) > 0,
        "player has no motion blur"
    );
    ensure!(
        different(&on, &off, [176, 128, 184, 146]) >= 12,
        "player core remains sharp"
    );
    actor.player.vx = 0.0;
    let enemy = actor.enemies.spawn([245.0, 1150.0]).unwrap();
    let e = actor
        .enemies
        .entities
        .iter_mut()
        .find(|e| e.id == enemy)
        .unwrap();
    e.velocity = [-650.0, 0.0];
    let (on, off) = pair(&mut gpu, &mut actor, true)?;
    ensure!(
        different(&on, &off, [252, 120, 275, 156]) > 0,
        "enemy has no motion blur"
    );
    actor.enemies.entities[0].velocity = [0.0; 2];
    let (on, off) = pair(&mut gpu, &mut actor, true)?;
    ensure!(on == off, "stationary actors changed");
    println!("PASS motion actors: player and enemy velocity trails · stationary exact");
    gpu.reset_world(0);
    let mut s = scene();
    for y in 1070..1250 {
        for x in 100..300 {
            s.world.set(x, y, if x % 6 < 3 { 2 } else { 7 });
        }
    }
    s.effects.impact([200.0, 1150.0], 22.0);
    s.effects.step(0.08);
    let (on, off) = pair(&mut gpu, &mut s, false)?;
    ensure!(
        different(&on, &off, [160, 86, 240, 166]) > 0,
        "shockwave did not refract the scene"
    );
    ensure!(
        different(&on, &off, [195, 121, 205, 131]) == 0,
        "shockwave affected its centre"
    );
    ensure!(
        different(&on, &off, [300, 80, 350, 180]) == 0,
        "shockwave affected distant pixels"
    );
    capture::write_ppm("/tmp/strata-shockwave.ppm", 800, 600, &on)?;
    s.effects.step(0.08);
    let (on, off) = pair(&mut gpu, &mut s, false)?;
    ensure!(
        different(&on, &off, [246, 112, 270, 140]) > 0,
        "shockwave did not propagate outward"
    );
    s.effects.step(1.0);
    let (on, off) = pair(&mut gpu, &mut s, false)?;
    ensure!(on == off, "expired wave retained distortion");
    s.effects.impact([45.0, 1085.0], 22.0);
    s.effects.step(0.12);
    let (on, off) = pair(&mut gpu, &mut s, false)?;
    ensure!(
        different(&on, &off, [8, 8, 90, 21]) == 0,
        "shockwave warped the HUD"
    );
    gpu.reset_world(0);
    let mut air = scene();
    for y in 1060..1280 {
        for x in 30..350 {
            air.world
                .set(x, y, if (x / 3 + y / 3) % 2 == 0 { 2 } else { 7 });
        }
    }
    let id = air.physics.spawn(BodyKind::Crate, 180.0, 1150.0).unwrap();
    let h = air
        .physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .handle;
    gpu.disable_motion_blur = true;
    gpu.disable_shockwaves = true;
    gpu.disable_air_wakes = true;
    let off = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    gpu.disable_air_wakes = false;
    let stationary = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    ensure!(off == stationary, "stationary object distorted air");
    air.physics.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::new(520.0 / PX, 0.0), false);
    gpu.disable_air_wakes = true;
    let off = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    gpu.disable_air_wakes = false;
    let on = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    ensure!(
        different(&on, &off, [120, 96, 220, 156]) >= 20,
        "fast body produced no visible air refraction"
    );
    ensure!(
        different(&on, &off, [174, 121, 186, 131]) == 0,
        "air field warped the emitter's core"
    );
    ensure!(
        different(&on, &off, [300, 80, 350, 180]) == 0,
        "air field warped distant terrain"
    );
    ensure!(
        different(&on, &off, [8, 8, 90, 21]) == 0,
        "air field warped HUD"
    );
    capture::write_ppm("/tmp/strata-air-wake.ppm", 800, 600, &on)?;
    capture::write_ppm("/tmp/strata-air-wake-off.ppm", 800, 600, &off)?;
    air.physics.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::ZERO, false);
    let stopped = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    gpu.disable_air_wakes = true;
    let stopped_off = capture::read_frame(&mut gpu, &mut air, [320.0, 1230.0])?;
    ensure!(
        stopped == stopped_off,
        "stopped object retained an air field"
    );
    println!(
        "PASS motion air: visible directional refraction · stationary exact · protected emitter/HUD · local extent · no stale field"
    );
    if std::env::args().any(|a| a == "--motion-bench") {
        benchmark(&mut gpu)?;
    }
    println!(
        "GPU MOTION PASS: {} · bounded body/particle trails · expanding refractive shockwave · complete expiry",
        gpu.adapter_name
    );
    Ok(())
}

fn benchmark(gpu: &mut Renderer) -> Result<()> {
    use std::time::{Duration, Instant};
    gpu.reset_world(0);
    let mut s = scene();
    for i in 0..12 {
        let id = s
            .physics
            .spawn(
                BodyKind::Crate,
                80.0 + (i % 4) as f32 * 70.0,
                1105.0 + (i / 4) as f32 * 60.0,
            )
            .unwrap();
        let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        s.physics.scene.bodies[h].set_linvel(
            rapier2d::prelude::Vector::new((300.0 + i as f32 * 20.0) / PX, -80.0 / PX),
            false,
        );
        s.physics.scene.bodies[h].set_angvel(3.0, false);
    }
    for i in 0..64 {
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0xd87632,
            seed: i,
            x: 80.0 + (i % 16) as f32 * 17.0,
            y: 1120.0 + (i / 16) as f32 * 27.0,
            vx: 400.0 + (i % 8) as f32 * 30.0,
            vy: -120.0,
            mat: 16,
        });
    }
    s.effects.impact([200.0, 1150.0], 22.0);
    s.effects.step(0.1);
    gpu.advance_environment(&mut s)?;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("motion effects benchmark"),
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
    for disabled in [true, false, true, false] {
        gpu.disable_motion_blur = disabled;
        gpu.disable_air_wakes = disabled;
        gpu.disable_shockwaves = disabled;
        let mut ms = Vec::new();
        for n in 0..90 {
            let start = Instant::now();
            gpu.prepare(&s, [320.0, 1230.0], 1.0)?;
            let cmd = gpu.draw(&view);
            gpu.submit(cmd);
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })?;
            if n >= 30 {
                ms.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "MOTION BENCH enabled={} median={:.3}ms p95={:.3}ms p99={:.3}ms; 12 bodies + 64 particles + wave; 30 warmup + 60 frames, frozen, prepare+draw+GPU wait",
            !disabled, ms[30], ms[56], ms[59]
        );
    }
    Ok(())
}
