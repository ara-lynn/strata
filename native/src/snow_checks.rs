use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fire::FireSource,
    physics::BodyKind,
    simulation::Simulation,
    snow::{Flake, SNOW},
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    let y = s.world.terrain.surface(1000);
    s.world.bootstrap(1000, y - 80);
    for cy in ((y - 240) / 128)..=((y + 160) / 128) {
        for cx in 6..10 {
            s.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| s.world.terrain.generate(cx, cy));
        }
    }
    s.camera = [800.0, y as f32 - 210.0];
    s.teleport(820.0, s.world.terrain.surface(820) as f32 - 19.0);
    s.camera = [800.0, y as f32 - 210.0];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    let tree = strata_native::vegetation::tree_raster_variant(
        1010,
        s.world.terrain.surface(1010),
        140,
        137,
        strata_native::vegetation::TreeShape::Forked,
        false,
    );
    let tree_id = s
        .physics
        .make_tree(tree, [1010.0, s.world.terrain.surface(1010) as f32], false)
        .unwrap();
    s.physics.spawn(
        BodyKind::Crate,
        920.0,
        s.world.terrain.surface(920) as f32 - 10.0,
    );
    s.physics.step(
        &s.world,
        &mut s.player,
        strata_native::physics::PhysicsStep {
            camera: s.camera,
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: 0,
            dt: 1.0 / 60.0,
        },
    );
    for tick in 1..=720 {
        s.tick = tick;
        s.snow.step(
            &mut s.world,
            &s.physics,
            s.camera,
            tick,
            12.0,
            &[],
            &mut s.water_pours,
        );
    }
    ensure!(!s.snow.flakes.is_empty(), "no falling snow in test area");
    ensure!(
        s.snow.caps.iter().any(|c| c.id == tree_id),
        "no snow on actual tree crown"
    );
    ensure!(
        !s.snow.caps.is_empty(),
        "snow does not accumulate on crowns/props"
    );
    ensure!(
        (810..1190).any(|x| s.world.get(x, s.world.terrain.surface(x) - 1) == Some(SNOW)),
        "no terrain blanket"
    );
    let snowy = capture::read_frame(&mut gpu, &mut s, [1100.0, y as f32 - 60.0])?;
    capture::write_ppm("/tmp/strata-snow.ppm", 800, 600, &snowy)?;
    let caps_before = s.snow.caps.iter().map(|c| c.units as usize).sum::<usize>();
    let point = s.snow.caps[0].last;
    s.snow.enabled = false;
    let flame = FireSource {
        position: [point[0], point[1], 12.0, 1.0],
        flow: [0.0; 4],
    };
    for tick in 721..=780 {
        s.snow.step(
            &mut s.world,
            &s.physics,
            s.camera,
            tick,
            0.0,
            &[flame],
            &mut s.water_pours,
        );
    }
    ensure!(
        s.snow.caps.iter().map(|c| c.units as usize).sum::<usize>() < caps_before,
        "fire does not melt caps"
    );
    ensure!(!s.water_pours.is_empty(), "no meltwater commands");
    let thaw = capture::read_frame(&mut gpu, &mut s, [point[0], point[1]])?;
    capture::write_ppm("/tmp/strata-snow-thaw.ppm", 800, 600, &thaw)?;
    // Snow uses world lighting, including darkness underground.
    s.snow.flakes.clear();
    s.snow.flakes.push(Flake {
        x: 840.0,
        y: s.camera[1] + 40.0,
        vx: 0.0,
        vy: 0.0,
        life: 10.0,
        seed: 1,
    });
    let day = capture::read_frame(&mut gpu, &mut s, [1100.0, y as f32 - 60.0])?;
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [1100.0, y as f32 - 60.0])?;
    let at = (80 * 800 + 80) * 3;
    let brightness = |f: &[u8]| f[at..at + 3].iter().map(|&v| v as u32).sum::<u32>();
    ensure!(
        brightness(&day) > brightness(&night) * 13 / 10,
        "snow pixel ignores lighting"
    );
    // Compare the same opaque snow texels at two camera positions, not two times.
    s.night = false;
    s.snow.flakes.clear();
    let patch_y = y - 5;
    for yy in patch_y..patch_y + 5 {
        for x in 850..950 {
            s.world.set(x, yy, SNOW);
        }
    }
    let cam = s.camera;
    let first = capture::read_frame(&mut gpu, &mut s, [1100.0, y as f32 - 60.0])?;
    s.camera[0] += 24.0;
    let shifted = capture::read_frame(&mut gpu, &mut s, [1100.0, y as f32 - 60.0])?;
    let mut shimmer = 0;
    for yy in patch_y..patch_y + 5 {
        for x in 850..950 {
            let a =
                (((yy as f32 - cam[1]) as usize * 2) * 800 + (x as f32 - cam[0]) as usize * 2) * 3;
            let b = (((yy as f32 - s.camera[1]) as usize * 2) * 800
                + (x as f32 - s.camera[0]) as usize * 2)
                * 3;
            shimmer += usize::from(first[a..a + 3] != shifted[b..b + 3]);
        }
    }
    ensure!(
        shimmer > 2,
        "snow crystals do not respond to camera motion: {shimmer}"
    );
    capture::write_ppm("/tmp/strata-snow-crystals.ppm", 800, 600, &shifted)?;
    println!(
        "GPU SNOW PASS: material 21 · local snowfall · terrain blanket · adhesive tree/prop caps · melting to water · lighting · view-dependent crystals"
    );
    Ok(())
}
