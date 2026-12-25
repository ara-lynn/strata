//! Actual GPU sprites, pulsed emission, local light and foreground occlusion.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fracture::Raster,
    insects::{Insects, Kind},
    outcrops::RockPlane,
    physics::Physics,
    simulation::Simulation,
};
fn delta(a: &[u8], b: &[u8], r: [usize; 4]) -> [u64; 3] {
    let mut sum = [0; 3];
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let i = (y * 2 * 800 + x * 2) * 3;
            for c in 0..3 {
                sum[c] += a[i + c].saturating_sub(b[i + c]) as u64;
            }
        }
    }
    sum
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.world.chunks.clear();
    s.camera = [0.0, 1024.0];
    s.free_camera = false;
    s.weather.enabled = false;
    s.night = true;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 8..12 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(2);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let base = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    s.insects.spawn(Kind::Fly, [140.0, 1150.0]);
    s.insects.spawn(Kind::Firefly, [180.0, 1150.0]);
    let state = serde_json::to_value(&s.insects)?;
    gpu.disable_bloom = true;
    let off = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    gpu.disable_bloom = false;
    let on = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    ensure!(
        serde_json::to_value(&s.insects)? == state,
        "renderer advanced insect state"
    );
    let fly_changed = (124..129)
        .flat_map(|y| (138..143).map(move |x| (y * 2 * 800 + x * 2) * 3))
        .filter(|&i| on[i..i + 3] != base[i..i + 3])
        .count();
    ensure!(fly_changed == 2, "fly sprite missing: {fly_changed}");
    let halo = delta(&on, &off, [171, 118, 190, 137]);
    ensure!(
        halo[1] > 25 && halo[1] > halo[2],
        "firefly yellow-green glow missing: {halo:?}"
    );
    let light = delta(&off, &base, [165, 116, 176, 136]);
    ensure!(
        light[1] > 20,
        "firefly does not illuminate background: {light:?}"
    );
    capture::write_ppm("/tmp/strata-insects-night.ppm", 800, 600, &on)?;
    let glow = s.insects.entities[1].glow;
    s.insects.entities[1].glow.intensity = 0.0;
    gpu.disable_bloom = true;
    let zero_off = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    gpu.disable_bloom = false;
    let zero_on = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    ensure!(zero_on == zero_off, "zero insect glow still emits halo");
    s.insects.entities[1].glow = glow;
    s.insects.entities[0].age = 1.0 / 24.0;
    let wings = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    ensure!(
        (124..129)
            .flat_map(|y| (138..143).map(move |x| (y * 2 * 800 + x * 2) * 3))
            .any(|i| on[i..i + 3] != wings[i..i + 3]),
        "wings do not animate"
    );
    s.physics
        .make_outcrop(
            Raster {
                width: 40,
                height: 44,
                origin: [160, 1128],
                cells: vec![2; 1760],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    gpu.disable_bloom = true;
    let covered_off = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    gpu.disable_bloom = false;
    let covered_on = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    ensure!(
        covered_on == covered_off,
        "firefly halo leaks through foreground"
    );
    gpu.reset_world(0);
    s.physics = Physics::new(20.0, 20.0);
    s.insects = Insects::default();
    s.insects.spawn(Kind::Firefly, [2000.0, 2000.0]);
    let remote = capture::read_frame(&mut gpu, &mut s, [300.0, 1150.0])?;
    ensure!(remote == base, "offscreen insect changes frame/light");
    println!(
        "GPU INSECTS PASS: fly sprite ({fly_changed} pixels) · animated wings · firefly halo {halo:?} · local light · render is read-only · foreground occlusion · offscreen culling"
    );
    Ok(())
}

pub fn combustion() -> Result<()> {
    use strata_native::{fire::FireSource, world::World};
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.world.chunks.clear();
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let fly = s.insects.spawn(Kind::Fly, [150.0, 130.0]).unwrap();
    let firefly = s.insects.spawn(Kind::Firefly, [180.0, 130.0]).unwrap();
    gpu.synchronize_environment(&mut s)?;
    let wait = |gpu: &mut Renderer, s: &mut Simulation| -> Result<()> {
        while !gpu.environment_ready(s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        Ok(())
    };
    let mut ignition = 0;
    for tick in 1..=30 {
        s.tick = tick;
        wait(&mut gpu, &mut s)?;
        s.fire.sources.clear();
        s.insects.conditions(
            &s.world,
            &s.physics,
            &s.weather,
            &mut s.fire,
            s.camera,
            0.0,
            tick,
            1.0 / 60.0,
        );
        if s.insects.entities.iter().all(|e| e.burning > 0.0) {
            ignition = tick;
            break;
        }
        // Insert heat only AFTER the CPU condition step. Ignition must therefore
        // come from authoritative GPU heat probes, not CPU source proximity.
        for x in [150.0, 180.0] {
            s.fire.sources.push(FireSource {
                position: [x, 130.0, 6.0, 1.4],
                flow: [0.0; 4],
            });
        }
        gpu.advance_environment(&mut s)?;
    }
    ensure!(ignition > 0, "GPU fire never ignited insects");
    let burning = capture::read_frame(&mut gpu, &mut s, [300.0, 100.0])?;
    let i = (130 * 2 * 800 + 150 * 2) * 3;
    ensure!(burning[i] > burning[i + 1], "burning fly is not orange");
    capture::write_ppm("/tmp/strata-insects-burning.ppm", 800, 600, &burning)?;
    for x in 145..=155 {
        s.world.set(x, 133, 2);
    }
    for y in 118..133 {
        s.world.set(145, y, 2);
        s.world.set(155, y, 2);
    }
    s.water_pours.push([150, 128, 4, 4096]);
    let mut quenched = false;
    let mut ash = 0;
    for tick in ignition + 1..=ignition + 90 {
        s.tick = tick;
        wait(&mut gpu, &mut s)?;
        s.fire.sources.clear();
        s.insects.conditions(
            &s.world,
            &s.physics,
            &s.weather,
            &mut s.fire,
            s.camera,
            0.0,
            tick,
            1.0 / 60.0,
        );
        ash += s.insects.ashes.len();
        quenched |= s
            .insects
            .entities
            .iter()
            .any(|e| e.id == fly && e.burning == 0.0);
        gpu.advance_environment(&mut s)?;
    }
    ensure!(quenched, "authoritative GPU water failed to extinguish fly");
    ensure!(
        s.insects.entities.iter().any(|e| e.id == fly)
            && !s.insects.entities.iter().any(|e| e.id == firefly),
        "wrong combustion lifecycle"
    );
    ensure!(ash == 1, "insect created excessive ash: {ash}");
    let (key, index) = World::location(150, 130);
    ensure!(
        s.world.chunks[&key].water_on_gpu && s.world.chunks[&key].water[index] == 0.0,
        "test accidentally used CPU water"
    );
    println!(
        "GPU INSECT FIRE PASS: ignition from GPU-only heat at tick {ignition} · orange burning sprite · water extinguishes with dry CPU mirror · one ash residue"
    );
    Ok(())
}
