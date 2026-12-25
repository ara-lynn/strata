//! Real GPU feedback drives floating, not the obsolete CPU water checkpoint.
use crate::renderer::Renderer;
use anyhow::{Result, ensure};
use strata_native::{
    physics::Physics,
    simulation::{Grain, Simulation},
    world::World,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    for y in 0..3 {
        for x in 0..4 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((x, y), c);
        }
    }
    for y in 170..220 {
        for x in 40..350 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    for x in 40..350 {
        s.world.set(x, 220, 2);
    }
    for y in 170..220 {
        s.world.set(39, y, 2);
        s.world.set(350, y, 2);
    }
    s.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 1,
        x: 180.5,
        y: 169.2,
        vx: 0.0,
        vy: 0.0,
        mat: 14,
    });
    gpu.synchronize_environment(&mut s)?;
    // Intentionally poison the GPU-owned CPU mirror. Reads of this copy would sink the leaf.
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    for tick in 1..=360 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.leaf_water.prepare(&s.grains, &[], s.camera, tick);
        if tick > 3 {
            let g = &mut s.grains[0];
            ensure!(
                s.leaf_water.apply(g, &s.world, 0.0, tick, 1.0 / 60.0),
                "GPU sample missing at {tick}"
            );
            g.x += g.vx / 60.0;
            g.y += g.vy / 60.0;
            if tick < 100 {
                ensure!(g.y < 170.0, "leaf sank immediately: {}", g.y);
            }
        }
        gpu.advance_environment(&mut s)?;
        if tick == 90 || tick == 360 {
            let pixels = crate::capture::read_frame(&mut gpu, &mut s, [360.0, 50.0])?;
            crate::capture::write_ppm(
                if tick == 90 {
                    "/tmp/strata-leaf-float.ppm"
                } else {
                    "/tmp/strata-leaf-sink.ppm"
                },
                800,
                600,
                &pixels,
            )?;
        }
    }
    let g = &s.grains[0];
    ensure!(
        g.y > 174.0 && g.y < 192.0,
        "leaf did not sink gradually: {}",
        g.y
    );
    println!(
        "GPU LEAF WATER PASS: GPU-owned water · deliberately dry CPU mirror · surface retention · gradual sinking · bounded fixed-tick samples"
    );
    Ok(())
}
