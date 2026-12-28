//! Actual GPU surface-wave propagation, water-entry gating and volume checks.
use crate::{capture, renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use rapier2d::prelude::*;
use strata_native::{
    physics::{BodyKind, PX, Physics},
    simulation::Simulation,
    terrain::AREA,
    world::World,
};
const FIELD: usize = AREA * 64;
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(160.0, 80.0);
    s.teleport(160.0, 80.0);
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.night = false;
    s.weather.enabled = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 32..=368 {
        s.world.set(x, 210, 2);
    }
    for y in 100..210 {
        for x in [32, 240, 368] {
            s.world.set(x, y, 2);
        }
    }
    for y in 130..210 {
        for x in 33..368 {
            if x == 240 {
                continue;
            }
            let (key, i) = World::location(x, y);
            s.world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
        }
    }
    s
}
fn advance(gpu: &mut Renderer, s: &mut Simulation, frames: u64) -> Result<()> {
    for _ in 0..frames {
        s.tick += 1;
        gpu.prepare_with_environment(s, [300.0, 100.0], 0.0)?;
    }
    Ok(())
}
fn waves(gpu: &Renderer) -> Result<Vec<f32>> {
    let raw = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 5 * 4) as u64,
    )?;
    let out: Vec<_> = raw[FIELD * 3 * 4..FIELD * 4 * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    ensure!(
        out.iter().all(|h| h.is_finite() && h.abs() <= 10.001),
        "unstable surface-wave state"
    );
    Ok(out)
}
fn at(field: &[f32], x: i32, y: i32) -> f32 {
    let (key, i) = World::location(x, y);
    let slot = (key.1.rem_euclid(8) * 8 + key.0.rem_euclid(8)) as usize;
    field[slot * AREA + i]
}
fn peak(field: &[f32], left: i32, right: i32) -> f32 {
    (left..right)
        .flat_map(|x| (118..142).map(move |y| (x, y)))
        .map(|(x, y)| at(field, x, y).abs())
        .fold(0.0, f32::max)
}
fn total(s: &Simulation) -> u64 {
    s.world
        .chunks
        .values()
        .flat_map(|c| &c.water)
        .map(|&v| (v * UNIT as f32).round() as u64)
        .sum()
}
fn spray(gpu: &Renderer) -> Result<Vec<[f32; 4]>> {
    let bytes = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.hydro,
        ((crate::water::SPLASH_BASE + crate::water::SPLASH_COUNT * 2) * 16) as u64,
    )?;
    Ok(bytes[crate::water::SPLASH_BASE * 16..]
        .as_chunks::<32>()
        .0
        .iter()
        .map(|chunk| {
            std::array::from_fn(|i| f32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap()))
        })
        .filter(|s: &[f32; 4]| s[2] > 0.0)
        .collect())
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.reset_world(0);
    let mut stencil_scene = scene();
    advance(&mut gpu, &mut stencil_scene, 3)?;
    let samples = [0.03f32, -0.1, 0.4, 0.2, -0.06];
    for (n, value) in samples.into_iter().enumerate() {
        let (key, i) = World::location(158 + n as i32, 130);
        let slot = (key.1.rem_euclid(8) * 8 + key.0.rem_euclid(8)) as usize;
        gpu.queue.write_buffer(
            &gpu.environment.water.buffer,
            ((FIELD * 3 + slot * AREA + i) * 4) as u64,
            &value.to_le_bytes(),
        );
    }
    advance(&mut gpu, &mut stencil_scene, 1)?;
    let lap = samples[1] - 2.0 * samples[2] + samples[3];
    let fourth = samples[0] - 4.0 * samples[1] + 6.0 * samples[2] - 4.0 * samples[3] + samples[4];
    let expected = samples[2] + (1764.0 * lap - 120.0 * fourth - 3.0 * samples[2]) / 3600.0 * 0.965;
    let actual = at(&waves(&gpu)?, 160, 130);
    ensure!(
        (actual - expected).abs() < 0.00001,
        "surface dispersion stencil differs: {actual}, expected {expected}"
    );
    println!("PASS capillary stencil: GPU={actual:.6}, expected={expected:.6}");
    for object in [false, true] {
        gpu.reset_world(0);
        let mut s = scene();
        let initial = total(&s);
        advance(&mut gpu, &mut s, 3)?;
        ensure!(
            peak(&waves(&gpu)?, 33, 368) < 0.0001,
            "calm water generated waves"
        );
        if object {
            s.free_camera = true;
            let id = s.physics.spawn(BodyKind::Crate, 160.0, 123.0).unwrap();
            let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
            s.physics.scene.bodies[p.handle].set_linvel(Vector::new(0.0, 240.0 / PX), true);
        } else {
            s.player.y = 112.0;
            s.player.vy = 240.0;
        }
        advance(&mut gpu, &mut s, 1)?;
        let impact = waves(&gpu)?;
        let initial_peak = peak(&impact, 140, 180);
        ensure!(
            initial_peak > if object { 5.0 } else { 0.1 },
            "no wave from water entry: object={object}, peak={initial_peak}"
        );
        ensure!(
            peak(&impact, 60, 90) < 0.001,
            "wave appeared far from impact instantly"
        );
        if object {
            let crest = (140..184)
                .map(|x| at(&impact, x, 130))
                .fold(0.0f32, f32::min);
            ensure!(crest < -5.0, "impact has no raised shoulder: {crest}");
            gpu.debug_water_coverage = true;
            let geometry = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
            gpu.debug_water_coverage = false;
            let raised = (138..184).filter(|&x| !(151..169).contains(&x)).any(|x| {
                let i = (124 * 2 * 800 + x * 2) * 3;
                geometry[i] > 120
            });
            ensure!(
                raised,
                "wave field does not visibly lift water at least 6 pixels"
            );
        }
        let impact_image = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
        capture::write_ppm(
            if object {
                "/tmp/strata-object-water-impact.ppm"
            } else {
                "/tmp/strata-player-water-impact.ppm"
            },
            800,
            600,
            &impact_image,
        )?;
        s.player.vy = 0.0;
        for p in &s.physics.props {
            s.physics.scene.bodies[p.handle].set_linvel(Vector::ZERO, true);
        }
        let born = spray(&gpu)?;
        ensure!(
            born.len() >= 10,
            "water entry produced no spray: {}",
            born.len()
        );
        advance(&mut gpu, &mut s, 8)?;
        let flying = spray(&gpu)?;
        ensure!(
            flying.iter().any(|drop| drop[1] < 122.0),
            "spray failed to rise above water"
        );
        let splash_image = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
        capture::write_ppm(
            if object {
                "/tmp/strata-object-water-splash.ppm"
            } else {
                "/tmp/strata-player-water-splash.ppm"
            },
            800,
            600,
            &splash_image,
        )?;
        ensure!(spray(&gpu)? == flying, "paused presentation advanced spray");
        advance(&mut gpu, &mut s, 62)?;
        let spread = waves(&gpu)?;
        let distant = peak(&spread, 60, 90).max(peak(&spread, 230, 239));
        ensure!(
            distant > 0.005,
            "wave did not propagate from entry point: {distant}"
        );
        ensure!(
            peak(&spread, 245, 365) < 0.0001,
            "waves crossed a solid wall"
        );
        let image = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
        capture::write_ppm(
            if object {
                "/tmp/strata-object-water-wave.ppm"
            } else {
                "/tmp/strata-player-water-wave.ppm"
            },
            800,
            600,
            &image,
        )?;
        advance(&mut gpu, &mut s, 50)?;
        let two_second_peak = peak(&waves(&gpu)?, 33, 239);
        ensure!(
            two_second_peak < initial_peak * 0.2,
            "impact wave persists after two seconds: {two_second_peak}/{initial_peak}"
        );
        println!("PASS two-second decay: object={object}, peak={two_second_peak:.4}px");
        advance(&mut gpu, &mut s, 350)?;
        let settled = waves(&gpu)?;
        ensure!(spray(&gpu)?.is_empty(), "impact spray failed to expire");
        ensure!(
            peak(&settled, 33, 239) < initial_peak * 0.15,
            "surface waves failed to decay"
        );
        // Fast motion already below the waterline must not start another ring.
        if object {
            let prop = &s.physics.props[0];
            s.physics.scene.bodies[prop.handle]
                .set_translation(Vector::new(160.0 / PX, 170.0 / PX), true);
            s.physics.scene.bodies[prop.handle].set_linvel(Vector::new(0.0, 240.0 / PX), true);
        } else {
            s.player.y = 150.0;
            s.player.vy = 240.0;
        }
        advance(&mut gpu, &mut s, 2)?;
        ensure!(
            peak(&waves(&gpu)?, 33, 239) < initial_peak * 0.2,
            "submerged motion restarted a surface impact"
        );
        gpu.environment
            .water
            .flush(&gpu.device, &gpu.queue, &mut s.world)?;
        ensure!(
            total(&s) == initial,
            "surface waves changed integer water volume"
        );
        ensure!(spray(&gpu)?.is_empty(), "submerged motion restarted spray");
        println!(
            "PASS water entry: object={object}, initial={initial_peak:.3}px, distant={distant:.3}px · {} spray drops · ballistic rise · pause · walls · damping · exact volume",
            born.len()
        );
    }
    for (name, y, velocity, warm_velocity) in [
        ("jump at surface", 115.0, -80.0, 0.0),
        ("head leaves water", 129.0, -120.0, -120.0),
        ("feet leave water", 110.0, -120.0, -120.0),
        ("deep underwater", 150.0, -120.0, 0.0),
    ] {
        gpu.reset_world(0);
        let mut s = scene();
        s.player.vy = warm_velocity;
        advance(&mut gpu, &mut s, 3)?;
        s.player.y = y;
        s.player.vy = velocity;
        advance(&mut gpu, &mut s, 1)?;
        let field = waves(&gpu)?;
        let amplitude = peak(&field, 140, 180);
        if name == "deep underwater" {
            ensure!(
                amplitude < 0.0001,
                "underwater jump created a surface splash before reaching it"
            );
        } else {
            ensure!(
                amplitude > 0.2 && at(&field, 160, 130) < -0.1,
                "upward movement produced no crest: {name}, {amplitude}"
            );
        }
        if name == "jump at surface" {
            let image = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
            capture::write_ppm("/tmp/strata-water-jump.ppm", 800, 600, &image)?;
            advance(&mut gpu, &mut s, 300)?;
            ensure!(
                peak(&waves(&gpu)?, 33, 239) < amplitude * 0.4,
                "held water jump repeatedly emitted impulses"
            );
        }
        println!("PASS water jump: {name}, crest={amplitude:.3}px");
    }
    println!(
        "GPU SURFACE WAVES PASS: player/prop impacts · water jumps and exits · outward propagation · wall blocking · decay · mass conservation"
    );
    Ok(())
}
