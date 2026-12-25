//! GPU regressions for chemical water feedback, steam and colored masked bloom.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    physics::Physics,
    reactive_liquids::{ACID, LAVA, METAL},
    simulation::Simulation,
    world::World,
};
fn sum_difference(a: &[u8], b: &[u8], x0: usize, x1: usize) -> [u64; 3] {
    let mut sum = [0; 3];
    for y in 290..460 {
        for x in x0..x1 {
            let i = (y * 800 + x) * 3;
            for c in 0..3 {
                sum[c] += a[i + c].saturating_sub(b[i + c]) as u64;
            }
        }
    }
    sum
}
fn water_mass(gpu: &Renderer) -> Result<[u64; 2]> {
    let data = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        1048576 * 4,
    )?;
    let mut total = [0; 2];
    for (basin, (x0, x1)) in [(40, 165), (235, 360)].into_iter().enumerate() {
        for y in 140..221 {
            for x in x0..x1 {
                let i = (((y / 128) % 8) * 8 + (x / 128) % 8) * 16384 + (y % 128) * 128 + x % 128;
                total[basin] +=
                    u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()) as u64;
            }
        }
    }
    Ok(total)
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.night = true;
    s.weather.enabled = false;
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
    for (a, b, m) in [(40, 165, LAVA), (235, 360, ACID)] {
        for x in a..b {
            s.world.set(x, 220, 2);
        }
        for y in 150..220 {
            s.world.set(a, y, 2);
            s.world.set(b - 1, y, 2);
        }
        for y in 185..220 {
            for x in a + 1..a + 76 {
                s.world.set(x, y, m);
            }
        }
        for y in 190..220 {
            for x in a + 76..b - 1 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
        for y in 205..220 {
            for x in a + 15..a + 21 {
                s.world.set(x, y, METAL);
            }
        }
    }
    // A wooden overhang is in direct lava contact, acid meets its own wooden wall.
    for x in 41..80 {
        s.world.set(x, 184, 8);
    }
    for y in 185..215 {
        s.world.set(234, y, 8);
    }
    s.reactive_liquids.prepare(&mut s.world, s.camera, 0);
    gpu.synchronize_environment(&mut s)?;
    // A paused editor must show both material glows before chemistry starts.
    let on = capture::read_frame(&mut gpu, &mut s, [200.0, 50.0])?;
    capture::write_ppm("/tmp/strata-reactive-liquids.ppm", 800, 600, &on)?;
    gpu.disable_bloom = true;
    let off = capture::read_frame(&mut gpu, &mut s, [200.0, 50.0])?;
    let lava = sum_difference(&on, &off, 65, 330);
    let acid = sum_difference(&on, &off, 460, 735);
    ensure!(
        lava[0] > lava[1] && lava[0] > 1000,
        "lava lacks orange bloom: {lava:?}"
    );
    ensure!(
        acid[1] > acid[0] && acid[1] > 1000,
        "acid lacks green bloom: {acid:?}"
    );
    gpu.disable_bloom = false;
    let before_water = water_mass(&gpu)?;
    // Poison the checkpoint; reactions must still work from GPU samples.
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    for tick in 1..=120 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.bubbles.begin_tick(&s.world, s.camera, tick, 1.0 / 60.0);
        s.reactive_liquids.step(
            &mut s.world,
            &mut s.physics,
            &mut s.fire,
            &mut s.water_pours,
            s.camera,
            tick,
        );
        for pos in &s.reactive_liquids.bubbling {
            s.bubbles.request(&s.world, *pos, [0.0, -16.0], tick);
        }
        s.fire.sources.clear();
        s.fire
            .sources
            .extend(s.reactive_liquids.sources.iter().copied());
        gpu.advance_environment(&mut s)?;
    }
    ensure!(
        s.reactive_liquids.evaporated > 0,
        "GPU water never evaporated"
    );
    ensure!(
        s.reactive_liquids.neutralized > 0,
        "GPU water never neutralized acid"
    );
    ensure!(s.reactive_liquids.dissolved > 0, "metal never melted");
    ensure!(
        s.fire.burning_count() > 0,
        "lava never ignited the wooden overhang"
    );
    let after_water = water_mass(&gpu)?;
    ensure!(
        after_water[0] < before_water[0],
        "evaporation did not remove GPU volume: {before_water:?} -> {after_water:?}"
    );
    ensure!(
        after_water[1] > before_water[1],
        "neutralization did not produce GPU water: {before_water:?} -> {after_water:?}"
    );
    let after = capture::read_frame(&mut gpu, &mut s, [200.0, 50.0])?;
    capture::write_ppm("/tmp/strata-reactive-reactions.ppm", 800, 600, &after)?;
    println!(
        "REACTIVE LIQUIDS GPU PASS: evaporated {} · neutralized {} · dissolved {} · poisoned CPU mirror · orange bloom {lava:?} · green bloom {acid:?} · GPU water {before_water:?} -> {after_water:?}",
        s.reactive_liquids.evaporated, s.reactive_liquids.neutralized, s.reactive_liquids.dissolved
    );
    Ok(())
}
