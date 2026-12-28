//! GPU regressions for forecast rain contacts and emissive lava bubbles.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{bubbles::Bubble, physics::Physics, simulation::Simulation, world::World};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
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
    s
}
fn total_water(data: &[u8]) -> u64 {
    data[..1048576 * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| u32::from_le_bytes(*v) as u64)
        .sum()
}
pub fn rain() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for local in [false, true] {
        let mut s = scene();
        gpu.reset_world(0);
        if local {
            s.physics
                .flows
                .replace(vec![strata_native::engine::flows::FlowSource {
                    id: 1,
                    position: [180.0, 100.0],
                    radius: 512.0,
                    velocity: [2000.0, 0.0],
                    influence: 1.0,
                    owner: None,
                }])?;
        }
        for x in 40..350 {
            s.world.set(x, 220, 2);
        }
        for y in 110..220 {
            s.world.set(40, y, 2);
            s.world.set(349, y, 2);
        }
        for y in 120..220 {
            for x in 41..349 {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            }
        }
        s.weather.drops.push(serde_json::from_value(
            serde_json::json!({"x":180.5,"y":95.5,"vx":0.0,"vy":220.0,"life":3.0}),
        )?);
        gpu.synchronize_environment(&mut s)?;
        let initial = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            1048576 * 4,
        )?;
        let before = total_water(&initial);
        for c in s.world.chunks.values_mut() {
            c.water.fill(0.0);
        }
        let mut impact_y = -1;
        let mut authoritative_y = None;
        let mut captured = false;
        for tick in 1..=40 {
            s.tick = tick;
            while !gpu.environment_ready(&mut s)? {
                gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(20)),
                })?;
            }
            let forecast_y = s
                .weather
                .surface
                .samples
                .get(&1)
                .and_then(|s| s.hit)
                .map(|p| p[1].floor() as i32);
            if local {
                if tick == 4 {
                    let mut source = s.physics.flows.sources()[0];
                    source.velocity = [-2000.0, 0.0];
                    s.physics.flows.replace(vec![source])?;
                }
                s.weather.step_with_forces(
                    &s.world,
                    |_, _| false,
                    s.camera,
                    (tick, 12.0),
                    &mut s.water_pours,
                    Some(strata_native::engine::fields::ForceSources {
                        fields: &s.physics.fields,
                        flows: &s.physics.flows,
                    }),
                );
            } else {
                s.weather
                    .step(&s.world, s.camera, tick, 12.0, &mut s.water_pours);
            }
            for drop in &s.weather.drops {
                ensure!(
                    drop.y <= 120.1,
                    "rain crossed the water surface: {}",
                    drop.y
                );
            }
            if let Some(p) = s.water_pours.first() {
                impact_y = p[1];
                authoritative_y = forecast_y;
            }
            gpu.advance_environment(&mut s)?;
            if s.weather.surface.impacts > 0 && !captured {
                let pixels = capture::read_frame(&mut gpu, &mut s, [300.0, 50.0])?;
                capture::write_ppm("/tmp/strata-rain-water.ppm", 800, 600, &pixels)?;
                captured = true;
            }
        }
        ensure!(
            s.weather.drops.is_empty() && s.weather.surface.impacts == 1,
            "rain failed to collide exactly once"
        );
        ensure!(
            Some(impact_y) == authoritative_y && (local || impact_y == 120),
            "rain missed the authoritative surface: {impact_y} vs {authoritative_y:?}"
        );
        let final_state = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            1048576 * 5 * 4,
        )?;
        let after = total_water(&final_state);
        ensure!(
            after == before + 256,
            "rain volume incorrect: {before} -> {after}"
        );
        let wave = final_state[1048576 * 3 * 4..1048576 * 4 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_bits(u32::from_le_bytes(*v)).abs())
            .fold(0.0, f32::max);
        ensure!(wave > 0.0001, "rain caused no surface ripple");
        println!(
            "GPU RAIN WATER PASS local={local}: poisoned CPU mirror · no underwater traversal · one impact at y={impact_y} · exact +256 units · ripple {wave:.5} · /tmp/strata-rain-water.ppm"
        );
    }
    Ok(())
}
pub fn lava_glow() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    s.night = true;
    for y in 170..210 {
        for x in 160..220 {
            s.world.set(x, y, 18);
        }
    }
    s.bubbles.particles.push(Bubble {
        x: 185.0,
        y: 185.0,
        vx: 0.0,
        vy: -9.0,
        life: 0.7,
        kind: 54,
        surface: 170.0,
        size: 2.5,
        age: 0.0,
        flow: [0.0; 2],
        seed: 19,
        glow: 0.0,
    });
    let off = capture::read_frame(&mut gpu, &mut s, [300.0, 50.0])?;
    s.bubbles.particles[0].glow = 1.0;
    let on = capture::read_frame(&mut gpu, &mut s, [300.0, 50.0])?;
    let mut addition = 0i64;
    for y in 358..390 {
        for x in 358..390 {
            for c in 0..3 {
                let i = (y * 800 + x) * 3 + c;
                addition += on[i] as i64 - off[i] as i64;
            }
        }
    }
    ensure!(addition > 20, "lava bubble did not add glow: {addition}");
    capture::write_ppm("/tmp/strata-lava-bubble-glow.ppm", 800, 600, &on)?;
    println!(
        "GPU LAVA BUBBLE PASS: explicit orange emission · added halo {addition} · translucent filled core · /tmp/strata-lava-bubble-glow.ppm"
    );
    Ok(())
}
pub fn floating_rest() -> Result<()> {
    use rapier2d::prelude::Rotation;
    use strata_native::{
        physics::{BodyKind, PX, PhysicsStep},
        simulation::Player,
    };
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    for x in 40..350 {
        s.world.set(x, 240, 2);
    }
    for y in 100..240 {
        s.world.set(40, y, 2);
        s.world.set(349, y, 2);
    }
    for y in 120..240 {
        for x in 41..349 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    let crate_id = s.physics.spawn(BodyKind::Crate, 120.0, 180.0).unwrap();
    let beam_id = s
        .physics
        .spawn_custom(BodyKind::Beam, 260.0, 170.0, [64.0, 8.0])
        .unwrap();
    let handles =
        [crate_id, beam_id].map(|id| s.physics.props.iter().find(|p| p.id == id).unwrap().handle);
    s.physics.scene.bodies[handles[1]].set_rotation(Rotation::new(0.16), true);
    let mut dummy = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    let mut low = [f32::MAX; 2];
    let mut high = [f32::MIN; 2];
    let mut speed = [0.0f32; 2];
    gpu.synchronize_environment(&mut s)?;
    for tick in 1..=660 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.physics.step(
            &s.world,
            &mut dummy,
            PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        gpu.advance_environment(&mut s)?;
        if tick > 540 {
            for (i, &h) in handles.iter().enumerate() {
                let b = &s.physics.scene.bodies[h];
                let y = b.translation().y * PX;
                low[i] = low[i].min(y);
                high[i] = high[i].max(y);
                speed[i] = speed[i].max(b.linvel().y.abs() * PX);
            }
        }
    }
    for i in 0..2 {
        ensure!(
            high[i] - low[i] < 2.0 && speed[i] < 8.0,
            "wood keeps bouncing: item={i}, y={}..{}, speed={}",
            low[i],
            high[i],
            speed[i]
        );
        ensure!(
            low[i] > 110.0 && high[i] < 135.0,
            "wood failed to rise to surface: {}..{}",
            low[i],
            high[i]
        );
    }
    let pixels = capture::read_frame(&mut gpu, &mut s, [300.0, 50.0])?;
    capture::write_ppm("/tmp/strata-floating-rest.ppm", 800, 600, &pixels)?;
    println!(
        "GPU FLOAT REST PASS: crate and tilted beam · 660 fixed ticks · final ranges {:?} · speeds {speed:?} · /tmp/strata-floating-rest.ppm",
        [high[0] - low[0], high[1] - low[1]]
    );
    Ok(())
}

pub fn rain_lighting() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    s.world.chunks.clear();
    s.camera = [0.0, 1024.0];
    s.free_camera = false;
    s.night = true;
    s.teleport(20.0, 20.0); // No cave flashlight; test the lamp independently.
    for cy in 8..12 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..400 {
        for y in 1096..1100 {
            s.world.set(x, y, 2);
        }
    }
    s.weather
        .drops
        .push(serde_json::from_value(serde_json::json!({
            "x":180.5,"y":1150.5,"vx":0.0,"vy":180.0,"life":3.0
        }))?);
    s.weather.surface.impact([205.5, 1150.5], 0.0);
    let pixel = |frame: &[u8], x: usize| -> [u8; 3] {
        let i = (126 * 2 * 800 + x * 2) * 3;
        frame[i..i + 3].try_into().unwrap()
    };
    let dark = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    s.scenery.add_lamp(&mut s.physics, 230, 1150).unwrap();
    let lit = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    for x in [180, 205] {
        let a = pixel(&dark, x);
        let b = pixel(&lit, x);
        ensure!(
            b.iter().map(|&v| v as u32).sum::<u32>()
                > a.iter().map(|&v| v as u32).sum::<u32>() + 35,
            "rain/splash ignores lighting at {x}: dark={a:?}, lit={b:?}"
        );
        ensure!(
            u32::from(b[0]) * u32::from(a[2]) > u32::from(a[0]) * u32::from(b[2]),
            "rain/splash lost warm light color at {x}: dark={a:?}, lit={b:?}"
        );
    }
    capture::write_ppm("/tmp/strata-rain-dark.ppm", 800, 600, &dark)?;
    capture::write_ppm("/tmp/strata-rain-lit.ppm", 800, 600, &lit)?;
    for x in 218..222 {
        for y in 1100..1324 {
            s.world.set(x, y, 2);
        }
    }
    let shadow = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    let brightness = |c: [u8; 3]| c.into_iter().map(u32::from).sum::<u32>();
    ensure!(
        brightness(pixel(&shadow, 180)) + 30 < brightness(pixel(&lit, 180)),
        "rain receives light through opaque wall"
    );
    println!(
        "GPU RAIN LIGHT PASS: cave drops and splashes · dark {:?} · warm lamp {:?} · wall shadow {:?}",
        pixel(&dark, 180),
        pixel(&lit, 180),
        pixel(&shadow, 180)
    );
    Ok(())
}

/// Shared sparse patches must use GPU water even when the CPU checkpoint is stale.
pub fn snow_navigation() -> Result<()> {
    use strata_native::{snow::Flake, water_contacts::WaterContacts};
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    s.snow.enabled = false;
    s.wind = 0.0;
    for x in 100..260 {
        s.world.set(x, 220, 2);
        for y in 160..220 {
            let (key, i) = World::location(x, y);
            s.world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
        }
    }
    for y in 160..221 {
        s.world.set(99, y, 2);
        s.world.set(260, y, 2);
    }
    s.snow.flakes.push(Flake {
        x: 180.5,
        y: 159.7,
        vx: 0.0,
        vy: 36.0,
        seed: 1,
        life: 12.0,
        heat_grace: 0.0,
    });
    gpu.synchronize_environment(&mut s)?;
    let initial = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        1048576 * 4,
    )?;
    let before = total_water(&initial);
    for c in s.world.chunks.values_mut() {
        c.water.fill(0.0);
    }
    let mut shore_stopped = false;
    for tick in 1..=16 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.water_contacts.begin(tick);
        if tick > 3 {
            shore_stopped |= !s.water_contacts.safe_step(
                &s.world,
                &s.physics,
                [90.0, 139.0],
                [5.0, 21.0],
                20.0,
                tick,
            );
        }
        s.snow.step_with_water(
            &mut s.world,
            &s.physics,
            s.camera,
            tick,
            0.0,
            &[],
            &mut s.water_pours,
            &mut s.water_contacts,
        );
        // Check the decoded levels themselves, not just conservative unknown-water avoidance.
        if tick >= 6 {
            ensure!(
                s.water_contacts
                    .sample(&s.world, [180, 160], tick)
                    .is_some_and(|v| v > 0.5),
                "GPU patch absent at {tick}"
            );
        }
        gpu.advance_environment(&mut s)?;
    }
    ensure!(shore_stopped, "shore guard ignored GPU water");
    ensure!(
        s.snow.flakes.is_empty(),
        "snow did not melt in GPU-owned water"
    );
    let after = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        1048576 * 4,
    )?;
    ensure!(
        total_water(&after) == before + 256,
        "melt volume changed: {} -> {}",
        before,
        total_water(&after)
    );
    // Conversely a wet CPU checkpoint must not create fictitious water on a dry GPU.
    let mut dry = scene();
    gpu.reset_world(0);
    gpu.synchronize_environment(&mut dry)?;
    for c in dry.world.chunks.values_mut() {
        c.water.fill(1.0);
    }
    ensure!(
        dry.water_contacts.sample(&dry.world, [180, 160], 0) == Some(0.0),
        "read stale wet checkpoint"
    );
    let mut contacts = WaterContacts::default();
    contacts.set_gpu_possible(false);
    for n in 0..12000 {
        ensure!(contacts.sample(&dry.world, [100 + n % 100, 160], 1) == Some(0.0));
    }
    ensure!(contacts.probes.is_empty(), "dry snow created GPU queries");
    // Water arrives only after the material region has gone to sleep. The sparse
    // paired audit must consume a fresh GPU answer instead of polling expired data forever.
    let mut settled = scene();
    settled.snow.enabled = false;
    settled.wind = 0.0;
    gpu.reset_world(0);
    for x in 160..200 {
        settled.world.set(x, 220, 2);
    }
    for y in 210..220 {
        settled.world.set(170, y, 2);
        settled.world.set(190, y, 2);
    }
    settled.world.set(180, 219, 21);
    for n in 1..=178 {
        while !gpu.environment_ready(&mut settled)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        if n == 71 {
            for x in 171..190 {
                settled.water_pours.push([x, 214, 0, 4096]);
            }
        }
        settled.step(&Default::default(), [0.0; 2], 1.0 / 60.0);
        gpu.advance_environment(&mut settled)?;
        if n == 70 {
            ensure!(
                settled.world.get(180, 219) == Some(21),
                "dry sleeping snow changed"
            );
        }
    }
    ensure!(
        settled.world.get(180, 219) == Some(0),
        "sleeping snow did not react to newly arrived GPU water"
    );
    println!(
        "GPU SNOW/NAVIGATION PASS: authoritative water patches, poisoned CPU mirrors, snow melt +256 units, shoreline guard, zero dry probes, sleeping snow recheck"
    );
    Ok(())
}
