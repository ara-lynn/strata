//! User-provided sprite atlas, actor-plane rendering and GPU-driven fire damage.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fire::FireSource,
    fracture::Raster,
    kikimora::Mode,
    outcrops::RockPlane,
    physics::{Physics, PhysicsStep},
    simulation::{Player, Simulation},
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 161.0);
    s.teleport(20.0, 161.0);
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    s.night = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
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
    for x in 0..512 {
        s.world.set(x, 180, 2);
    }
    s
}
fn changed(a: &[u8], b: &[u8]) -> usize {
    (120..181)
        .flat_map(|y| (145..195).map(move |x| (y * 2 * 800 + x * 2) * 3))
        .filter(|&i| a[i..i + 3] != b[i..i + 3])
        .count()
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let base = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.spawn([170.0, 138.0]);
    let snapshot = serde_json::to_value(&s.enemies)?;
    let day = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let pixels = changed(&day, &base);
    ensure!(pixels > 350, "kikimora sprite absent: {pixels}");
    ensure!(
        snapshot == serde_json::to_value(&s.enemies)?,
        "renderer advances enemy AI"
    );
    s.enemies.entities[0].facing_right = true;
    let mirrored = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(changed(&day, &mirrored) > 200, "sprite does not mirror");
    s.enemies.entities[0].facing_right = false;
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let atlas = strata_native::kikimora::atlas();
    let frame = 12usize;
    let (x, y) = (0..2240)
        .filter(|&i| atlas[frame * 2240 + i] >> 24 != 0)
        .map(|i| (i % 40, i / 40))
        .min_by_key(|&(x, y)| x.abs_diff(20) + y.abs_diff(30))
        .unwrap();
    let screen_x = 170 - 20 + (39 - x);
    let screen_y = 138 - 14 + y + strata_native::kikimora::FOOT_ADJUST[frame] as usize;
    let at = (screen_y * 2 * 800 + screen_x * 2) * 3;
    let bright = |f: &[u8]| f[at..at + 3].iter().map(|&v| v as u32).sum::<u32>();
    ensure!(
        bright(&day) > bright(&night) * 3 / 2,
        "enemy ignores world lighting"
    );
    s.night = false;
    s.physics
        .make_outcrop(
            Raster {
                width: 60,
                height: 72,
                origin: [140, 108],
                cells: vec![2; 4320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let hidden = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.entities.clear();
    let cover = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(hidden == cover, "enemy draws through foreground");
    gpu.reset_world(0);
    s = scene();
    for (i, mode) in [Mode::Walk, Mode::Idle, Mode::Attack, Mode::Rest, Mode::Dead]
        .into_iter()
        .enumerate()
    {
        s.enemies.spawn([85.0 + i as f32 * 55.0, 138.0]);
        let e = s.enemies.entities.last_mut().unwrap();
        e.mode = mode;
        e.mode_age = if mode == Mode::Dead { 1.0 } else { 0.2 };
        e.facing_right = true;
        if mode == Mode::Dead {
            e.health = 0.0;
        }
    }
    let animations = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    capture::write_ppm("/tmp/strata-kikimora-animations.ppm", 800, 600, &animations)?;
    gpu.reset_world(0);
    s = scene();
    s.enemies.spawn([170.0, 138.0]);
    gpu.synchronize_environment(&mut s)?;
    let mut p = Player {
        x: 20.0,
        y: 161.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    let mut damaged = false;
    let mut killed = false;
    for tick in 1..=150 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.enemies
            .before_physics(&s.world, &mut s.physics, None, s.camera, tick, 1.0 / 60.0);
        s.physics.step(
            &s.world,
            &mut p,
            PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        s.enemies
            .after_physics(&s.world, &s.physics, None, s.camera, tick);
        let e = &s.enemies.entities[0];
        damaged |= e.health < 64.0;
        if e.mode == Mode::Dead {
            killed = true;
            break;
        }
        s.fire.sources.clear();
        s.fire.sources.push(FireSource {
            position: [e.position[0], e.position[1] + 21.0, 7.0, 1.8],
            flow: [0.0; 4],
        });
        gpu.advance_environment(&mut s)?;
    }
    ensure!(damaged && killed, "GPU flame failed to kill kikimora");
    println!(
        "GPU KIKIMORA PASS: {pixels} sprite pixels · supplied 28-frame atlas · mirror · day/night lighting · foreground occlusion · paused AI · GPU heat kills enemy"
    );
    Ok(())
}
