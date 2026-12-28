//! GPU parity for a soft canopy around an independently supported fallen trunk.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use rapier2d::prelude::*;
use strata_native::{
    fracture::{Raster, Voxel},
    physics::{PX, Physics},
    simulation::Simulation,
    world::World,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.camera = [0.0; 2];
    sim.free_camera = true;
    sim.weather.enabled = false;
    sim.night = false;
    sim.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = sim.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            sim.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 270..300 {
        for x in 0..512 {
            sim.world.set(x, y, 2);
        }
    }
    sim.physics = Physics::new(30.0, 251.0);
    sim.teleport(30.0, 251.0);
    let mut voxels = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            voxels.push(Voxel { x, y, mat: 14 });
        }
    }
    let raster = Raster::from_full_voxels(&voxels).unwrap();
    let trunk_x = 100.5 - raster.origin[0] as f32 - raster.width as f32 * 0.5;
    let id = sim
        .physics
        .make_tree(raster, [100.0, 270.0], false)
        .unwrap();
    sim.physics.uproot(id);
    let h = sim.physics.props[0].handle;
    let b = &mut sim.physics.scene.bodies[h];
    b.set_rotation(Rotation::new(std::f32::consts::FRAC_PI_2), true);
    b.set_translation(Vector::new(170.0, 230.0 - trunk_x) / PX, true);
    b.set_angvel(0.0, true);
    sim.physics.scene.insert_collider(
        ColliderBuilder::cuboid(300.0 / PX, 12.0 / PX)
            .translation(Vector::new(180.0 / PX, 282.0 / PX))
            .friction(0.85)
            .restitution(0.0),
        None,
    );
    let before = capture::read_frame(&mut gpu, &mut sim, [380.0, 100.0])?;
    for tick in 0..360 {
        sim.physics.step_skeletons([0.0; 2], tick, 8.0, &[]);
        sim.physics.scene.step();
    }
    sim.tick += 1;
    let after = capture::read_frame(&mut gpu, &mut sim, [380.0, 100.0])?;
    let changed = before
        .as_chunks::<3>()
        .0
        .iter()
        .zip(after.as_chunks::<3>().0)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(changed > 400, "fallen canopy was not rendered");
    let bytes = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.dynamic_mask,
        1048576 * 4,
    )?;
    let mut hard = 0;
    for y in 180..290 {
        for x in 90..280 {
            let (k, i) = World::location(x, y);
            let offset = (((k.1 % 8 * 8 + k.0 % 8) as usize * 16384) + i) * 4;
            let actual = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) != 0;
            let expected = sim.physics.point_solid(x as f32 + 0.5, y as f32 + 0.5);
            ensure!(
                actual == expected,
                "CPU/GPU trunk mismatch at {x},{y}: {actual} / {expected}"
            );
            hard += usize::from(actual);
        }
    }
    ensure!(
        hard > 300 && hard < 1000,
        "missing trunk or rigid canopy: {hard}"
    );
    capture::write_ppm("/tmp/strata-fallen-canopy.ppm", 800, 600, &after)?;
    println!(
        "GPU fallen canopy PASS: {changed} changed pixels · {hard} trunk mask cells · soft branches excluded"
    );
    Ok(())
}

/// GPU replay of the deterministic fixture written by tests/settling.rs.
pub fn settling(path: &std::path::Path) -> Result<()> {
    let mut s = strata_native::save::Snapshot::read(path)?.restore()?;
    let trace = |s: &strata_native::simulation::Simulation, stage: &str| {
        for p in &s.physics.props {
            if p.skeleton.as_ref().is_some_and(|r| r.fallen) {
                let b = &s.physics.scene.bodies[p.handle];
                println!(
                    "REST {stage}: tick={} id={} sleeping={} enabled={} pos={:?} angle={} velocity={:?} omega={} mass={} colliders={} grains={}",
                    s.tick,
                    p.id,
                    b.is_sleeping(),
                    b.is_enabled(),
                    b.translation() * strata_native::physics::PX,
                    b.rotation().angle(),
                    b.linvel(),
                    b.angvel(),
                    b.mass(),
                    b.colliders().len(),
                    s.grains.len()
                );
            }
        }
    };
    trace(&s, "restored");
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.wind = 0.0;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    // Rest/mesh caches are transient; a dense restored pile needs a cold-start warmup.
    for _ in 0..600 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    trace(&s, "CPU warmup");
    let handles: Vec<_> = s
        .physics
        .props
        .iter()
        .filter(|p| p.skeleton.as_ref().is_some_and(|r| r.fallen))
        .map(|p| p.handle)
        .collect();
    ensure!(!handles.is_empty(), "fixture has no fallen log");
    ensure!(
        handles
            .iter()
            .all(|&h| s.physics.scene.bodies[h].is_sleeping()),
        "CPU restoration did not reach rest before the first GPU frame"
    );
    let poses: Vec<_> = handles
        .iter()
        .map(|&h| *s.physics.scene.bodies[h].position())
        .collect();
    capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    trace(&s, "first GPU frame");
    ensure!(
        handles.iter().zip(&poses).all(|(&h, pose)| {
            let b = &s.physics.scene.bodies[h];
            b.is_sleeping() && b.position() == pose
        }),
        "first GPU frame changed restored rigid rest"
    );
    let mut terrain_bytes = 0;
    for _ in 0..120 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        if handles
            .iter()
            .any(|&h| !s.physics.scene.bodies[h].is_sleeping())
        {
            trace(&s, "awake after step");
        }
        ensure!(
            handles
                .iter()
                .all(|&h| s.physics.scene.bodies[h].is_sleeping()),
            "restored rigid body woke during replay at tick {}",
            s.tick
        );
        ensure!(
            handles
                .iter()
                .zip(&poses)
                .all(|(&h, pose)| s.physics.scene.bodies[h].position() == pose),
            "restored rigid body moved during replay at tick {}",
            s.tick
        );
        capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
        terrain_bytes += gpu.terrain_upload_bytes;
    }
    ensure!(
        terrain_bytes == 0,
        "resting terrain uploaded {terrain_bytes} bytes"
    );
    let image = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    capture::write_ppm("/tmp/strata-settling-rest.ppm", 800, 600, &image)?;
    let resting: Vec<_> = handles
        .iter()
        .map(|&h| {
            let id = s.physics.props.iter().find(|p| p.handle == h).unwrap().id;
            (id, *s.physics.scene.bodies[h].position())
        })
        .collect();
    for visit in 0..3 {
        s.camera = [4000.0, 0.0];
        s.step(&Default::default(), [4380.0, 100.0], 1.0 / 60.0);
        capture::read_frame(&mut gpu, &mut s, [4380.0, 100.0])?;
        ensure!(
            resting
                .iter()
                .all(|(id, _)| !s.physics.props.iter().any(|p| p.id == *id)),
            "tree was not unloaded"
        );
        s.camera = [0.0; 2];
        for tick in 0..120 {
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
            for (id, pose) in &resting {
                let p = s
                    .physics
                    .props
                    .iter()
                    .find(|p| p.id == *id)
                    .ok_or_else(|| anyhow::anyhow!("streamed tree did not return"))?;
                let b = &s.physics.scene.bodies[p.handle];
                let recorded =
                    rapier2d::prelude::Pose::new(pose.translation, pose.rotation.angle());
                ensure!(
                    b.is_sleeping() && *b.position() == recorded,
                    "camera return {visit} tick {tick} changed rigid rest"
                );
            }
        }
    }
    println!(
        "GPU streaming rest PASS: 3 camera returns, 120 rendered steps each, exact pose and sleep"
    );
    println!(
        "GPU settling PASS: 120 rendered steps, buried log asleep, {terrain_bytes} terrain bytes uploaded"
    );
    Ok(())
}
