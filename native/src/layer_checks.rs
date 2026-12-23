//! Check occlusion against independent reference frames, not insertion order.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, Physics},
    simulation::Simulation,
};
fn tree(s: &mut Simulation, foreground: bool) {
    let mut r = Raster::from_full_voxels(
        &(90..135)
            .flat_map(|y| (188..212).map(move |x| Voxel { x, y, mat: 8 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = vec![0xff4020; r.cells.len()];
    r.trunk = vec![1; r.cells.len()];
    s.physics.make_tree(r, [200.0, 135.0], foreground).unwrap();
}
fn prop(s: &mut Simulation, kind: BodyKind) {
    let id = s.physics.spawn(kind, 200.0, 110.0).unwrap();
    // Legacy depth flags must never move a box/stone onto the foreground plane.
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .foreground = true;
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.teleport(200.0, 100.0);
    s.camera = [0.0, 0.0];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    s.player.grounded = true;
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    let aim = [350.0, 109.0];
    let mut checked = 0;
    for kind in [BodyKind::Crate, BodyKind::Rock] {
        s.physics = Physics::new(200.0, 100.0);
        prop(&mut s, kind);
        let actor_plane = capture::read_frame(&mut gpu, &mut s, aim)?;
        s.physics = Physics::new(200.0, 100.0);
        tree(&mut s, true);
        let foreground = capture::read_frame(&mut gpu, &mut s, aim)?;
        for front in [false, true] {
            for tree_first in [false, true] {
                s.physics = Physics::new(200.0, 100.0);
                if tree_first {
                    tree(&mut s, front);
                    prop(&mut s, kind);
                } else {
                    prop(&mut s, kind);
                    tree(&mut s, front);
                }
                let frame = capture::read_frame(&mut gpu, &mut s, aim)?;
                let expected = if front { &foreground } else { &actor_plane };
                for y in 103..117 {
                    for x in 193..207 {
                        // Avoid shape edges; all selected samples lie inside both objects.
                        if kind == BodyKind::Rock
                            && (x as f32 + 0.5 - 200.0).hypot(y as f32 + 0.5 - 110.0) > 6.0
                        {
                            continue;
                        }
                        let i = (y * 2 * 800 + x * 2) * 3;
                        ensure!(
                            frame[i..i + 3] == expected[i..i + 3],
                            "{kind:?}, front={front}, tree_first={tree_first}: wrong plane at {x},{y}"
                        );
                        checked += 1;
                    }
                }
                if kind == BodyKind::Crate && tree_first {
                    capture::write_ppm(
                        if front {
                            "/tmp/strata-layer-front.ppm"
                        } else {
                            "/tmp/strata-layer-back.ppm"
                        },
                        800,
                        600,
                        &frame,
                    )?;
                }
            }
        }
    }
    check_particles(&mut gpu, &mut s)?;
    check_fog(&mut gpu, &mut s)?;
    check_rear_contrast(&mut gpu, &mut s)?;
    println!(
        "GPU LAYERS PASS: {checked} occlusion pixels · crates/rocks share actor plane · rear/front trees · both creation orders"
    );
    Ok(())
}

fn check_particles(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    use strata_native::simulation::Grain;
    s.physics = Physics::new(200.0, 100.0);
    tree(s, true);
    s.grains.clear();
    s.sparks.clear();
    let aim = [350.0, 109.0];
    let empty = capture::read_frame(gpu, s, aim)?;
    let particles = vec![
        Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0xff00ff,
            seed: 1,
            x: 198.0,
            y: 111.0,
            vx: 0.0,
            vy: 0.0,
            mat: 14,
        },
        Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0x20ff20,
            seed: 1,
            x: 201.0,
            y: 110.0,
            vx: 0.0,
            vy: 0.0,
            mat: 16,
        },
        Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0xff00ff,
            seed: 1,
            x: 230.0,
            y: 110.0,
            vx: 0.0,
            vy: 0.0,
            mat: 14,
        },
    ];
    s.grains = particles.clone();
    let covered = capture::read_frame(gpu, s, aim)?;
    let changes = |a: &[u8], b: &[u8], rect: [usize; 4]| -> usize {
        let mut n = 0;
        for y in rect[1]..rect[3] {
            for x in rect[0]..rect[2] {
                let i = (y * 2 * 800 + x * 2) * 3;
                if a[i..i + 3] != b[i..i + 3] {
                    n += 1;
                }
            }
        }
        n
    };
    ensure!(
        changes(&empty, &covered, [190, 95, 210, 130]) == 0,
        "foreground failed to cover actor-plane foliage/grass"
    );
    ensure!(
        changes(&empty, &covered, [226, 105, 235, 116]) > 0,
        "uncovered leaves disappeared"
    );
    let prop = &mut s.physics.props[0];
    let raster = prop.raster.as_mut().unwrap();
    for y in 107..115 {
        for x in 195..204 {
            let i =
                (y - raster.origin[1]) as usize * raster.width + (x - raster.origin[0]) as usize;
            raster.cells[i] = 0;
        }
    }
    s.grains.clear();
    let hole = capture::read_frame(gpu, s, aim)?;
    s.grains = particles.clone();
    let through = capture::read_frame(gpu, s, aim)?;
    ensure!(
        changes(&hole, &through, [195, 107, 204, 115]) > 0,
        "foreground bounds incorrectly hide particles through holes"
    );
    let id = s.physics.props[0].id;
    s.physics.uproot(id);
    s.grains.clear();
    let detached = capture::read_frame(gpu, s, aim)?;
    s.grains = particles;
    let loose = capture::read_frame(gpu, s, aim)?;
    ensure!(
        changes(&detached, &loose, [195, 107, 204, 115]) > 0,
        "detached actor-plane object still masks particles"
    );
    ensure!(
        changes(&empty, &detached, [190, 95, 210, 130]) > 100,
        "detached foreground object failed to brighten"
    );
    println!(
        "GPU PARTICLE DEPTH PASS: grass and leaves hidden by opaque foreground pixels · visible through holes · detached objects brighten and share actor plane"
    );
    Ok(())
}

fn check_fog(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    use strata_native::fog::{FogProfile, FogSettings};
    s.grains.clear();
    s.sparks.clear();
    let defaults = FogSettings::default();
    let red = FogProfile {
        color: [220, 35, 20],
        rear: 0.6,
        front: 0.8,
    };
    let blue = FogProfile {
        color: [20, 65, 220],
        rear: 0.6,
        front: 0.8,
    };
    let pixel = |frame: &[u8]| -> [u8; 3] {
        let i = (105 * 2 * 800 + 190 * 2) * 3;
        frame[i..i + 3].try_into().unwrap()
    };
    for underground in [false, true] {
        let offset = if underground { 1600 } else { 0 };
        s.camera = [0.0, offset as f32];
        s.physics = Physics::new(300.0, 250.0 + offset as f32);
        s.teleport(300.0, 250.0 + offset as f32);
        for cy in offset / 128..=(offset + 300) / 128 {
            for cx in 0..4 {
                let mut c = s.world.terrain.generate(cx, cy);
                c.cells.fill(0);
                c.background.fill(0);
                c.anchors.fill(0);
                s.world.chunks.insert((cx, cy), c);
            }
        }
        let aim = [350.0, 250.0 + offset as f32];
        let mut brightness = [0usize; 2];
        for (i, front) in [false, true].into_iter().enumerate() {
            s.physics = Physics::new(300.0, 250.0 + offset as f32);
            let mut raster = Raster::from_full_voxels(
                &(90..135)
                    .flat_map(|y| {
                        (188..212).map(move |x| Voxel {
                            x,
                            y: y + offset,
                            mat: 8,
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            raster.colors = vec![0x909090; raster.cells.len()];
            raster.trunk = vec![1; raster.cells.len()];
            s.physics
                .make_tree(raster, [200.0, 135.0 + offset as f32], front)
                .unwrap();
            let mut colors = [[0u8; 3]; 2];
            for (j, profile) in [red, blue].into_iter().enumerate() {
                s.map_metadata.fog = defaults.clone();
                if underground {
                    s.map_metadata.fog.caves = profile;
                } else {
                    s.map_metadata.fog.forest = profile;
                }
                let frame = capture::read_frame(gpu, s, aim)?;
                colors[j] = pixel(&frame);
            }
            ensure!(
                colors[0][0] > colors[1][0] + 5 && colors[1][2] > colors[0][2] + 5,
                "scenery failed regional tint: underground={underground}, front={front}, {colors:?}"
            );
            brightness[i] = colors[1].iter().map(|&c| c as usize).sum();
            if !underground && front {
                s.physics.uproot(s.physics.props[0].id);
                let a = capture::read_frame(gpu, s, aim)?;
                s.map_metadata.fog.forest = red;
                let b = capture::read_frame(gpu, s, aim)?;
                ensure!(
                    pixel(&a) == pixel(&b),
                    "detached debris retained scenery fog"
                );
            }
        }
        ensure!(
            brightness[1] < brightness[0],
            "foreground atmosphere lost its darker silhouette"
        );
    }
    s.map_metadata.fog = defaults;
    println!(
        "GPU FOG PASS: blue/red regional scattering · independent cave atmosphere · darker foreground · detached debris loses tint"
    );
    Ok(())
}

fn check_rear_contrast(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    s.camera = [0.0; 2];
    s.night = false;
    s.physics = Physics::new(350.0, 250.0);
    s.teleport(350.0, 250.0);
    let mut r = Raster::from_full_voxels(
        &(90..135)
            .flat_map(|y| (180..220).map(move |x| Voxel { x, y, mat: 8 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = (0..r.cells.len())
        .map(|i| if i % r.width < 20 { 0x404040 } else { 0xb0b0b0 })
        .collect();
    r.trunk = vec![1; r.cells.len()];
    s.physics.make_tree(r, [200.0, 135.0], false).unwrap();
    let contrast = |frame: &[u8]| -> i32 {
        let brightness = |x: usize| -> i32 {
            let i = (110 * 2 * 800 + x * 2) * 3;
            frame[i..i + 3].iter().map(|&v| v as i32).sum()
        };
        brightness(210) - brightness(190)
    };
    s.map_metadata.fog.forest.rear = 0.0;
    let plain = capture::read_frame(gpu, s, [350.0, 250.0])?;
    s.map_metadata.fog.forest.rear = 0.6;
    let tinted = capture::read_frame(gpu, s, [350.0, 250.0])?;
    ensure!(
        contrast(&tinted) as f32 > contrast(&plain) as f32 * 0.7,
        "fog washed out rear object contrast"
    );
    s.map_metadata.fog = Default::default();
    println!("GPU REAR CONTRAST PASS: colored fog retains more than 70% contrast at 60% density");
    Ok(())
}
