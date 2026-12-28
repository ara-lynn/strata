//! Real-GPU exterior current feedback and its fixed-step rigid-body consumer.
use crate::{audit_checks, capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::Duration;
use strata_native::{
    engine::flows::FlowSource,
    physics::{BodyKind, PX},
    simulation::Input,
    terrain::AREA,
};

fn wait(gpu: &Renderer) -> Result<()> {
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    Ok(())
}
fn measured(gpu: &mut Renderer, serial: bool) -> Result<[f32; 4]> {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    gpu.environment.water.diagnostic_hydro(&mut encoder, serial);
    gpu.queue.submit([encoder.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &gpu.environment.water.hydro, 16)?;
    Ok(std::array::from_fn(|i| {
        f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
    }))
}
fn feedback(gpu: &mut Renderer) -> Result<()> {
    for wall in [false, true] {
        gpu.reset_world(0);
        let mut sim = audit_checks::scene(0);
        sim.physics.spawn(BodyKind::Crate, 200.0, 210.0).unwrap();
        if wall {
            for y in 170..280 {
                sim.world.set(190, y, 2);
            }
        }
        gpu.synchronize_environment(&mut sim)?;
        // Deliberately keep the CPU velocity checkpoint stale. Only GPU water
        // carries the uniform current, with a contrary current behind a wall.
        let field = 64 * AREA;
        let mut vx = vec![0.0f32; field];
        let mut vy = vec![0.0f32; field];
        for y in 170..280 {
            for x in 41..359 {
                let i = ((y / 128) * 8 + x / 128) * AREA + (y % 128) * 128 + x % 128;
                vx[i] = if wall && x < 190 { -120.0 } else { 60.0 };
                vy[i] = -15.0;
            }
        }
        gpu.queue.write_buffer(
            &gpu.environment.water.buffer,
            (field * 4) as u64,
            bytemuck::cast_slice(&vx),
        );
        gpu.queue.write_buffer(
            &gpu.environment.water.buffer,
            (field * 8) as u64,
            bytemuck::cast_slice(&vy),
        );
        let parallel = measured(gpu, false)?;
        let serial = measured(gpu, true)?;
        ensure!(
            (parallel[0] - 256.0).abs() < 0.001,
            "current changed displaced area: {parallel:?}"
        );
        ensure!(
            (parallel[2] - 60.0).abs() < 0.001 && (parallel[3] + 15.0).abs() < 0.001,
            "incorrect exterior current / wall leak: {parallel:?}"
        );
        for i in 0..4 {
            ensure!(
                (parallel[i] - serial[i]).abs() < 0.001,
                "current reduction mismatch"
            );
        }
    }
    println!(
        "PASS current feedback: authoritative GPU velocity, 60/-15 px/s, wall isolation, serial/parallel parity, unchanged 256px area"
    );
    Ok(())
}

fn coupled(gpu: &mut Renderer, direction: f32) -> Result<f32> {
    gpu.reset_world(0);
    let mut sim = audit_checks::scene(0);
    let id = sim.physics.spawn(BodyKind::Crate, 200.0, 210.0).unwrap();
    let h = sim
        .physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .handle;
    sim.physics.scene.bodies[h].lock_rotations(true, true);
    // Isolate horizontal transport from entry/Archimedes transients.
    sim.physics.scene.bodies[h].set_enabled_translations(true, false, true);
    sim.physics.flows.replace(vec![FlowSource {
        id: 1,
        position: [200.0, 210.0],
        radius: 400.0,
        velocity: [120.0 * direction, 0.0],
        influence: 1.0,
        owner: None,
    }])?;
    let initial: f64 = sim
        .world
        .chunks
        .values()
        .flat_map(|c| &c.water)
        .map(|v| f64::from(*v))
        .sum();
    for _ in 0..90 {
        while !gpu.environment_ready(&mut sim)? {
            wait(gpu)?;
        }
        sim.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
        gpu.advance_environment(&mut sim)?;
        wait(gpu)?;
    }
    let x = sim.physics.scene.bodies[h].translation().x * PX;
    ensure!(
        (x - 200.0) * direction > 4.0,
        "water current failed to carry crate: x={x}, direction={direction}"
    );
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut sim.world)?;
    let after: f64 = sim
        .world
        .chunks
        .values()
        .flat_map(|c| &c.water)
        .map(|v| f64::from(*v))
        .sum();
    ensure!(initial == after, "coupled current changed water volume");
    Ok(x - 200.0)
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    feedback(&mut gpu)?;
    let right = coupled(&mut gpu, 1.0)?;
    let left = coupled(&mut gpu, -1.0)?;
    println!(
        "GPU CURRENT PASS: crate shift right {right:.2}px / left {left:.2}px · GPU/CPU feedback · exact volume"
    );
    Ok(())
}
