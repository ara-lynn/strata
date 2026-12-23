use crate::renderer::Renderer;
use anyhow::{Result, ensure};
use rapier2d::prelude::*;
use std::time::Duration;
use strata_native::{
    fire::FireSource,
    physics::{BodyKind, Physics},
    simulation::{Input, Simulation},
    weapons::Weapon,
    world::World,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.weather.enabled = false;
    s.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    s.physics = Physics::new(43.0, 118.0);
    s.teleport(43.0, 118.0);
    s.camera = [0.0, 0.0];
    s.free_camera = true;
    s
}
fn frame(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    gpu.prepare(s, [120.0, 126.0], 1.0)?;
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    gpu.water.encode(&mut encoder);
    gpu.gas.encode(&mut encoder);
    gpu.submit(encoder.finish());
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    Ok(())
}
fn stats(gpu: &Renderer) -> Result<(f32, f32, f32)> {
    let data =
        crate::capture::read_storage(&gpu.device, &gpu.queue, &gpu.gas.field, 512 * 512 * 16)?;
    let mut heat = 0.0f32;
    let mut smoke = 0.0;
    let mut maxx = 0.0f32;
    for (i, b) in data.as_chunks::<16>().0.iter().enumerate() {
        let d = f32::from_le_bytes(b[0..4].try_into().unwrap());
        let h = f32::from_le_bytes(b[4..8].try_into().unwrap());
        heat += h.max(0.0);
        smoke += d;
        if h > 0.08 {
            maxx = maxx.max((i % 512) as f32);
        }
    }
    Ok((heat, smoke, maxx))
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = arena();
    s.fire.sources.push(FireSource {
        position: [80.0, 130.0, 4.0, 1.0],
        flow: [150.0, 0.0, 0.0, 0.0],
    });
    s.tick += 1;
    frame(&mut gpu, &mut s)?;
    let first = stats(&gpu)?;
    ensure!(first.0 > 1.0, "no GPU flame");
    ensure!(first.2 < 150.0, "jet appeared at full length");
    for _ in 0..30 {
        s.tick += 1;
        frame(&mut gpu, &mut s)?;
    }
    let flow = stats(&gpu)?;
    ensure!(flow.2 > first.2 + 8.0, "fire did not advect from nozzle");
    s.fire.sources.clear();
    for _ in 0..100 {
        s.tick += 1;
        frame(&mut gpu, &mut s)?;
    }
    let cooled = stats(&gpu)?;
    ensure!(cooled.0 < 0.1, "fire heat did not expire");
    ensure!(cooled.1 > 0.1, "fire produced no lingering smoke");
    println!("PASS GPU transport: progressive jet, finite flame energy, rising smoke");
    let mut s = arena();
    let wood = s.physics.spawn(BodyKind::Crate, 112.0, 126.0).unwrap();
    let h = s
        .physics
        .props
        .iter()
        .find(|p| p.id == wood)
        .unwrap()
        .handle;
    s.physics.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
    s.weapon = Weapon::Flamethrower;
    // A new simulation owns a new transient gas field.
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for _ in 0..90 {
        s.step(
            &Input {
                fire: true,
                ..Default::default()
            },
            [112.0, 126.0],
            1.0 / 60.0,
        );
        frame(&mut gpu, &mut s)?;
    }
    ensure!(
        s.fire.burning_count() > 0,
        "flame failed to ignite moving wood material"
    );
    ensure!(s.fire.burned_units == 0, "wood burned too quickly");
    for _ in 0..240 {
        s.step(&Input::default(), [112.0, 126.0], 1.0 / 60.0);
        frame(&mut gpu, &mut s)?;
    }
    ensure!(s.fire.burned_units > 0, "wood never consumed fuel");
    ensure!(
        s.fire.ash_units <= s.fire.burned_units / 24,
        "excessive ash"
    );
    let p = s.physics.props.iter().find(|p| p.id == wood).unwrap();
    let left = p.raster.as_ref().map_or(256, |r| r.count());
    ensure!(
        left + s.fire.burned_units == 256,
        "combustion lost material accounting"
    );
    let image = crate::capture::read_frame(&mut gpu, &mut s, [112.0, 126.0])?;
    crate::capture::write_ppm("/tmp/strata-fire.ppm", 800, 600, &image)?;
    println!(
        "PASS combustion: surface ignition, gradual fuel loss, compact ash, {} cells consumed",
        s.fire.burned_units
    );
    let mut wet = arena();
    wet.fire.sources.push(FireSource {
        position: [80.0, 130.0, 4.0, 1.0],
        flow: [0.0, -10.0, 0.0, 0.0],
    });
    for x in 60..=100 {
        wet.world.set(x, 200, 2);
    }
    for y in 100..200 {
        for x in [60, 100] {
            wet.world.set(x, y, 2);
        }
    }
    for y in 110..200 {
        for x in 61..100 {
            let (k, i) = World::location(x, y);
            wet.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    wet.tick = 1;
    frame(&mut gpu, &mut wet)?;
    let v = stats(&gpu)?;
    ensure!(v.0 < 0.1, "water did not quench hot gas");
    println!(
        "GPU FIRE PASS: {} · water quenching · /tmp/strata-fire.ppm",
        gpu.adapter_name
    );
    Ok(())
}
