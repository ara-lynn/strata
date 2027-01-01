//! Real rendered regressions: radial player light, material depth and unlit editing.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{physics::Physics, simulation::Simulation};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.world.water_thermal.clear();
    s.world.water_momentum.clear();
    s.physics = Physics::new(200.0, 1370.0);
    s.teleport(200.0, 1370.0);
    s.camera = [0.0, 1280.0];
    s.free_camera = true;
    s.weather.enabled = false;
    s.night = true;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 8..14 {
        for cx in 0..5 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(2);
            c.water.fill(0.0);
            c.anchors.fill(0);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        for y in 1280..1305 {
            s.world.set(x, y, 2);
        }
        for y in 1500..1660 {
            s.world.set(x, y, 5);
        }
    }
    for y in 1280..1660 {
        for x in 0..10 {
            s.world.set(x, y, 2);
        }
        for x in 390..400 {
            s.world.set(x, y, 2);
        }
    }
    s
}
fn luma(frame: &[u8], x: usize, y: usize) -> f32 {
    let mut sum = 0.0;
    for dy in 0..5 {
        for dx in 0..5 {
            let i = ((y + dy) * 400 + x + dx) * 3;
            sum += (frame[i] as f32 + frame[i + 1] as f32 + frame[i + 2] as f32) / 3.0;
        }
    }
    sum / 25.0
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(400, 300);
    gpu.disable_bloom = true;
    let mut s = scene();
    let a = capture::read_frame(&mut gpu, &mut s, [350.0, 1378.0])?;
    let b = capture::read_frame(&mut gpu, &mut s, [50.0, 1378.0])?;
    for y in 0..300 {
        for x in 0..400 {
            if s.world.get(x, y + 1280).is_some_and(|m| m != 0) {
                let i = (y as usize * 400 + x as usize) * 3;
                ensure!(
                    a[i..i + 3] == b[i..i + 3],
                    "aim changes terrain lighting at{x},{y}"
                );
            }
        }
    }
    let left = luma(&a, 128, 96);
    let right = luma(&a, 268, 96);
    let far = luma(&a, 15, 96);
    println!("RADIAL LIGHT: left {left:.2}, right {right:.2}, far {far:.2}");
    ensure!(
        left > far * 1.5 && right > far * 1.5,
        "player light has no broad radial falloff"
    );
    ensure!(
        (left - right).abs() / left.max(right) < 0.25,
        "player light is directional"
    );
    capture::write_ppm("/tmp/strata-player-radial.ppm", 400, 300, &a)?;
    for y in 1306..1499 {
        for x in 238..248 {
            s.world.set(x, y, 20);
        }
    }
    let shadow = capture::read_frame(&mut gpu, &mut s, [350.0, 1378.0])?;
    ensure!(
        luma(&shadow, 268, 96) < right * 0.8,
        "radial light passes through solid wall"
    );
    // Each ordinary solid uses its own contour, including baked colours.
    for (material, baked) in [
        (2, false),
        (5, false),
        (6, false),
        (3, false),
        (4, false),
        (7, false),
        (21, false),
        (2, true),
    ] {
        for y in 1500..1660 {
            for x in 11..390 {
                if baked {
                    s.world.set_colored(x, y, material, 0x86705a);
                } else {
                    s.world.set_colored(x, y, material, 0);
                }
            }
        }
        gpu.editor_light = false;
        let game = capture::read_frame(&mut gpu, &mut s, [350.0, 1378.0])?;
        let edge = luma(&game, 120, 222);
        let middle = luma(&game, 120, 240);
        let core = luma(&game, 120, 266);
        ensure!(
            edge > middle + 1.0 && middle > core,
            "no depth falloff for material{material}, baked{baked}: {edge}/{middle}/{core}"
        );
        ensure!(
            core < 0.6,
            "solid core stays lit for material{material}, baked{baked}: {core}"
        );
        gpu.editor_light = true;
        let editing = capture::read_frame(&mut gpu, &mut s, [350.0, 1378.0])?;
        ensure!(
            luma(&editing, 120, 266) > 20.0,
            "editing hides the deep cut"
        );
        if material == 5 && !baked {
            capture::write_ppm("/tmp/strata-cut-depth.ppm", 400, 300, &game)?;
            capture::write_ppm("/tmp/strata-cut-unlit.ppm", 400, 300, &editing)?;
        }
        println!(
            "CUT DEPTH PASS material{material}, baked{baked}: edge{edge:.2} middle{middle:.2} core{core:.2}"
        );
    }
    // Ice keeps the old translucent path, including GPU-frozen water before CPU contours catch up.
    for y in 1500..1660 {
        for x in 11..390 {
            s.world.set_colored(x, y, 13, 0);
        }
    }
    gpu.editor_light = false;
    let ice = capture::read_frame(&mut gpu, &mut s, [350.0, 1378.0])?;
    ensure!(
        luma(&ice, 120, 266) > 1.0,
        "ice inherited opaque-cut blackout"
    );
    println!(
        "GPU PLAYER LIGHT PASS: aim independent · symmetric radial falloff · occlusion · all terrain cuts · baked colours · unlit editing"
    );
    Ok(())
}
