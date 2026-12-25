//! Actual GPU-water feedback drives bubbles from entry and bullet trails.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    physics::{BodyKind, Physics, PhysicsStep},
    simulation::{Player, Simulation},
    world::World,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(100.0, 85.0);
    s.player = Player {
        x: 100.0,
        y: 85.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.background.fill(0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 40..350 {
        s.world.set(x, 270, 2);
    }
    for y in 110..270 {
        s.world.set(40, y, 2);
        s.world.set(349, y, 2);
    }
    for y in 120..270 {
        for x in 41..349 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    s.physics.spawn(BodyKind::Crate, 180.0, 85.0).unwrap();
    gpu.synchronize_environment(&mut s)?;
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    let mut entry = 0;
    for tick in 1..=90 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.bubbles.begin_tick(&s.world, s.camera, tick, 1.0 / 60.0);
        s.physics.step(
            &s.world,
            &mut s.player,
            PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        s.bubbles
            .bodies(&s.world, &s.physics, Some(&s.player), tick);
        if tick == 30 {
            entry = s.bubbles.emitted;
            ensure!(
                entry > 0,
                "falling actor/crate emitted no GPU-water bubbles"
            );
        }
        if tick > 30 {
            let x = 80.0 + (tick - 30) as f32 * 2.0;
            s.bubbles
                .trail(&s.world, [x, 190.0], [x + 10.0, 190.0], [600.0, 0.0], tick);
        }
        gpu.advance_environment(&mut s)?;
        if tick == 60 {
            ensure!(
                !s.bubbles.particles.is_empty(),
                "bubble particles are missing"
            );
            let on = capture::read_frame(&mut gpu, &mut s, [320.0, 60.0])?;
            capture::write_ppm("/tmp/strata-bubbles.ppm", 800, 600, &on)?;
            let particles = std::mem::take(&mut s.bubbles.particles);
            let off = capture::read_frame(&mut gpu, &mut s, [320.0, 60.0])?;
            let changed = on
                .as_chunks::<3>()
                .0
                .iter()
                .zip(off.as_chunks::<3>().0.iter())
                .filter(|(a, b)| a != b)
                .count();
            s.bubbles.particles = particles;
            ensure!(
                changed > 20,
                "bubble shader drew no visible particles: {changed}"
            );
        }
    }
    // One 2x2 world-pixel bubble must fill all four pixels and reveal the background.
    let original = std::mem::take(&mut s.bubbles.particles);
    let empty = capture::read_frame(&mut gpu, &mut s, [320.0, 60.0])?;
    s.bubbles.particles.push(strata_native::bubbles::Bubble {
        x: 300.0,
        y: 180.0,
        vx: 0.0,
        vy: 0.0,
        life: 0.7,
        kind: 53,
        surface: 120.0,
        size: 2.0,
        age: 0.0,
        flow: [0.0; 2],
        seed: 1,
        glow: 0.0,
    });
    let filled = capture::read_frame(&mut gpu, &mut s, [320.0, 60.0])?;
    let changed = filled
        .as_chunks::<3>()
        .0
        .iter()
        .zip(empty.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        changed == 16,
        "bubble is not filled 2x2 at 2x scale: {changed}"
    );
    let pixel = (360 * 800 + 600) * 3;
    let opaque = [173u8, 219, 235];
    ensure!(
        filled[pixel..pixel + 3]
            .iter()
            .zip(opaque)
            .any(|(&a, b)| a.abs_diff(b) > 6),
        "bubble is opaque"
    );
    for (c, &o) in opaque.iter().enumerate() {
        let a = filled[pixel + c];
        let b = empty[pixel + c];
        ensure!(
            a >= b.min(o).saturating_sub(2) && a <= b.max(o).saturating_add(2),
            "bubble does not alpha blend"
        );
    }
    s.bubbles.particles = original;
    ensure!(
        s.bubbles.emitted > entry + 40,
        "bullet trail emitted too few bubbles"
    );
    println!(
        "GPU BUBBLES PASS: entry {entry} · total {} · deliberately dry CPU mirror · bullet trails · small filled translucent particles · /tmp/strata-bubbles.ppm",
        s.bubbles.emitted
    );
    Ok(())
}
