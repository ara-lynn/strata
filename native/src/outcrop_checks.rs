//! Offscreen previews of the same rock masks used by physics and destruction.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    outcrops::{RockForm, RockPlane, rock_raster},
    physics::{BodyKind, Physics},
    simulation::Simulation,
};
pub fn run() -> Result<()> {
    let (w, h) = (1600usize, 900usize);
    let mut rgb = vec![0u8; w * h * 3];
    for p in rgb.as_chunks_mut::<3>().0 {
        p.copy_from_slice(&[36, 49, 50]);
    }
    for (i, (width, height, form)) in [
        (52, 42, RockForm::Boulder),
        (100, 50, RockForm::Boulder),
        (70, 95, RockForm::Boulder),
        (130, 42, RockForm::Boulder),
        (95, 78, RockForm::Boulder),
        (80, 75, RockForm::Boulder),
        (110, 65, RockForm::Boulder),
        (95, 90, RockForm::Boulder),
        (160, 105, RockForm::Cliff),
        (140, 120, RockForm::Cliff),
        (175, 95, RockForm::Cliff),
        (160, 115, RockForm::Cliff),
    ]
    .into_iter()
    .enumerate()
    {
        let r = rock_raster([0, 0], width, height, 137 + i as u32 * 7919, form);
        let ox = (i % 4) * 400 + 200 - r.width;
        let oy = (i / 4) * 300 + 280 - r.height * 2;
        for y in 0..r.height {
            for x in 0..r.width {
                let i = y * r.width + x;
                if r.cells[i] == 0 {
                    continue;
                }
                let c = r.colors[i];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let at = ((oy + y * 2 + dy) * w + ox + x * 2 + dx) * 3;
                        rgb[at..at + 3].copy_from_slice(&[
                            (c >> 16) as u8,
                            (c >> 8) as u8,
                            c as u8,
                        ]);
                    }
                }
            }
        }
    }
    capture::write_ppm("/tmp/strata-rock-gallery.ppm", w as u32, h as u32, &rgb)?;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(145.0, 1221.0);
    s.teleport(145.0, 1221.0);
    s.camera = [0.0, 1024.0];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    for cy in 8..11 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 1280..1324 {
        for x in 0..512 {
            s.world.set(x, y, 10);
        }
    }
    for (x, w, h, form, plane) in [
        (60, 70, 65, RockForm::Boulder, RockPlane::Background),
        (205, 130, 100, RockForm::Cliff, RockPlane::Actor),
        (335, 65, 95, RockForm::Boulder, RockPlane::Foreground),
    ] {
        s.physics
            .make_outcrop(
                rock_raster([x, 1282], w, h, 137 + x as u32, form),
                plane,
                true,
            )
            .unwrap();
    }
    let before = capture::read_frame(&mut gpu, &mut s, [205.0, 1250.0])?;
    capture::write_ppm("/tmp/strata-rock-world.ppm", 800, 600, &before)?;
    let foreground = s.physics.props.iter().find(|p| p.foreground).unwrap().id;
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == foreground)
        .unwrap()
        .foreground = false;
    let darker = capture::read_frame(&mut gpu, &mut s, [205.0, 1250.0])?;
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == foreground)
        .unwrap()
        .passable = false;
    let middle = capture::read_frame(&mut gpu, &mut s, [205.0, 1250.0])?;
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == foreground)
        .unwrap()
        .passable = true;
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == foreground)
        .unwrap()
        .foreground = true;
    let mut dimmed = 0;
    let mut foreground_dimmed = 0;
    let mut front_darker_than_rear = 0;
    for y in 175..250 {
        for x in 310..360 {
            let at = (y * 2 * 800 + x * 2) * 3;
            let front: usize = before[at..at + 3].iter().map(|&c| c as usize).sum();
            let rear: usize = darker[at..at + 3].iter().map(|&c| c as usize).sum();
            let actor: usize = middle[at..at + 3].iter().map(|&c| c as usize).sum();
            if rear + 10 < actor {
                dimmed += 1;
            }
            if front + 10 < actor {
                foreground_dimmed += 1;
            }
            if front + 10 < rear {
                front_darker_than_rear += 1;
            }
        }
    }
    ensure!(
        dimmed > 300,
        "background rocks are not visibly darker than actor-plane rocks"
    );
    ensure!(
        foreground_dimmed > 300,
        "foreground objects are not visibly darker than actor-plane objects"
    );
    ensure!(
        front_darker_than_rear > 300,
        "foreground objects must be visibly darker than background objects"
    );
    let mass = s.physics.mineral_units();
    let id = s
        .physics
        .props
        .iter()
        .find(|p| p.kind == BodyKind::Outcrop && !p.passable)
        .unwrap()
        .id;
    // Terrain occlusion must not mistake the body's own dynamic mask for ground.
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .kind = BodyKind::TerrainChunk;
    let unclipped = capture::read_frame(&mut gpu, &mut s, [205.0, 1250.0])?;
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .kind = BodyKind::Outcrop;
    for y in 0..300 {
        for x in 0..400 {
            if s.world.get(x as i32, y as i32 + 1024) == Some(0) {
                let at = (y * 2 * 800 + x * 2) * 3;
                ensure!(
                    before[at..at + 3] == unclipped[at..at + 3],
                    "rock's own collision mask hid its texture"
                );
            }
        }
    }
    let chips = s.physics.damage_outcrop(id, 185.0, 1238.0, 17.0);
    ensure!(
        chips.is_empty()
            && s.physics
                .props
                .iter()
                .any(|p| p.kind == BodyKind::StoneFragment),
        "first impact must detach stone chunks"
    );
    ensure!(
        s.physics.mineral_units() + chips.len() == mass,
        "rock damage lost mass"
    );
    for tick in 0..36 {
        s.physics.step(
            &s.world,
            &mut s.player,
            strata_native::physics::PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    let after = capture::read_frame(&mut gpu, &mut s, [205.0, 1250.0])?;
    ensure!(
        before.iter().zip(&after).filter(|(a, b)| a != b).count() > 500,
        "rock crater invisible"
    );
    capture::write_ppm("/tmp/strata-rock-damaged.ppm", 800, 600, &after)?;
    cached_color(&mut gpu, &mut s)?;
    let mut natural = Simulation::new(137);
    natural.camera = [120.0, 1024.0];
    natural.free_camera = true;
    natural.night = false;
    for cy in 8..12 {
        for cx in 0..7 {
            natural
                .world
                .chunks
                .insert((cx, cy), natural.world.terrain.generate(cx, cy));
        }
    }
    natural
        .scenery
        .step(&mut natural.world, &mut natural.physics, natural.camera);
    let frame = capture::read_frame(&mut gpu, &mut natural, [300.0, 1200.0])?;
    capture::write_ppm("/tmp/strata-rock-landscape.ppm", 800, 600, &frame)?;
    println!(
        "GPU ROCKS PASS: faceted boulders and climbable outcrops · three depth planes · local destruction · exact mass"
    );
    Ok(())
}

fn cached_color(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    use strata_native::fracture::{Raster, Voxel};
    let mut r = Raster::from_full_voxels(
        &(1150..1158)
            .flat_map(|y| (10..22).map(move |x| Voxel { x, y, mat: 2 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = vec![0xe628b4; r.cells.len()];
    let id = s.physics.spawn_raster(r).unwrap();
    let index = s.physics.props.iter().position(|p| p.id == id).unwrap();
    s.physics.props.swap(0, index);
    let p = &mut s.physics.props[0];
    p.kind = BodyKind::StoneFragment;
    s.physics.scene.bodies[p.handle].sleep();
    s.physics.compact_rocks(&mut s.world, 0, false);
    ensure!(
        s.world.color(16, 1154) == 0xe628b4,
        "stored chunk lost its exact source color"
    );
    let frame = capture::read_frame(gpu, s, [205.0, 1250.0])?;
    let at = ((1154 - 1024) * 2 * 800 + 16 * 2) * 3;
    ensure!(
        frame[at] as u32 > frame[at + 1] as u32 * 2
            && frame[at + 2] as u32 > frame[at + 1] as u32 * 2,
        "stored rock texture was replaced by terrain shading"
    );
    s.physics
        .wake_rocks(&mut s.world, [16.0, 1154.0], 2.0, true);
    ensure!(
        s.world.get(16, 1154) == Some(0),
        "reactivation left duplicate material in the terrain"
    );
    Ok(())
}
