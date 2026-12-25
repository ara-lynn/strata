//! A free-surface ripple must never detach a shallow pool from its solid bed.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{physics::Physics, simulation::Simulation, world::World};
fn row_equal(a: &[u8], b: &[u8], y: usize) -> bool {
    (110..270).all(|x| {
        let i = (y * 2 * 800 + x * 2) * 3;
        a[i..i + 3] == b[i..i + 3]
    })
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.debug_water_coverage = true;
    for depth in [1, 2, 4, 6, 10, 14] {
        gpu.reset_world(0);
        let mut s = Simulation::new(137);
        s.world.chunks.clear();
        s.physics = Physics::new(20.0, 20.0);
        s.teleport(20.0, 20.0);
        s.camera = [0.0, 1024.0];
        s.free_camera = true;
        s.weather.enabled = false;
        s.night = true;
        s.map_metadata.far_plan = Default::default();
        s.map_metadata.far_plan.generated = true;
        s.map_metadata.far_plan.ground = Some(Default::default());
        for y in 8..12 {
            for x in 0..4 {
                let mut c = s.world.terrain.generate(x, y);
                c.cells.fill(0);
                c.background.fill(0);
                c.water.fill(0.0);
                s.world.chunks.insert((x, y), c);
            }
        }
        for y in 1200..1260 {
            for x in 90..290 {
                s.world.set(x, y, 2);
            }
        }
        for y in 1200 - depth..1200 {
            for x in 96..288 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
        let reference = capture::read_frame(&mut gpu, &mut s, [350.0, 1100.0])?;
        for height in [-10.0f32, -3.0, 3.0, 10.0] {
            for x in 96..288 {
                let (k, i) = World::location(x, 1200 - depth);
                let slot = k.1.rem_euclid(8) * 8 + k.0.rem_euclid(8);
                let at = (3 * 1048576 + slot as usize * 16384 + i) * 4;
                gpu.queue.write_buffer(
                    &gpu.environment.water.buffer,
                    at as u64,
                    bytemuck::bytes_of(&height),
                );
            }
            let frame = capture::read_frame(&mut gpu, &mut s, [350.0, 1100.0])?;
            ensure!(
                row_equal(&reference, &frame, 1199 - 1024),
                "water bed separated/changed: depth={depth}, wave={height}"
            );
            if height < 0.0 {
                ensure!(
                    reference != frame,
                    "free surface stopped rippling: depth={depth}"
                );
            }
            if depth == 2 && height < 0.0 {
                capture::write_ppm("/tmp/strata-water-bottom.ppm", 800, 600, &frame)?;
            }
        }
    }
    println!(
        "GPU WATER EDGE PASS: 1/2/4/6/10/14px pools · ±3/10px waves · bed pixels exact · free surface still ripples"
    );
    Ok(())
}
