//! Prescribed-boundary CCD through the real native environment and body mask.
use crate::{
    gpu_exclusion_checks::read,
    gpu_grains_checks::{drain, setup, wait},
    gpu_pair_checks::add,
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::{
    physics::{BodyKind, PX},
    simulation::Simulation,
};

fn move_box(s: &mut Simulation, id: u32, center: [f32; 2]) {
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    s.physics.scene.bodies[p.handle].set_translation(
        rapier2d::prelude::Vector::new(center[0] / PX, center[1] / PX),
        true,
    );
}
fn fixed_box(s: &mut Simulation, center: [f32; 2], size: [f32; 2]) -> u32 {
    let id = s
        .physics
        .spawn_custom(BodyKind::Beam, center[0], center[1], size)
        .unwrap();
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    s.physics.scene.bodies[p.handle].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
    id
}
pub fn benchmark() -> Result<()> {
    let mut g = pollster::block_on(Renderer::new(None))?;
    let mut s = setup();
    let mut boxes = Vec::new();
    for i in 0..32 {
        let c = [210.0 + (i % 8) as f32 * 24.0, 90.0 + (i / 8) as f32 * 40.0];
        boxes.push((fixed_box(&mut s, c, [2.0, 2.0]), c));
    }
    g.advance_environment(&mut s)?;
    for i in 0..4096 {
        add(
            &mut s,
            4,
            40.5 + (i % 64) as f32 * 2.0,
            82.5 + (i / 64) as f32 * 2.0,
            0.0,
            0.0,
            100000 + i,
        )?;
    }
    s.tick = 1;
    g.advance_environment(&mut s)?;
    wait(&mut g, &mut s)?;
    let initial = read(&g, 4096)?;
    for reference in [true, false] {
        let mut prepare = Vec::new();
        let mut elapsed = Vec::new();
        for sample in 0..24 {
            for &(id, c) in &boxes {
                move_box(&mut s, id, [c[0] + (sample % 2) as f32, c[1]]);
            }
            s.tick += 1;
            let bodies = s.physics.render_data(s.camera).0;
            let gpu = g.environment.grains.as_mut().unwrap();
            gpu.boundary_reference = reference;
            let started = std::time::Instant::now();
            gpu.prepare(&mut s, &bodies)?;
            if sample >= 4 {
                ensure!(
                    gpu.boundary_count == if reference { 0 } else { 32 },
                    "benchmark did not dispatch its declared boundary batch"
                );
            }
            let cpu_ms = started.elapsed().as_secs_f64() * 1000.0;
            g.queue
                .write_buffer(&gpu.backend.states, 0, bytemuck::cast_slice(&initial));
            g.queue.submit([]);
            g.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(30)),
            })?;
            let started = std::time::Instant::now();
            let mut e = g.device.create_command_encoder(&Default::default());
            gpu.encode(&mut e);
            g.queue.submit([e.finish()]);
            g.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(30)),
            })?;
            if sample >= 4 {
                elapsed.push(started.elapsed().as_secs_f64() * 1000.0);
                prepare.push(cpu_ms);
            }
        }
        let after = read(&g, 4096)?;
        ensure!(
            after
                .iter()
                .zip(&initial)
                .all(|(a, b)| a.meta[0..2] == b.meta[0..2]
                    && a.meta[2] == 0
                    && a.motion.iter().all(|v| v.is_finite())),
            "boundary broad phase lost/returned a noncontacting grain"
        );
        elapsed.sort_by(f64::total_cmp);
        prepare.sort_by(f64::total_cmp);
        println!(
            "GPU BOUNDARY {} BENCH: 4096 grains, 32 moving boxes; GPU submit+wait median {:.3} ms p95 {:.3} ms; CPU prepare median {:.3} ms p95 {:.3} ms",
            if reference { "REFERENCE" } else { "SWEPT" },
            elapsed[10],
            elapsed[18],
            prepare[10],
            prepare[18]
        );
    }
    Ok(())
}
pub fn run(g: &mut Renderer) -> Result<()> {
    for (name, start, end, grain, expected_axis, expected_speed) in [
        (
            "right/chunk",
            [120.0, 150.0],
            [140.0, 150.0],
            [132.0, 150.0],
            0,
            1200.0,
        ),
        (
            "left/chunk",
            [140.0, 150.0],
            [120.0, 150.0],
            [128.0, 150.0],
            0,
            -1200.0,
        ),
        (
            "up",
            [170.0, 170.0],
            [170.0, 140.0],
            [170.0, 155.0],
            1,
            -1800.0,
        ),
        (
            "down",
            [170.0, 140.0],
            [170.0, 170.0],
            [170.0, 155.0],
            1,
            1800.0,
        ),
    ] {
        g.reset_world(0);
        let mut s = setup();
        let id = fixed_box(&mut s, start, [2.0, 2.0]);
        g.advance_environment(&mut s)?;
        add(&mut s, 4, grain[0], grain[1], 0.0, 0.0, 99001)?;
        s.tick = 1;
        g.advance_environment(&mut s)?;
        wait(g, &mut s)?;
        let before = read(g, 1)?[0];
        // The body crosses a nearly stationary particle and ends completely
        // beyond it. A final-pose mask alone cannot detect this collision.
        move_box(&mut s, id, end);
        s.tick = 2;
        g.advance_environment(&mut s)?;
        let after = read(g, 1)?[0];
        ensure!(
            after.meta[1] == before.meta[1] && after.meta[0] == 4,
            "{name}: identity changed"
        );
        ensure!(
            after.meta[2] & 65536 != 0,
            "{name}: no boundary handoff: {after:?}"
        );
        ensure!(
            (after.motion[expected_axis + 2] - expected_speed).abs() < 0.1,
            "{name}: surface velocity lost: {after:?}"
        );
        let relative_before = (before.motion[expected_axis + 2] - expected_speed).abs();
        let relative_after = (after.motion[expected_axis + 2] - expected_speed).abs();
        ensure!(
            relative_after <= relative_before + 0.1,
            "{name}: energy created in boundary frame"
        );
        ensure!(
            (after.motion[expected_axis] - end[expected_axis]) * expected_speed.signum() > 1.5,
            "{name}: grain remained inside body: {after:?}"
        );
        drain(g, &mut s)?;
        ensure!(
            s.grains.iter().filter(|p| p.seed == 99001).count() == 1
                && s.gpu_grains.leases.is_empty(),
            "{name}: lost/duplicated grain"
        );
    }
    // A wall in front of the particle must win over the moving boundary.
    g.reset_world(0);
    let mut s = setup();
    let id = fixed_box(&mut s, [120.0, 150.0], [2.0, 2.0]);
    for y in 145..155 {
        s.world.set(140, y, 2);
    }
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 132.0, 150.0, 0.0, 0.0, 99002)?;
    s.tick = 1;
    g.advance_environment(&mut s)?;
    wait(g, &mut s)?;
    move_box(&mut s, id, [140.0, 150.0]);
    s.tick = 2;
    g.advance_environment(&mut s)?;
    let p = read(g, 1)?[0];
    ensure!(
        p.motion[0] < 140.0,
        "moving boundary pushed grain through World: {p:?}"
    );
    drain(g, &mut s)?;
    // Mixed grain/body graphs must not accept a curved one-grain solution.
    g.reset_world(0);
    let mut s = setup();
    let id = fixed_box(&mut s, [120.0, 150.0], [2.0, 2.0]);
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 132.0, 150.5, 0.0, 0.0, 99003)?;
    add(&mut s, 4, 132.0, 151.5, 0.0, 0.0, 99004)?;
    s.tick = 1;
    g.advance_environment(&mut s)?;
    wait(g, &mut s)?;
    let old = read(g, 2)?;
    move_box(&mut s, id, [140.0, 150.0]);
    s.tick = 2;
    g.advance_environment(&mut s)?;
    let new = read(g, 2)?;
    ensure!(
        new[0].motion == old[0].motion && new[0].meta[2] & 65536 != 0,
        "mixed graph accepted a partial boundary response: {new:?}"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 2, "mixed boundary fallback lost material");
    println!(
        "GPU MOVING BOUNDARY PASS: thin swept boxes, four directions, chunk boundary, boundary-frame response, World occlusion and exact-once material return"
    );
    Ok(())
}
