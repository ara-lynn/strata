use strata_native::{
    fracture::{MAX_FRAGMENT, Raster, Voxel},
    physics::{BodyKind, MAX_BODIES, PX, Physics},
    simulation::{Input, Simulation},
    world::World,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.camera = [0.0, 0.0];
    s.free_camera = true;
    for x in 0..512 {
        for y in 200..204 {
            s.world.set(x, y, 2);
        }
    }
    s
}
fn units(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m != 0)
        .count()
        + s.grains.len()
        + s.physics.mineral_units()
}
fn l_shape(s: &mut Simulation) {
    for y in 80..100 {
        for x in 120..140 {
            if x < 126 || y < 86 {
                s.world.set(x, y, 2);
            }
        }
    }
    for y in 100..200 {
        s.world.set(125, y, 2);
    }
}
fn cut(s: &mut Simulation) {
    for y in 100..121 {
        s.world.set(125, y, 0);
    }
}
#[test]
fn removing_support_releases_the_exact_concave_mask_and_falls() {
    let mut s = arena();
    l_shape(&mut s);
    cut(&mut s);
    let before = units(&s);
    s.release_detached();
    assert_eq!(units(&s), before);
    assert_eq!(s.physics.props.len(), 1);
    let p = &s.physics.props[0];
    let id = p.id;
    let r = p.raster.as_ref().unwrap();
    assert_eq!(r.origin, [120, 80]);
    assert_eq!(r.count(), 204);
    assert!(!s.physics.point_solid(135.5, 95.5));
    assert!(s.physics.point_solid(122.5, 95.5));
    let start = s.physics.scene.bodies[p.handle].translation().y * PX;
    for _ in 0..90 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    assert!(s.physics.scene.bodies[p.handle].translation().y * PX > start + 10.0);
    assert_eq!(units(&s), before);
}
#[test]
fn background_anchor_holds_a_small_unsupported_platform() {
    let mut s = arena();
    l_shape(&mut s);
    let (k, i) = World::location(122, 82);
    s.world.chunks.get_mut(&k).unwrap().anchors[i] = 2;
    cut(&mut s);
    let before = units(&s);
    s.release_detached();
    assert!(s.physics.props.is_empty());
    assert_eq!(s.world.get(122, 82), Some(2));
    assert_eq!(units(&s), before);
}
#[test]
fn blast_does_not_detach_a_whole_large_platform() {
    let mut s = arena();
    for y in 100..125 {
        for x in 40..350 {
            s.world.set(x, y, 2);
        }
    }
    let before = units(&s);
    let report = s.blast(100.0, 100.0, 19.0);
    assert_eq!(units(&s) + report.lost_total(), before);
    assert_eq!(s.world.get(300, 110), Some(2));
    assert!(
        s.physics
            .props
            .iter()
            .all(|p| p.raster.as_ref().unwrap().count() <= MAX_FRAGMENT)
    );
    let remaining = s
        .world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m == 2)
        .count();
    assert!(remaining > 7500);
}
#[test]
fn detachment_crosses_horizontal_and_vertical_chunk_seams() {
    let mut s = arena();
    for y in 120..140 {
        for x in 120..140 {
            s.world.set(x, y, 2);
        }
    }
    for y in 140..200 {
        s.world.set(128, y, 2);
    }
    for y in 140..161 {
        s.world.set(128, y, 0);
    }
    let before = units(&s);
    s.release_detached();
    assert_eq!(units(&s), before);
    let p = s
        .physics
        .props
        .iter()
        .find(|p| p.raster.as_ref().unwrap().count() == 400)
        .unwrap();
    assert_eq!(p.raster.as_ref().unwrap().origin, [120, 120]);
    assert_eq!(s.world.get(127, 127), Some(0));
    assert_eq!(s.world.get(128, 128), Some(0));
}
#[test]
fn repeated_impacts_reduce_rock_to_gravel_with_accounted_blast_yield() {
    let mut s = arena();
    let voxels = (70..88)
        .flat_map(|y| (120..144).map(move |x| Voxel { x, y, mat: 2 }))
        .collect::<Vec<_>>();
    s.physics
        .spawn_raster(Raster::from_voxels(&voxels).unwrap());
    let before = units(&s);
    let mut lost = 0;
    for _ in 0..100 {
        let Some(p) = s.physics.props.first() else {
            break;
        };
        let t = s.physics.scene.bodies[p.handle].translation() * PX;
        lost += s.blast(t.x, t.y, 19.0).lost_total();
        assert_eq!(units(&s) + lost, before);
    }
    assert!(s.physics.props.is_empty());
    assert!(lost > 0);
    assert_eq!(s.grains.len() + lost, 432);
    assert!(s.grains.iter().all(|p| p.mat == 4));
}
#[test]
fn fracture_capacity_fallback_keeps_every_cell() {
    let mut s = arena();
    let voxels = (70..86)
        .flat_map(|y| (120..136).map(move |x| Voxel { x, y, mat: 2 }))
        .collect::<Vec<_>>();
    s.physics
        .spawn_raster(Raster::from_voxels(&voxels).unwrap());
    for _ in 1..MAX_BODIES {
        s.physics.spawn(BodyKind::Crate, 3000.0, 100.0);
    }
    let empty = s.physics.crack_rocks(128.0, 78.0, 19.0, 0);
    assert!(empty.is_empty());
    assert_eq!(s.physics.mineral_units(), 256);
    let gravel = s.physics.crack_rocks(128.0, 78.0, 19.0, 256);
    assert_eq!(gravel.len(), 256);
    assert_eq!(s.physics.mineral_units(), 0);
}
#[test]
fn splitting_preserves_materials_and_original_texture_coordinates() {
    let cells = (60..82)
        .flat_map(|y| {
            (90..115).filter_map(move |x| {
                if x < 98 || y < 68 {
                    Some(Voxel {
                        x,
                        y,
                        mat: if y < 65 { 1 } else { 2 },
                    })
                } else {
                    None
                }
            })
        })
        .collect::<Vec<_>>();
    let r = Raster::from_voxels(&cells).unwrap();
    let mut original: Vec<_> = r.voxels().into_iter().map(|p| (p.x, p.y, p.mat)).collect();
    let mut divided: Vec<_> = r
        .split()
        .into_iter()
        .flat_map(|r| r.voxels())
        .map(|p| (p.x, p.y, p.mat))
        .collect();
    original.sort_unstable();
    divided.sort_unstable();
    assert_eq!(divided, original);
}
#[test]
fn rock_is_more_resistant_than_dirt_and_clay() {
    let mut counts = Vec::new();
    for mat in [10, 6, 2] {
        let mut s = arena();
        for y in 60..100 {
            for x in 100..140 {
                s.world.set(x, y, mat);
            }
        }
        s.blast(120.0, 80.0, 19.0);
        counts.push(
            s.world
                .chunks
                .values()
                .flat_map(|c| &c.cells)
                .filter(|&&m| m == mat)
                .count(),
        );
    }
    // Basalt also includes the arena floor, so compare removed counts explicitly.
    let removed_dirt = 1600 - counts[0];
    let removed_clay = 1600 - counts[1];
    let removed_rock = 1600 + 512 * 4 - counts[2];
    assert!(removed_dirt > removed_clay);
    assert!(removed_clay > removed_rock);
}
