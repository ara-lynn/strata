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
    ensure!(fly_changed >= 2, "fly sprite missing: {fly_changed}");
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
