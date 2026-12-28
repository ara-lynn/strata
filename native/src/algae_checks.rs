//! Fresh GPU water selects rooted vegetation without readback or duplicate blade meshes.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{physics::Physics, simulation::Simulation, world::World};
fn count(a: &[u8], b: &[u8], region: [usize; 4]) -> usize {
    let mut n = 0;
    for y in region[1]..region[3] {
        for x in region[0]..region[2] {
            let i = (y * 2 * 800 + x * 2) * 3;
            if (0..3).any(|c| a[i + c].abs_diff(b[i + c]) > 4) {
                n += 1;
            }
        }
    }
    n
}
fn fill(gpu: &Renderer, top: i32) {
    let mut amounts = vec![0u32; 1048576];
    for y in top..180 {
        for x in 60..300 {
            let (key, offset) = World::location(x, y);
            let slot = key.1.rem_euclid(8) * 8 + key.0.rem_euclid(8);
            amounts[slot as usize * 16384 + offset] = 4096;
        }
    }
    gpu.queue.write_buffer(
        &gpu.environment.water.buffer,
        0,
        bytemuck::cast_slice(&amounts),
    );
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.night = false;
    s.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((x, y), c);
        }
    }
    for x in 60..300 {
        s.world.set(x, 180, 12);
        s.world.set(x, 181, 2);
    }
    gpu.synchronize_environment(&mut s)?;
    fill(&gpu, 110);
    let wet = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    let roots = s.grass.roots.clone();
    ensure!(!roots.is_empty(), "no roots");
    s.grass.roots.clear();
    let wet_empty = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    let tall = count(&wet, &wet_empty, [65, 145, 295, 158]);
    ensure!(tall > 40, "no tall algae: {tall}");
    s.grass.roots = roots.clone();
    for c in s.world.chunks.values_mut() {
        c.water.fill(1.0);
    } // stale wet CPU checkpoint
    fill(&gpu, 180);
    let dry = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    s.grass.roots.clear();
    let dry_empty = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    ensure!(
        count(&dry, &dry_empty, [65, 140, 295, 158]) == 0,
        "algae survived GPU draining / CPU wet checkpoint"
    );
    ensure!(
        count(&dry, &dry_empty, [65, 158, 295, 180]) > 150,
        "land grass did not return"
    );
    fill(&gpu, 175);
    s.grass.roots = roots.clone();
    let shallow = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    s.grass.roots.clear();
    let shallow_empty = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 1.0)?;
    ensure!(
        count(&shallow, &shallow_empty, [65, 140, 295, 175]) == 0,
        "terrestrial grass/flowers or algae protrude above water"
    );
    ensure!(
        count(&shallow, &shallow_empty, [65, 175, 295, 180]) > 20,
        "shallow algae missing"
    );
    fill(&gpu, 110);
    s.grass.roots = roots.clone();
    let moving = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 3.0)?;
    s.grass.roots.clear();
    let moving_empty = capture::read_frame_at(&mut gpu, &mut s, [330.0, 80.0], 3.0)?;
    let mut changed = 0;
    for y in 145..180 {
        for x in 65..295 {
            let i = (y * 2 * 800 + x * 2) * 3;
            let a = (0..3).any(|c| wet[i + c].abs_diff(wet_empty[i + c]) > 4);
            let b = (0..3).any(|c| moving[i + c].abs_diff(moving_empty[i + c]) > 4);
            changed += usize::from(a != b);
        }
    }
    ensure!(changed > 20, "algae do not sway: {changed}");
    capture::write_ppm("/tmp/strata-algae-wet.ppm", 800, 600, &wet)?;
    capture::write_ppm("/tmp/strata-algae-dry.ppm", 800, 600, &dry)?;
    println!(
        "GPU ALGAE PASS: {tall} tall pixels, {changed} moving-mask pixels; fresh GPU water / poisoned CPU checkpoint; land grass restored; no flowers above shallow water; no extra probes"
    );
    Ok(())
}
