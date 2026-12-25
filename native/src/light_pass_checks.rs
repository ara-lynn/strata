//! Exact images for removing a player-light ray march with zero contribution.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{glow::Glow, physics::BodyKind, simulation::Simulation};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    // Background workers must not introduce scenery between the oracle frames.
    s.map_metadata.far_plan = Default::default();
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    s.camera = [0.3, 1024.7];
    s.free_camera = true;
    s.weather.enabled = false;
    for y in 7..12 {
        for x in 0..5 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    let surface = s.world.terrain.surface(170) as f32;
    s.scenery
        .add_lamp(&mut s.physics, 210, (surface - 12.0) as i32)
        .unwrap();
    let id = s
        .physics
        .spawn(BodyKind::Crate, 150.0, surface - 20.0)
        .unwrap();
    s.physics.configure_glow(
        id,
        Glow {
            intensity: 1.5,
            color: [60, 90, 255],
            radius: 12.0,
        },
    );
    for night in [false, true] {
        for offset in [-19.0, -4.0, 28.0] {
            s.night = night;
            s.teleport(170.0, surface + offset);
            gpu.reference_player_shadows = true;
            let reference = capture::read_frame(&mut gpu, &mut s, [280.0, surface + 20.0])?;
            gpu.reference_player_shadows = false;
            let optimized = capture::read_frame(&mut gpu, &mut s, [280.0, surface + 20.0])?;
            ensure!(
                reference == optimized,
                "player-light optimization changed image: night={night}, depth offset={offset}, channels={}, max_delta={}",
                reference
                    .iter()
                    .zip(&optimized)
                    .filter(|(a, b)| a != b)
                    .count(),
                reference
                    .iter()
                    .zip(&optimized)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap()
            );
        }
    }
    println!(
        "GPU LIGHT PASSES PASS: six pixel-identical frames · day/night · above ground / partial entry / underground · colored emissive body and lantern"
    );
    Ok(())
}
