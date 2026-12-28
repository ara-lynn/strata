//! Exact old/new GPU comparison, including momentum, waves and occupied cells.
use crate::{audit_checks, capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    physics::{BodyKind, PX},
    save::Snapshot,
    vegetation::tree_raster,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut original = audit_checks::scene(0);
    for i in 0..36 {
        let id = original
            .physics
            .spawn_custom(
                if i % 3 == 0 {
                    BodyKind::Beam
                } else {
                    BodyKind::Crate
                },
                -4.0 + (i % 9) as f32 * 51.0,
                125.0 + (i / 9) as f32 * 42.0,
                [12.0 + (i % 5) as f32 * 7.0, 10.0 + (i % 4) as f32 * 9.0],
            )
            .unwrap();
        let p = original
            .physics
            .props
            .iter_mut()
            .find(|p| p.id == id)
            .unwrap();
        p.passable = i % 11 == 0;
        p.physics_enabled = i % 13 != 0;
        let b = &mut original.physics.scene.bodies[p.handle];
        b.set_rotation(rapier2d::prelude::Rotation::new(i as f32 * 0.37), false);
        b.set_linvel(rapier2d::prelude::Vector::new(0.4, 5.0), false);
    }
    let id = original
        .physics
        .make_tree(tree_raster(175, 245, 110, 137), [175.0, 245.0], true)
        .unwrap();
    let p = original
        .physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap();
    p.passable = false;
    p.skeleton = None;
    p.flex = [0.2, -0.1, 0.3, 0.0, -0.2, 0.1, -0.3, 1.0];
    let snapshot = serde_json::to_vec(&Snapshot::capture(&original)?)?;
    let mut reference: Option<(Vec<u8>, Vec<u8>)> = None;
    for (full_stamp, full_exchange) in [
        (true, true),
        (true, true),
        (false, true),
        (true, false),
        (false, false),
    ] {
        gpu.reset_world(0);
        gpu.environment.water.reference_full_stamp = full_stamp;
        gpu.environment.water.reference_full_exchange = full_exchange;
        let mut s = serde_json::from_slice::<Snapshot>(&snapshot)?.restore()?;
        for tick in 1..=18 {
            s.tick = tick;
            s.camera = [if tick < 9 { 0.3 } else { 96.7 }, 16.4];
            if tick % 3 == 0 {
                for p in &s.physics.props {
                    let b = &mut s.physics.scene.bodies[p.handle];
                    let t = b.translation();
                    b.set_translation(
                        t + rapier2d::prelude::Vector::new(1.5 / PX, 2.0 / PX),
                        false,
                    );
                }
            }
            if tick == 5 {
                s.water_pours.push([100, 130, 8, 400]);
            }
            gpu.advance_environment(&mut s)?;
        }
        let fields = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            64 * 128 * 128 * 4 * 5,
        )?;
        let mask = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.dynamic_mask,
            64 * 128 * 128 * 4,
        )?;
        if let Some((a, b)) = &reference {
            ensure!(
                *a == fields,
                "water fields differ: full_stamp={full_stamp}, full_exchange={full_exchange}, first_byte={:?}",
                a.iter().zip(&fields).position(|(x, y)| x != y)
            );
            ensure!(
                *b == mask,
                "body occupancy differs: full_stamp={full_stamp}, full_exchange={full_exchange}"
            );
        } else {
            reference = Some((fields, mask));
        }
    }
    gpu.environment.water.reference_full_stamp = false;
    gpu.environment.water.reference_full_exchange = false;
    println!(
        "GPU WATER PASSES PASS: full scan vs body tiles, full dispatch vs compact pairs · all four combinations · exact volume/momentum/waves/mask · 37 rotated/moving/disabled/passable/flexible bodies · camera rebase and pour"
    );
    Ok(())
}

/// Compare all five fields, dynamic occupancy, and hydro output with the old path.
pub fn empty() -> Result<()> {
    use strata_native::{physics::Physics, world::World};
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for scenario in 0..7 {
        let mut reference = None;
        for old in [true, false] {
            let mut s = audit_checks::scene(137);
            for c in s.world.chunks.values_mut() {
                c.water.fill(0.0);
            }
            s.physics = Physics::new(20.0, 20.0);
            s.physics
                .spawn_custom(BodyKind::Crate, 150.0, 155.0, [15.0, 13.0])
                .unwrap();
            if scenario == 1 {
                let (k, i) = World::location(170, 279);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
            if scenario == 2 {
                let (k, i) = World::location(170, 279);
                let mut motion = vec![0; 128 * 128 * 2];
                motion[i] = 22.0f32.to_bits();
                s.world.water_momentum.insert(k, motion);
            }
            if scenario == 4 {
                let mut c = s.world.terrain.generate(8, 1);
                c.cells.fill(0);
                c.water.fill(0.0);
                c.water[100 * 128 + 80] = 1.0;
                s.world.chunks.insert((8, 1), c);
            }
            gpu.reset_world(137);
            gpu.environment.water.reference_empty_water_steps = old;
            gpu.environment.water.reference_region_water_steps = old;
            let skipped = gpu.environment.water.empty_steps_skipped;
            for n in 0..12 {
                s.tick = 137 + n;
                // Changing rigid geometry must still update the mask while water sleeps.
                for prop in &s.physics.props {
                    let body = &mut s.physics.scene.bodies[prop.handle];
                    body.set_translation(
                        rapier2d::prelude::Vector::new((150.0 + n as f32) / PX, 155.0 / PX),
                        false,
                    );
                }
                if n == 8 {
                    match scenario {
                        0 => s.water_pours.push([170, 270, 2, 400]),
                        3 => {
                            gpu.synchronize_environment(&mut s)?;
                            let (k, i) = World::location(170, 270);
                            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
                            gpu.environment.water.editor_upload(
                                &gpu.queue,
                                &s.world,
                                &[(170, 270)],
                            );
                        }
                        4 => s.camera = [1024.0, 128.0],
                        5 => s.water_pours.push([170, 270, 2, -400]),
                        _ => (),
                    }
                }
                gpu.advance_environment(&mut s)?;
                // Paused presentation cannot advance water or consume deferred clock steps.
                gpu.advance_environment(&mut s)?;
            }
            let result = (
                capture::read_storage(
                    &gpu.device,
                    &gpu.queue,
                    &gpu.environment.water.buffer,
                    64 * 128 * 128 * 4 * 5,
                )?,
                capture::read_storage(
                    &gpu.device,
                    &gpu.queue,
                    &gpu.environment.water.dynamic_mask,
                    64 * 128 * 128 * 4,
                )?,
                capture::read_storage(
                    &gpu.device,
                    &gpu.queue,
                    &gpu.environment.water.hydro,
                    (crate::water::SPLASH_BASE + crate::water::SPLASH_COUNT * 2) as u64 * 16,
                )?,
            );
            let skip_count = gpu.environment.water.empty_steps_skipped - skipped;
            if old {
                ensure!(skip_count == 0);
                reference = Some(result);
            } else {
                let expected = reference.as_ref().unwrap();
                ensure!(
                    result == *expected,
                    "empty-water optimization changed GPU state, scenario {scenario}"
                );
                if matches!(scenario, 1 | 2) {
                    ensure!(skip_count == 0, "nonempty state was skipped");
                } else {
                    ensure!(skip_count > 0, "empty state did not skip any work");
                }
                println!(
                    "EMPTY WATER scenario {scenario}: exact fields/mask/hydro, {skip_count} solver ticks skipped"
                );
            }
        }
    }
    gpu.environment.water.reference_empty_water_steps = false;
    println!(
        "GPU EMPTY WATER PASS: exact dry/wet/pour/editor/stream/momentum states and paused clock"
    );
    Ok(())
}
