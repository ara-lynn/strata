use crate::{renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use rapier2d::prelude::*;
use std::time::Duration;
use strata_native::{
    physics::{PX, Physics},
    simulation::{Input, Simulation},
    world::World,
};
fn matter(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m != 0)
        .count()
        + s.grains.len()
        + s.physics.mineral_units()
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
    let mut s = Simulation::new(137);
    s.weather.enabled = false;
    s.world.chunks.clear();
    s.physics = Physics::new(25.0, 20.0);
    s.teleport(25.0, 20.0);
    s.free_camera = true;
    s.camera = [0.0, 0.0];
    for y in 0..3 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    for x in 80..=300 {
        s.world.set(x, 250, 2);
    }
    for y in 170..250 {
        for x in [80, 300] {
            s.world.set(x, y, 2);
        }
    }
    for y in 100..125 {
        for x in 120..145 {
            if x < 126 || y < 106 {
                s.world.set(x, y, 2);
            }
        }
    }
    for y in 125..250 {
        s.world.set(124, y, 2);
    }
    for y in 190..250 {
        for x in 81..300 {
            if s.world.get(x, y) == Some(0) {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
    }
    for y in 125..250 {
        s.world.set(124, y, 0);
    }
    let mass = matter(&s);
    let water = volume(&s.world);
    let frame = crate::capture::read_frame(&mut gpu, &mut s, [133.0, 115.0])?;
    crate::capture::write_ppm("/tmp/strata-fracture-before.ppm", 800, 600, &frame)?;
    s.release_detached();
    ensure!(matter(&s) == mass, "detachment lost material");
    ensure!(s.physics.props.len() == 1, "wrong detached component count");
    let id = s.physics.props[0].id;
    let h = s.physics.props[0].handle;
    let count = s.physics.props[0].raster.as_ref().unwrap().count();
    s.physics.scene.bodies[h].set_angvel(0.8, true);
    for _ in 0..160 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
        gpu.prepare_with_environment(&mut s, [150.0, 210.0], 1.0)?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.water.encode(&mut encoder);
        gpu.submit(encoder.finish());
        gpu.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(20)),
        })?;
    }
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let y = s.physics.scene.bodies[p.handle].translation().y * PX;
    ensure!(
        y > 220.0 && y < 251.0,
        "detached rock failed to sink and land: {y}"
    );
    ensure!(matter(&s) == mass, "falling body lost material");
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut s.world)?;
    ensure!(
        volume(&s.world) == water,
        "falling irregular body changed water volume"
    );
    println!(
        "PASS geological fall: {count} source cells, rotation, concave collisions, exact water volume"
    );
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let h = p.handle;
    let raster = p.raster.as_ref().unwrap().clone();
    ensure!(
        raster.origin == [120, 100],
        "texture coordinates changed during fall"
    );
    let old_pose = *s.physics.scene.bodies[h].position();
    let probe = raster
        .voxels()
        .into_iter()
        .map(|v| {
            let local = Vector::new(
                (v.x - raster.origin[0]) as f32 + 0.5 - raster.width as f32 * 0.5,
                (v.y - raster.origin[1]) as f32 + 0.5 - raster.height as f32 * 0.5,
            ) / PX;
            let world = old_pose.transform_point(local) * PX;
            (world.x.floor() as i32, world.y.floor() as i32)
        })
        .find(|&(x, y)| y > 195 && y < 249 && s.world.get(x, y) == Some(0))
        .expect("submerged raster pixel");
    s.physics.scene.bodies[h].set_translation(Vector::new(220.25 / PX, 120.35 / PX), true);
    s.physics.scene.bodies[h].set_rotation(Rotation::new(0.37), true);
    // Advance the water after moving the test object, so its previous location
    // actually refills rather than capturing a diagnostic teleport in mid-step.
    for _ in 0..20 {
        s.tick += 1;
        gpu.prepare_with_environment(&mut s, [220.0, 120.0], 1.0)?;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.water.encode(&mut encoder);
        gpu.submit(encoder.finish());
    }
    let frame = crate::capture::read_frame(&mut gpu, &mut s, [220.0, 120.0])?;
    crate::capture::write_ppm("/tmp/strata-fracture-rotated.ppm", 800, 600, &frame)?;
    let mask = crate::capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.dynamic_mask,
        64 * 128 * 128 * 4,
    )?;
    for yy in 100..142 {
        for xx in 200..241 {
            let dx = xx as f32 + 0.5 - 220.25;
            let dy = yy as f32 + 0.5 - 120.35;
            let local = [
                dx * 0.37f32.cos() + dy * 0.37f32.sin(),
                -dx * 0.37f32.sin() + dy * 0.37f32.cos(),
            ];
            let expected = raster.at(local[0], local[1]) != 0;
            let slot = (yy / 128 % 8) * 8 + xx / 128 % 8;
            let i = (slot * 16384 + (yy % 128) * 128 + xx % 128) as usize * 4;
            let actual = u32::from_le_bytes(mask[i..i + 4].try_into().unwrap()) != 0;
            ensure!(
                expected == actual,
                "irregular mask mismatch/hole at {xx},{yy}"
            );
        }
    }
    println!("PASS GPU irregular raster: contour and empty notch preserved after rotation");
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut s.world)?;
    ensure!(
        volume(&s.world) == water,
        "moving the rock out of water changed its volume"
    );
    let (key, i) = World::location(probe.0, probe.1);
    ensure!(
        s.world.chunks[&key].water[i] > 0.9,
        "water did not refill the departed rock's footprint"
    );
    println!("PASS liquid refill: no persistent empty silhouette after the body moves");
    let mut blast_loss = 0;
    for _ in 0..100 {
        let Some(p) = s.physics.props.first() else {
            break;
        };
        let t = s.physics.scene.bodies[p.handle].translation() * PX;
        blast_loss += s.blast(t.x, t.y, 19.0).lost_total();
        ensure!(
            matter(&s) + blast_loss == mass,
            "unaccounted successive-impact loss"
        );
    }
    ensure!(s.physics.props.is_empty(), "rock failed to become gravel");
    ensure!(
        s.grains.len() + blast_loss == count,
        "wrong retained gravel count"
    );
    ensure!(
        s.grains.iter().all(|g| g.mat == 4),
        "wrong fracture material"
    );
    println!(
        "GPU FRACTURE PASS: {} · {count} source cells · {blast_loss} configured loss · retained gravel verified",
        gpu.adapter_name
    );
    Ok(())
}
