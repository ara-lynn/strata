//! Visual regression and previews for native tree forms and one-pixel cave vines.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
#[path = "skin_checks.rs"]
mod skin_checks;
use strata_native::{
    flexible::FlexibleBody,
    physics::Physics,
    simulation::Simulation,
    vegetation::{TreeShape, tree_raster_variant},
};
/// Independent of the older inherited-bend diagnostic.
pub fn local_flow() -> Result<()> {
    local_load(false)
}
pub fn local_field() -> Result<()> {
    local_load(true)
}
fn local_load(radial: bool) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(30.0, 261.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.night = false;
    s.weather.enabled = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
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
    for x in 0..512 {
        for y in 280..300 {
            s.world.set(x, y, 10);
        }
    }
    let r = tree_raster_variant(170, 280, 170, 137, TreeShape::Forked, false);
    s.physics.make_tree(r, [170.0, 280.0], false).unwrap();
    let r = strata_native::vegetation::shrub_raster(285, 280, 65, 173);
    s.physics.make_tree(r, [285.0, 280.0], true).unwrap();
    for tick in 0..600 {
        s.physics.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let before = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    if radial {
        s.physics
            .fields
            .replace(vec![strata_native::engine::fields::RadialSource {
                id: 1,
                position: [340.0, 160.0],
                radius: 400.0,
                core_radius: 8.0,
                strength: 1200.0,
                channel: strata_native::engine::fields::Channel::Acceleration,
                owner: None,
            }])?;
    } else {
        s.physics
            .flows
            .replace(vec![strata_native::engine::flows::FlowSource {
                id: 1,
                position: [210.0, 180.0],
                radius: 250.0,
                velocity: [700.0, 0.0],
                influence: 1.0,
                owner: None,
            }])?;
    }
    for tick in 600..1000 {
        s.physics.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let after = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
    let changed = before
        .as_chunks::<3>()
        .0
        .iter()
        .zip(after.as_chunks::<3>().0)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        changed > 100,
        "local flow did not visibly deform the tree and shrub: {changed}"
    );
    ensure!(
        s.physics.props.iter().all(|p| p
            .skeleton
            .as_ref()
            .unwrap()
            .bones
            .iter()
            .all(|b| b.angle.is_finite() && b.angle.abs() <= 0.16)),
        "unbounded joint angle"
    );
    let mode = if radial { "field" } else { "flow" };
    capture::write_ppm(
        &format!("/tmp/strata-local-{mode}-before.ppm"),
        800,
        600,
        &before,
    )?;
    capture::write_ppm(
        &format!("/tmp/strata-local-{mode}-after.ppm"),
        800,
        600,
        &after,
    )?;
    println!(
        "GPU SKELETON {mode} PASS: {changed} changed pixels · rooted tree and foreground shrub · bounded hierarchy · rendered skin"
    );
    Ok(())
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(30.0, 261.0);
    s.teleport(30.0, 261.0);
    s.camera = [0.0, 0.0];
    s.night = false;
    s.free_camera = true;
    s.weather.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    for y in 280..300 {
        for x in 0..512 {
            s.world.set(x, y, 10);
        }
    }
    for (x, shape, bare) in [
        (70, TreeShape::Bent, false),
        (210, TreeShape::Forked, false),
        (340, TreeShape::Bent, true),
    ] {
        let r = tree_raster_variant(x, 280, 185, 137, shape, bare);
        s.physics.make_tree(r, [x as f32, 280.0], true).unwrap();
    }
    let trees = capture::read_frame(&mut gpu, &mut s, [380.0, 260.0])?;
    capture::write_ppm("/tmp/strata-tree-forms.ppm", 800, 600, &trees)?;
    s.physics = Physics::new(30.0, 261.0);
    let baseline = capture::read_frame(&mut gpu, &mut s, [380.0, 260.0])?;
    s.vegetation
        .chains
        .push(FlexibleBody::vine(150.0, 80.0, 24));
    s.vegetation
        .chains
        .push(FlexibleBody::vine(165.0, 80.0, 16));
    let pixels = s.vegetation.pixels(s.camera, &s.world);
    let vines = capture::read_frame(&mut gpu, &mut s, [380.0, 260.0])?;
    let unique = pixels
        .iter()
        .map(|p| ((p[0] as usize, p[1] as usize), p[3] as u32))
        .collect::<std::collections::HashMap<_, _>>();
    let mut checked = 0;
    for (&(x, y), &rgb) in &unique {
        let i = (y * 2 * 800 + x * 2) * 3;
        let expected = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
        for c in 0..3 {
            ensure!(
                (vines[i + c] as f32 - expected[c] as f32 * 0.8).abs() <= 1.5,
                "vine texture/light mismatch at {x},{y}"
            );
        }
        checked += 1;
    }
    ensure!(checked > 100, "missing vine leaves");
    // Between successive leaves the thread occupies exactly one virtual pixel.
    let i = (81 * 2 * 800 + 149 * 2) * 3;
    ensure!(
        baseline[i..i + 3] == vines[i..i + 3],
        "vine thread grew wider than one pixel"
    );
    capture::write_ppm("/tmp/strata-vine-leaves.ppm", 800, 600, &vines)?;
    inherited_bend(&mut gpu, &mut s)?;
    spruces(&mut gpu, &mut s)?;
    spruce_reference()?;
    gallery()?;
    println!(
        "GPU FLORA PASS: bent/forked/bare trees · {checked} exact lit vine pixels · 1px stems · inherited bend beyond 18px · giant gallery"
    );
    Ok(())
}
fn gallery() -> Result<()> {
    let (w, h) = (1800usize, 1000usize);
    let mut rgb = vec![0u8; w * h * 3];
    for p in rgb.as_chunks_mut::<3>().0 {
        p.copy_from_slice(&[42, 60, 65]);
    }
    for (i, (shape, bare, height)) in [
        (TreeShape::Straight, false, 210),
        (TreeShape::Bent, false, 210),
        (TreeShape::Forked, false, 210),
        (TreeShape::Bent, true, 210),
        (TreeShape::Giant, false, 420),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = 90 + i as i32 * 180;
        let r = tree_raster_variant(cx, 470, height, 137, shape, bare);
        for y in 0..r.height {
            for x in 0..r.width {
                let color = r.colors[y * r.width + x];
                if color == 0 {
                    continue;
                }
                let wx = (r.origin[0] + x as i32) * 2;
                let wy = (r.origin[1] + y as i32) * 2;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let xx = wx + dx;
                        let yy = wy + dy;
                        if xx >= 0 && yy >= 0 && xx < w as i32 && yy < h as i32 {
                            let j = (yy as usize * w + xx as usize) * 3;
                            rgb[j..j + 3].copy_from_slice(&[
                                (color >> 16) as u8,
                                (color >> 8) as u8,
                                color as u8,
                            ]);
                        }
                    }
                }
            }
        }
    }
    capture::write_ppm("/tmp/strata-tree-gallery.ppm", w as u32, h as u32, &rgb)
}

fn inherited_bend(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    use strata_native::{
        fracture::{Raster, Voxel},
        physics::PX,
        skeleton::{Bone, Skeleton},
    };
    s.vegetation.chains.clear();
    s.physics = Physics::new(30.0, 261.0);
    let mut r = Raster::from_full_voxels(
        &(25..275)
            .flat_map(|y| (88..112).map(move |x| Voxel { x, y, mat: 8 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = vec![0x806040; r.cells.len()];
    r.trunk = vec![1; r.cells.len()];
    let id = s.physics.make_tree(r, [100.0, 275.0], true).unwrap();
    let mut rig = Skeleton::default();
    rig.bones = vec![
        Bone {
            a: [0.0, 125.0],
            b: [0.0, 124.5],
            parent: usize::MAX,
            radius: 5.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
        Bone {
            a: [0.0, 125.0],
            b: [0.0, 0.0],
            parent: 0,
            radius: 4.0,
            mass: 0.0,
            angle: 0.18,
            velocity: 0.0,
        },
        Bone {
            a: [0.0, 0.0],
            b: [0.0, -120.0],
            parent: 1,
            radius: 2.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
    ];
    s.physics.enable_skeleton(id, Some(rig))?;
    let fogged = capture::read_frame(gpu, s, [380.0, 260.0])?;
    capture::write_ppm("/tmp/strata-tree-inherited-bend-fog.ppm", 800, 600, &fogged)?;
    let fog = s.map_metadata.fog.clone();
    s.map_metadata.fog.forest.front = 0.0;
    s.map_metadata.fog.caves.front = 0.0;
    let frame = capture::read_frame(gpu, s, [380.0, 260.0])?;
    s.map_metadata.fog = fog;
    capture::write_ppm("/tmp/strata-tree-inherited-bend.ppm", 800, 600, &frame)?;
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let body = &s.physics.scene.bodies[p.handle];
    let mut samples = Vec::new();
    for y in 0..250 {
        for x in 0..24 {
            let local = [x as f32 + 0.5 - 12.0, y as f32 + 0.5 - 125.0];
            let bend = p.bend(local);
            let q = body
                .position()
                .transform_point(rapier2d::prelude::Vector::from(bend) / PX)
                * PX;
            let cpu = p.unbend(bend);
            ensure!(
                (cpu[0] - local[0]).hypot(cpu[1] - local[1]) < 0.001,
                "CPU skin inverse lost {local:?}"
            );
            samples.push([q.x, q.y, local[0], local[1]]);
        }
    }
    let (instances, pixels) = s.physics.render_data([0.0; 2]);
    let instance = *instances.iter().find(|b| b.meta[0] == id as f32).unwrap();
    let max_error = skin_checks::inverse(gpu, instance, &pixels, &samples, 8)?;
    let mut rigid_control = instance;
    rigid_control.skeleton[3] = 0.0;
    let rejection = skin_checks::inverse(gpu, rigid_control, &pixels, &samples, 8)
        .expect_err("skin check accepted disabled deformation");
    ensure!(
        rejection.to_string().starts_with("skin inverse mismatch:"),
        "disabled-skin control failed before numeric comparison: {rejection}"
    );
    let mut checked = 0;
    for y in 35..80 {
        let local = [0.0, y as f32 - 150.0];
        let bend = p.bend(local);
        ensure!(
            bend[0] - local[0] > 30.0,
            "parent bend did not move the upper trunk"
        );
        let q = body
            .position()
            .transform_point(rapier2d::prelude::Vector::from(bend) / PX)
            * PX;
        let i = ((q.y.floor() as usize) * 2 * 800 + q.x.floor() as usize * 2) * 3;
        ensure!(
            (frame[i] as i32 - 102).abs() <= 2
                && (frame[i + 1] as i32 - 77).abs() <= 2
                && (frame[i + 2] as i32 - 51).abs() <= 2,
            "GPU inverse lost the upper trunk at {:?}: {:?}",
            q,
            &frame[i..i + 3]
        );
        ensure!(
            q.y < s.world.terrain.surface(q.x.floor() as i32) as f32 - 6.0,
            "fog color oracle requires an above-ground sample"
        );
        let profile = s.map_metadata.fog.forest;
        for c in 0..3 {
            let expected = f32::from(frame[i + c]) * (1.0 - profile.front)
                + f32::from(profile.color[c]) * 0.28 * profile.front;
            ensure!(
                (f32::from(fogged[i + c]) - expected).abs() <= 2.0,
                "foreground fog mismatch at {q:?}: {:?}, expected {expected} channel {c}",
                &fogged[i..i + 3]
            );
        }
        checked += 1;
    }
    ensure!(checked > 40, "not enough inherited upper trunk samples");
    println!(
        "GPU SKIN PASS: {} exact texels, max inverse error {max_error:.6}px; {checked} raw/fogged trunk samples; disabled-skin control rejected",
        samples.len()
    );
    Ok(())
}

fn spruces(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    use strata_native::{conifer::needles, simulation::Grain, vegetation::spruce_raster};
    s.physics = Physics::new(30.0, 261.0);
    s.grains.clear();
    for (x, height, seed) in [(110, 210, 137), (285, 245, 42)] {
        let r = spruce_raster(x, 280, height, seed);
        s.physics.make_tree(r, [x as f32, 280.0], true).unwrap();
    }
    let still = capture::read_frame(gpu, s, [380.0, 260.0])?;
    capture::write_ppm("/tmp/strata-spruces.ppm", 800, 600, &still)?;
    for tick in 0..120 {
        s.physics.step_skeletons([0.0, 0.0], tick, 28.0, &[]);
    }
    let wind = capture::read_frame(gpu, s, [380.0, 260.0])?;
    ensure!(
        still.iter().zip(&wind).filter(|(a, b)| a != b).count() > 300,
        "spruce branches did not sway"
    );
    capture::write_ppm("/tmp/strata-spruces-wind.ppm", 800, 600, &wind)?;
    for (i, color) in needles().iter().copied().enumerate() {
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            x: 220.0 + i as f32 * 12.0,
            y: 20.0,
            vx: 0.0,
            vy: 0.0,
            mat: 14,
            color,
            seed: 1,
        });
    }
    let needles = capture::read_frame(gpu, s, [380.0, 260.0])?;
    let pixels = wind
        .as_chunks::<3>()
        .0
        .iter()
        .zip(needles.as_chunks::<3>().0)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        pixels == 96,
        "spruce needles must be thin 3-pixel sprites in all eight palette colors, got {pixels} screen pixels"
    );
    println!(
        "GPU SPRUCE PASS: tiered needle crowns · inherited wind bending · 8 needle colors and thin sprites"
    );
    Ok(())
}

fn spruce_reference() -> Result<()> {
    use strata_native::vegetation::spruce_raster;
    let (w, h) = (1600usize, 1200usize);
    let mut rgb = vec![0u8; w * h * 3];
    for p in rgb.as_chunks_mut::<3>().0 {
        p.copy_from_slice(&[29, 34, 31]);
    }
    for (cx, height, seed) in [
        (100, 430, 983),
        (315, 310, 137),
        (515, 210, 4),
        (710, 90, 8),
    ] {
        let r = spruce_raster(cx, 550, height, seed);
        for (i, &m) in r.cells.iter().enumerate() {
            if m == 0 {
                continue;
            }
            let color = r.colors[i];
            let x = (r.origin[0] + (i % r.width) as i32) * 2;
            let y = (r.origin[1] + (i / r.width) as i32) * 2;
            for dy in 0..2 {
                for dx in 0..2 {
                    let xx = x + dx;
                    let yy = y + dy;
                    if xx >= 0 && yy >= 0 && xx < w as i32 && yy < h as i32 {
                        let j = (yy as usize * w + xx as usize) * 3;
                        rgb[j..j + 3].copy_from_slice(&[
                            (color >> 16) as u8,
                            (color >> 8) as u8,
                            color as u8,
                        ]);
                    }
                }
            }
        }
    }
    capture::write_ppm("/tmp/strata-spruce-reference.ppm", w as u32, h as u32, &rgb)
}
