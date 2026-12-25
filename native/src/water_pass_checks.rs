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
