//! Verify emissive coals and persistent scorch using the actual GPU shader.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    physics::{BodyKind, Physics},
    simulation::{Grain, Simulation},
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(200.0, 100.0);
    s.teleport(200.0, 100.0);
    s.camera = [0.0; 2];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for (x, heat) in [(100.0, 1.0), (110.0, 0.0)] {
        s.grains.push(Grain {
            ember: 0.0,
            burning: heat,
            color: 0,
            seed: 137,
            x,
            y: 100.0,
            vx: 0.0,
            vy: 0.0,
            mat: 17,
        });
    }
    let id = s.physics.spawn(BodyKind::Crate, 160.0, 100.0).unwrap();
    let before = capture::read_frame(&mut gpu, &mut s, [250.0, 100.0])?;
    let brightness = |image: &[u8], x: usize, y: usize| -> usize {
        let i = (y * 2 * 800 + x * 2) * 3;
        image[i..i + 3].iter().map(|&v| v as usize).sum()
    };
    ensure!(
        brightness(&before, 100, 100) > brightness(&before, 110, 100) + 120,
        "hot coal does not visibly glow above cold charcoal"
    );
    s.physics.scorch(id, 0, 0);
    let after = capture::read_frame(&mut gpu, &mut s, [250.0, 100.0])?;
    let mut darker = 0;
    for y in 93..98 {
        for x in 153..158 {
            if brightness(&after, x, y) + 15 < brightness(&before, x, y) {
                darker += 1;
            }
        }
    }
    ensure!(darker >= 5, "scorch did not darken the generic wooden prop");
    capture::write_ppm("/tmp/strata-embers.ppm", 800, 600, &after)?;
    println!(
        "GPU EMBERS PASS: hot coals glow · cold charcoal is dark · extinguished wood retains pixel-sharp scorch"
    );
    Ok(())
}
