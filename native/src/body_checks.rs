use crate::{renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use rapier2d::prelude::*;
use std::time::Duration;
use strata_native::{
    physics::{BodyKind, PX, Physics},
    simulation::{Input, Simulation},
    world::World,
};
fn handle(s: &Simulation, id: u32) -> RigidBodyHandle {
    s.physics.props.iter().find(|p| p.id == id).unwrap().handle
}
fn volume(w: &World) -> u64 {
    w.chunks
        .values()
        .flat_map(|c| &c.water)
        .map(|v| (*v * UNIT as f32).round() as u64)
        .sum()
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.weather.enabled = false;
    sim.world.chunks.clear();
    sim.physics = Physics::new(25.0, 20.0);
    sim.teleport(25.0, 20.0);
    sim.free_camera = true;
    sim.camera = [0.0, 0.0];
    for y in 0..3 {
        for x in 0..4 {
            sim.world
                .chunks
                .insert((x, y), sim.world.terrain.generate(x, y));
        }
    }
    for x in 60..=340 {
        sim.world.set(x, 270, 2);
    }
    for y in 110..270 {
        for x in [60, 340] {
            sim.world.set(x, y, 2);
        }
    }
    for y in 170..270 {
        for x in 61..340 {
            let (k, i) = World::location(x, y);
            sim.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    let mass = volume(&sim.world);
    let wood = sim.physics.spawn(BodyKind::Crate, 120.0, 140.0).unwrap();
    let rock = sim.physics.spawn(BodyKind::Rock, 240.0, 140.0).unwrap();
    let mut splash_cells = 0usize;
    for tick in 0..360 {
        while !gpu.environment_ready(&mut sim)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })?;
        }
        sim.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
        gpu.prepare_with_environment(&mut sim, [160.0, 180.0], 1.0)?;
        // Tests emulate a completed display frame. The application never blocks here.
        gpu.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(20)),
        })?;
        if (10..=60).contains(&tick) {
            let bytes = crate::capture::read_storage(
                &gpu.device,
                &gpu.queue,
                &gpu.environment.water.buffer,
                64 * 16384 * 4,
            )?;
            for y in 135..165 {
                for x in 80..280 {
                    let (k, i) = World::location(x, y);
                    let slot = ((k.1 % 8) * 8 + k.0 % 8) as usize;
                    let at = (slot * 16384 + i) * 4;
                    if u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) > 128 {
                        splash_cells += 1;
                    }
                }
            }
        }
    }
    ensure!(
        splash_cells > 8,
        "falling bodies did not lift water above the old surface: {splash_cells}"
    );
    println!(
        "PASS impact: {splash_cells} displaced liquid cells above the old surface, decaying momentum"
    );
    let wy = sim.physics.scene.bodies[handle(&sim, wood)].translation().y * PX;
    let ry = sim.physics.scene.bodies[handle(&sim, rock)].translation().y * PX;
    ensure!(
        (150.0..190.0).contains(&wy),
        "wood failed to float: centre y={wy}"
    );
    ensure!(
        ry > 250.0 && ry < 265.0,
        "heavy stone failed to sink: centre y={ry}"
    );
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut sim.world)?;
    ensure!(
        volume(&sim.world) == mass,
        "moving bodies changed water volume"
    );
    println!("PASS buoyancy: wooden crate y={wy:.2}, stone y={ry:.2}; exact water volume");

    let rotated = sim.physics.spawn(BodyKind::Crate, 280.0, 100.0).unwrap();
    let h = handle(&sim, rotated);
    sim.physics.scene.bodies[h].set_rotation(Rotation::new(0.47), true);
    let pixels = crate::capture::read_frame(&mut gpu, &mut sim, [280.0, 100.0])?;
    crate::capture::write_ppm("/tmp/strata-native-bodies.ppm", 800, 600, &pixels)?;
    // Read a single tile of the real GPU occupancy raster, not a CPU substitute.
    let bytes = 128 * 128 * 4;
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("body raster test"),
        size: bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(
        &gpu.environment.water.dynamic_mask,
        2 * bytes,
        &read,
        0,
        bytes,
    );
    gpu.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    rx.recv()??;
    let data = read.slice(..).get_mapped_range()?;
    let mut count = 0;
    for y in 87..114 {
        for x in 267..294 {
            let local_x =
                (x as f32 + 0.5 - 280.0) * 0.47f32.cos() + (y as f32 + 0.5 - 100.0) * 0.47f32.sin();
            let local_y = -(x as f32 + 0.5 - 280.0) * 0.47f32.sin()
                + (y as f32 + 0.5 - 100.0) * 0.47f32.cos();
            let expected = local_x.abs() < 8.0 && local_y.abs() < 8.0;
            let i = (y * 128 + (x - 256)) as usize * 4;
            let actual = u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) != 0;
            ensure!(actual == expected, "GPU raster hole/mismatch at {x},{y}");
            if actual {
                count += 1;
            }
        }
    }
    drop(data);
    read.unmap();
    ensure!(count > 240, "rotated sprite unexpectedly sparse");
    println!("PASS rotated raster: {count} solid pixels, no holes or smoothing");
    println!(
        "GPU PHYSICS PASS: {} · async buoyancy feedback · /tmp/strata-native-bodies.ppm",
        gpu.adapter_name
    );
    Ok(())
}
