//! Real shader comparison: only the underwater backdrop may be refracted.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fracture::Raster,
    outcrops::RockPlane,
    physics::{BodyKind, Physics},
    simulation::Simulation,
    world::World,
};
fn differences(a: &[u8], b: &[u8], r: [usize; 4]) -> usize {
    (r[1]..r[3])
        .flat_map(|y| (r[0]..r[2]).map(move |x| (y * 2 * 800 + x * 2) * 3))
        .filter(|&i| a[i..i + 3] != b[i..i + 3])
        .count()
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(160.0, 155.0);
    s.teleport(160.0, 155.0);
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            for y in 0..128 {
                for x in 0..128 {
                    c.background[y * 128 + x] =
                        [1, 2, 6][((cx * 128 + x as i32) / 5 + (cy * 128 + y as i32) / 17)
                            .rem_euclid(3) as usize];
                }
            }
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 40..350 {
        s.world.set(x, 220, 2);
    }
    for y in 120..220 {
        s.world.set(40, y, 2);
        s.world.set(349, y, 2);
    }
    for y in 130..220 {
        for x in 41..349 {
            let (k, i) = World::location(x, y);
            s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        }
    }
    for y in 160..201 {
        for x in 180..191 {
            s.world.set(x, y, 2);
        }
    }
    s.physics.spawn(BodyKind::Crate, 220.0, 180.0).unwrap();
    for (plane, origin) in [
        (RockPlane::Background, [125, 145]),
        (RockPlane::Foreground, [260, 170]),
    ] {
        s.physics
            .make_outcrop(
                Raster {
                    width: 24,
                    height: 40,
                    origin,
                    cells: vec![2; 960],
                    colors: Vec::new(),
                    trunk: Vec::new(),
                },
                plane,
                true,
            )
            .unwrap();
    }
    gpu.disable_water_refraction = true;
    let off = capture::read_frame(&mut gpu, &mut s, [330.0, 95.0])?;
    gpu.disable_water_refraction = false;
    let on = capture::read_frame(&mut gpu, &mut s, [330.0, 95.0])?;
    let changed = differences(&on, &off, [55, 145, 115, 205]);
    ensure!(
        changed > 200,
        "underwater background was not refracted: {changed}"
    );
    for (name, region) in [
        ("dry background", [55, 60, 340, 115]),
        ("terrain", [181, 161, 190, 200]),
        ("actor-plane crate", [216, 176, 224, 184]),
        ("foreground", [263, 174, 280, 205]),
        ("player torso", [159, 164, 162, 168]),
        ("HUD", [0, 0, 100, 25]),
    ] {
        let n = differences(&on, &off, region);
        ensure!(n == 0, "refraction moved {name}: {n} pixels");
    }
    ensure!(
        differences(&on, &off, [120, 145, 155, 200]) > 30,
        "rear object was not refracted"
    );
    let later = capture::read_frame_at(&mut gpu, &mut s, [330.0, 95.0], 2.0)?;
    ensure!(
        differences(&on, &later, [55, 145, 115, 205]) > 100,
        "refraction is static"
    );
    let momentum = vec![100.0f32.to_bits(); strata_native::terrain::AREA];
    for (&(cx, cy), _) in s.world.chunks.iter() {
        let slot = (cy.rem_euclid(8) * 8 + cx.rem_euclid(8)) as u64;
        gpu.queue.write_buffer(
            &gpu.environment.water.buffer,
            (1048576 + slot * 16384) * 4,
            bytemuck::cast_slice(&momentum),
        );
    }
    let flowing = capture::read_frame(&mut gpu, &mut s, [330.0, 95.0])?;
    let moving_changed = differences(&flowing, &off, [55, 145, 115, 205]);
    ensure!(
        moving_changed > changed,
        "moving water does not amplify refraction: {changed} -> {moving_changed}"
    );
    capture::write_ppm("/tmp/strata-water-refraction-flow.ppm", 800, 600, &flowing)?;
    gpu.debug_water_coverage = true;
    gpu.disable_water_refraction = true;
    let coverage_off = capture::read_frame(&mut gpu, &mut s, [330.0, 95.0])?;
    gpu.disable_water_refraction = false;
    let coverage_on = capture::read_frame(&mut gpu, &mut s, [330.0, 95.0])?;
    ensure!(
        coverage_on == coverage_off,
        "refraction changed water coverage"
    );
    gpu.debug_water_coverage = false;
    capture::write_ppm("/tmp/strata-water-refraction-off.ppm", 800, 600, &off)?;
    capture::write_ppm("/tmp/strata-water-refraction-on.ppm", 800, 600, &on)?;
    println!(
        "GPU WATER REFRACTION PASS: {changed} calm / {moving_changed} flowing underwater pixels · animated backdrop/rear object · dry scene/terrain/player/props/foreground/HUD exact · water coverage exact"
    );
    Ok(())
}
