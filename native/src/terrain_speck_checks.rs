//! Offscreen regression: singleton terrain is matter, not an eternal anchor.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{physics::Physics, simulation::Simulation, world::World};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    s.night = false;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.physics = Physics::new(20.0, 260.0);
    s.world.chunks.clear();
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 280..300 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    let cases = [(60, 2), (100, 1), (140, 6), (180, 10), (220, 12), (260, 20)];
    for (x, mat) in cases {
        s.world.set_colored(x, 80, mat, 0xc0a080 + x as u32);
        let (key, i) = World::location(x, 80);
        s.world.chunks.get_mut(&key).unwrap().anchors[i] = mat;
    }
    // A real connected ledge, not another unsupported miniature island.
    for y in 80..280 {
        for x in 300..308 {
            s.world.set(x, y, 2);
        }
    }
    s.world.set(299, 80, 2);
    s.world.structural_changes.clear();
    let units = |s: &Simulation| {
        s.world
            .chunks
            .values()
            .map(|c| c.cells.iter().filter(|&&m| m != 0).count())
            .sum::<usize>()
            + s.grains.len()
    };
    let before_units = units(&s);
    let before = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    capture::write_ppm("/tmp/strata-terrain-specks-before.ppm", 800, 600, &before)?;
    for _ in 0..2 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    for (x, _) in cases {
        ensure!(
            s.world.get(x, 80) == Some(0),
            "anchored pixel remained at {x},80"
        );
    }
    ensure!(
        units(&s) == before_units,
        "singleton conversion changed volume"
    );
    for _ in 0..30 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    ensure!(
        units(&s) == before_units,
        "falling singleton changed volume"
    );
    for (x, mat) in cases {
        ensure!(
            s.grains.iter().any(|g| g.color == 0xc0a080 + x as u32
                && g.mat == strata_native::fracture::debris(mat)
                && g.y > 100.0),
            "pixel {x} did not fall as its material"
        );
    }
    ensure!(
        s.world.get(299, 80) == Some(2) && s.world.get(300, 80) == Some(2),
        "connected ledge was erased"
    );
    let after = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    ensure!(before != after, "falling terrain did not change the image");
    capture::write_ppm("/tmp/strata-terrain-specks-after.ppm", 800, 600, &after)?;
    println!(
        "GPU TERRAIN SPECK PASS: 6 anchored isolated materials fell, exact volume/color, connected ledge retained"
    );
    Ok(())
}
