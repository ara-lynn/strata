//! Verify baked far objects, actual GPU parallax and isolation from gameplay.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use strata_native::{
    editor::{Asset, ObjectSpec},
    far_plan::{FarObject, FarPlan},
    fire::FireSystem,
    physics::Physics,
    simulation::Simulation,
};
fn warm(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        gpu.prepare_with_environment(s, [350.0, 250.0], 0.0)?;
        let center = s.camera.map(|v| (v * 0.78).floor() as i32 / 128);
        if (center[1]..=center[1] + 2).all(|y| {
            (center[0]..=center[0] + 3).all(|x| {
                let slot = (y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize;
                gpu.far_layer.tags[slot] == [x, y, 1, 0]
            })
        }) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    anyhow::bail!("far object bake timed out")
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(350.0, 250.0);
    s.teleport(350.0, 250.0);
    s.camera = [0.0; 2];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..5 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let spec = ObjectSpec {
        asset: Asset::Tree,
        width: 110,
        height: 170,
        seed: 42,
        ..Default::default()
    };
    let r = spec.raster([230, 220]).unwrap();
    let mut sample = None;
    for y in 4..r.height - 4 {
        for x in 4..r.width - 4 {
            if (-2..=2).all(|dy| {
                (-2..=2).all(|dx| {
                    r.cells[((y as i32 + dy) as usize) * r.width + (x as i32 + dx) as usize] != 0
                })
            }) {
                sample = Some([r.origin[0] + x as i32, r.origin[1] + y as i32]);
                break;
            }
        }
        if sample.is_some() {
            break;
        }
    }
    let q = sample.unwrap();
    s.map_metadata.far_plan = FarPlan {
        ground: Some(strata_native::far_plan::FarGround {
            points: vec![[0, 219], [1000, 219]],
        }),
        generated: true,
        revision: 7,
        objects: vec![FarObject {
            position: [230, 220],
            spec,
        }],
    };
    let count = s.physics.props.len();
    warm(&mut gpu, &mut s)?;
    let a = capture::read_frame(&mut gpu, &mut s, [350.0, 250.0])?;
    let rgb = |frame: &[u8], x: i32, y: i32| -> [u8; 3] {
        let i = (y as usize * 2 * 800 + x as usize * 2) * 3;
        frame[i..i + 3].try_into().unwrap()
    };
    let first = rgb(&a, q[0], q[1]);
    ensure!(
        first[2] > first[0],
        "far object is not blue-tinted: {first:?}"
    );
    s.camera[0] = 100.0;
    warm(&mut gpu, &mut s)?;
    let b = capture::read_frame(&mut gpu, &mut s, [350.0, 250.0])?;
    ensure!(
        first == rgb(&b, q[0] - 78, q[1]),
        "far object did not move by parallax displacement"
    );
    ensure!(
        s.physics.props.len() == count,
        "far object created a physics body"
    );
    ensure!(
        FireSystem::target(&s.physics, &s.world, q[0] as f32, q[1] as f32, None).is_none(),
        "far object is targetable"
    );
    s.camera = [0.0; 2];
    s.map_metadata.far_plan.objects.clear();
    s.map_metadata.far_plan.revision += 1;
    warm(&mut gpu, &mut s)?;
    let empty = capture::read_frame(&mut gpu, &mut s, [350.0, 250.0])?;
    ensure!(
        first != rgb(&empty, q[0], q[1]),
        "far object was not rendered above the general background"
    );
    capture::write_ppm("/tmp/strata-far-plane.ppm", 800, 600, &a)?;
    gpu.reset_world(0);
    let mut demo = Simulation::new(137);
    demo.camera = [70.0, 1010.0];
    demo.night = false;
    demo.free_camera = true;
    demo.weather.enabled = false;
    for cy in 7..12 {
        for cx in 0..7 {
            demo.world
                .chunks
                .insert((cx, cy), demo.world.terrain.generate(cx, cy));
        }
    }
    for _ in 0..12 {
        demo.forest
            .populate(&demo.world, &mut demo.physics, demo.camera);
    }
    warm(&mut gpu, &mut demo)?;
    let forest = capture::read_frame(&mut gpu, &mut demo, [400.0, 1150.0])?;
    capture::write_ppm("/tmp/strata-far-forest.ppm", 800, 600, &forest)?;
    println!(
        "GPU FAR PLAN PASS: detailed tinted objects · 0.78 parallax · independent baked atlas · no bodies or targeting · editable plan metadata"
    );
    Ok(())
}
