//! Compare the deformed canopy over wood with a complete foliage reference.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    branches::{canopy_source, foliage_unbend},
    fracture::{Raster, Voxel},
    physics::{PX, Physics},
    simulation::Simulation,
};
pub fn run(gpu: &mut Renderer) -> Result<()> {
    let mut checked = 0;
    for foreground in [false, true] {
        for covered in [false, true] {
            gpu.reset_world(0);
            let mut sim = Simulation::new(137);
            sim.world.chunks.clear();
            sim.camera = [0.0; 2];
            sim.free_camera = true;
            sim.night = false;
            sim.weather.enabled = false;
            sim.physics = Physics::new(30.0, 250.0);
            sim.teleport(30.0, 250.0);
            for cy in 0..3 {
                for cx in 0..4 {
                    let mut c = sim.world.terrain.generate(cx, cy);
                    c.cells.fill(0);
                    c.background.fill(0);
                    c.water.fill(0.0);
                    c.anchors.fill(0);
                    sim.world.chunks.insert((cx, cy), c);
                }
            }
            let voxels = (100..160)
                .flat_map(|y| {
                    (90..151).map(move |x| Voxel {
                        x,
                        y,
                        mat: if (118..123).contains(&x) {
                            if covered { 15 } else { 8 }
                        } else {
                            14
                        },
                    })
                })
                .chain((160..190).flat_map(|y| (118..123).map(move |x| Voxel { x, y, mat: 8 })))
                .collect::<Vec<_>>();
            let mut r = Raster::from_full_voxels(&voxels).unwrap();
            r.colors = r
                .cells
                .iter()
                .map(|m| {
                    if matches!(m, 14 | 15) {
                        0x578f42
                    } else {
                        0x805533
                    }
                })
                .collect();
            sim.physics
                .make_tree(r, [120.0, 190.0], foreground)
                .unwrap();
            let p = &mut sim.physics.props[0];
            p.skeleton = None;
            p.flex = [0.0; 8];
            let r = p.raster.as_ref().unwrap();
            let local = [
                120.5 - r.origin[0] as f32 - r.width as f32 * 0.5,
                130.5 - r.origin[1] as f32 - r.height as f32 * 0.5,
            ];
            p.foliage = [local[0], local[1], 26.0, 0.0, 7.0, 4.0, 0.0, 0.0];
            let pose = *sim.physics.scene.bodies[p.handle].position();
            let original = r.clone();
            let brush = p.foliage;
            let actual = capture::read_frame(gpu, &mut sim, [350.0, 240.0])?;
            // Fill only the reference canopy; actual wood stays fixed and physical.
            let r = sim.physics.props[0].raster.as_mut().unwrap();
            for y in 0..60 {
                for x in 0..r.width {
                    let i = y * r.width + x;
                    if matches!(r.cells[i], 8 | 15) {
                        r.cells[i] = 14;
                        r.colors[i] = 0x578f42;
                    }
                }
            }
            let reference = capture::read_frame(gpu, &mut sim, [350.0, 240.0])?;
            let mut case_pixels = 0;
            for y in 110..150 {
                for x in 95..146 {
                    let q = pose.inverse_transform_point(
                        rapier2d::prelude::Vector::new(x as f32 + 0.5, y as f32 + 0.5) / PX,
                    ) * PX;
                    if !matches!(original.at(q.x, q.y), 0 | 14) {
                        continue;
                    }
                    let source = foliage_unbend([q.x, q.y], brush);
                    if !matches!(original.at(source[0], source[1]), 8 | 15)
                        || canopy_source(&original, source).is_none()
                    {
                        continue;
                    }
                    let at = ((y * 2 * 800 + x * 2) * 3) as usize;
                    ensure!(
                        actual[at..at + 3] == reference[at..at + 3],
                        "transparent/bark seam at {x},{y}, covered={covered}, front={foreground}"
                    );
                    case_pixels += 1;
                }
            }
            ensure!(
                case_pixels > 20,
                "fixture failed to move wood-shaped holes: {case_pixels}"
            );
            checked += case_pixels;
            capture::write_ppm("/tmp/strata-canopy-seams.ppm", 800, 600, &actual)?;
        }
    }
    println!(
        "GPU canopy seams PASS: {checked} exact foliage texels · covered/bare branches · front/rear planes"
    );
    gpu.reset_world(0);
    Ok(())
}
