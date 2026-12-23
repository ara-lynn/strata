use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    actor,
    physics::{BodyKind, Physics},
    simulation::Simulation,
    weapons::Weapon,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(200.0, 60.0);
    s.teleport(200.0, 60.0);
    s.camera = [0.0; 2];
    s.night = false;
    s.weather.enabled = false;
    s.free_camera = true;
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| s.world.terrain.generate(cx, cy));
        }
    }
    s.player.grounded = true;
    let aim = [350.0, 69.0];
    let idle = capture::read_frame(&mut gpu, &mut s, aim)?;
    let atlas = actor::atlas();
    let mut checked = 0;
    for y in 0..28 {
        for x in 0..20 {
            let rgb = atlas[y * actor::WIDTH + x];
            if rgb == 0 || (12..=17).contains(&y) {
                continue;
            }
            let i = ((60 - 5 + y) * 2 * 800 + (200 - 10 + x) * 2) * 3;
            let expected = [
                ((rgb >> 16) & 255) as f32 * 0.8,
                ((rgb >> 8) & 255) as f32 * 0.8,
                (rgb & 255) as f32 * 0.8,
            ];
            for c in 0..3 {
                ensure!(
                    (idle[i + c] as f32 - expected[c]).abs() <= 1.0,
                    "sprite color changed at {x},{y}"
                );
            }
            for d in [3, 800 * 3, 800 * 3 + 3] {
                ensure!(
                    idle[i..i + 3] == idle[i + d..i + d + 3],
                    "sprite was blurred at 2x scale"
                );
            }
            checked += 1;
        }
    }
    ensure!(checked > 100, "not enough source sprite pixels rendered");
    s.player.vx = 76.0;
    let walk = capture::read_frame(&mut gpu, &mut s, aim)?;
    s.player.grounded = false;
    s.player.vy = -100.0;
    let jump = capture::read_frame(&mut gpu, &mut s, aim)?;
    s.tool_animation = 0.1;
    s.weapon = Weapon::Pickaxe;
    let action = capture::read_frame(&mut gpu, &mut s, aim)?;
    ensure!(
        idle != walk && walk != jump && jump != action,
        "sprite animation states did not change"
    );
    s.player.grounded = true;
    s.player.vx = 0.0;
    s.player.vy = 0.0;
    s.tool_animation = 0.0;
    s.weapon = Weapon::Launcher;
    let passive = capture::read_frame(&mut gpu, &mut s, [50.0, 69.0])?;
    for y in 0..28 {
        for x in 0..20 {
            if (12..=17).contains(&y) {
                continue;
            }
            let i = ((60 - 5 + y) * 2 * 800 + (200 - 10 + x) * 2) * 3;
            ensure!(
                passive[i..i + 3] == idle[i..i + 3],
                "passive cursor movement turned the sprite"
            );
        }
    }
    s.facing.update(1, true, -150.0);
    let left = capture::read_frame(&mut gpu, &mut s, [50.0, 69.0])?;
    ensure!(left != idle, "Guide did not turn towards the aim");
    for y in 0..28 {
        for x in 0..20 {
            let rgb = atlas[(y + 28) * actor::WIDTH + x];
            if rgb == 0 || (12..=17).contains(&y) {
                continue;
            }
            let i = ((60 - 5 + y) * 2 * 800 + (200 - 10 + x) * 2) * 3;
            let expected = [
                ((rgb >> 16) & 255) as f32 * 0.8,
                ((rgb >> 8) & 255) as f32 * 0.8,
                (rgb & 255) as f32 * 0.8,
            ];
            for c in 0..3 {
                ensure!(
                    (left[i + c] as f32 - expected[c]).abs() <= 1.0,
                    "sprite did not mirror its source pixels"
                );
            }
        }
    }

    s.physics.spawn(BodyKind::Crate, 218.0, 70.0).unwrap();
    s.physics
        .update_drag([200.0, 60.0], true, &s.world, 1.0 / 60.0);
    ensure!(s.physics.grab_info().is_some(), "nearby pickup failed");
    let carrying_right = capture::read_frame(&mut gpu, &mut s, [350.0, 130.0])?;
    let carrying_down = capture::read_frame(&mut gpu, &mut s, [350.0, 250.0])?;
    for y in 0..600 {
        for x in 0..800 {
            // The weapon crosshair itself still follows the mouse.
            if (x as i32 - 700).abs() <= 12
                && ((y as i32 - 260).abs() <= 12 || (y as i32 - 500).abs() <= 12)
            {
                continue;
            }
            let i = (y * 800 + x) * 3;
            ensure!(
                carrying_right[i..i + 3] == carrying_down[i..i + 3],
                "mouse aim affected carry rendering outside the crosshair at {x},{y}"
            );
        }
    }
    capture::write_ppm("/tmp/strata-guide-carry.ppm", 800, 600, &carrying_right)?;
    s.physics.release_drag();

    capture::write_ppm("/tmp/strata-guide-idle.ppm", 800, 600, &idle)?;
    capture::write_ppm("/tmp/strata-guide-action.ppm", 800, 600, &action)?;
    println!(
        "GPU ACTOR PASS: {checked} exact source pixels · crisp 2x presentation · idle/walk/jump/action/turn · nearby carry without mouse tether"
    );
    Ok(())
}
