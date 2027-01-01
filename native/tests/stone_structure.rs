use strata_native::{
    engine::block_partition as blocks,
    fracture::{Raster, Voxel},
    physics::{PX, Physics},
    simulation::Simulation,
    terrain::CHUNK,
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 30.0);
    s.teleport(20.0, 30.0);
    s.world.chunks.clear();
    s.world.structural_changes.clear();
    s.weather.enabled = false;
    s.free_camera = true;
    s.camera = [0.0; 2];
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(2);
            c.background.fill(2);
            c.anchors.fill(2);
            c.water.fill(0.0);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    s
}
fn units(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|m| **m != 0).count())
        .sum::<usize>()
        + s.physics.mineral_units()
        + s.grains.len()
        + s.physics.released_pixels.len()
}
#[test]
fn cellular_partition_is_bounded_stable_and_has_varied_cells() {
    let mut areas = std::collections::BTreeMap::<_, usize>::new();
    for scale in [1, 2] {
        for seed in [0, 137, u32::MAX] {
            for y in -90..170 {
                for x in -140..210 {
                    let c = blocks::sample([x, y], seed, scale);
                    let b = c.bounds;
                    assert!(x >= b[0] && x < b[2] && y >= b[1] && y < b[3]);
                    assert!(c.edge >= 0.0);
                    assert_eq!(c.key, blocks::owner([x, y], seed, scale).key);
                    assert!(b[2] - b[0] <= 98 && b[3] - b[1] <= 98);
                    *areas.entry((c.key, scale, seed)).or_default() += 1;
                }
            }
        }
    }
    assert!(
        areas
            .values()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 20
    );
    let key = blocks::sample([127, 128], 137, 1).key;
    for x in 0..256 {
        let a = blocks::sample([x, 128], 137, 1);
        assert_eq!(a, blocks::sample([x, 128], 137, 1));
    }
    assert_eq!(key, blocks::sample([127, 128], 137, 1).key);
}
#[test]
fn complete_stones_detach_with_exact_mask_color_and_volume_then_become_gravel() {
    let mut s = scene();
    let before = units(&s);
    let removed = s.chip_stones([127.0, 100.0], 20.0, false);
    assert!(removed > 30);
    assert!(s.grains.iter().all(|g| g.mat == 4));
    assert_eq!(units(&s), before);
    let catalog = strata_native::catalog::get();
    let base = catalog.definition(2).color;
    for p in &s.physics.props {
        let r = p.raster.as_ref().unwrap();
        let voxels = r.voxels();
        let key = blocks::sample([voxels[0].x, voxels[0].y], 137, 1).key;
        for v in voxels {
            assert_eq!(s.world.get(v.x, v.y), Some(0));
            assert_eq!(blocks::sample([v.x, v.y], 137, 1).key, key);
            let i = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
            assert_eq!(
                r.colors[i],
                strata_native::stone_structure::color([v.x, v.y], 137, 1, base)
            );
        }
    }
    let snap = strata_native::save::Snapshot::capture(&s).unwrap();
    let restored = snap.restore().unwrap();
    assert_eq!(restored.physics.mineral_units(), s.physics.mineral_units());
    assert!(
        restored.physics.props.iter().all(|p| p
            .raster
            .as_ref()
            .unwrap()
            .colors
            .iter()
            .any(|c| *c != 0))
    );
    let body = s.physics.props[0].handle;
    let point = s.physics.scene.bodies[body].translation() * PX;
    for p in &mut s.physics.props {
        p.fracture_cooldown = 0.0;
    }
    let old = s.physics.mineral_units();
    let grains = s.physics.crack_rocks(point.x, point.y, 40.0, 24000);
    assert!(!grains.is_empty());
    assert!(grains.iter().all(|g| g.mat == 4));
    assert_eq!(old, s.physics.mineral_units() + grains.len());
}
#[test]
fn blast_mass_is_accounted_for_and_old_stones_do_not_retile_after_a_cut() {
    let mut s = scene();
    let before = units(&s);
    let patterns: Vec<_> = (90..160)
        .map(|x| blocks::sample([x, 110], 137, 1))
        .collect();
    let loss = s.blast(127.0, 100.0, 20.0).lost_total();
    assert_eq!(units(&s) + loss, before);
    assert!(!s.physics.props.is_empty());
    for (x, expected) in (90..160).zip(patterns) {
        assert_eq!(blocks::sample([x, 110], 137, 1), expected);
    }
}
#[test]
fn pick_chips_one_cell_and_small_projectiles_do_not_create_whole_boulders() {
    let mut s = scene();
    assert_eq!(s.chip_stones([127.0, 100.0], 2.6, false), 0);
    let before = units(&s);
    assert!(s.chip_stones([127.0, 100.0], 5.0, true) > 0);
    assert_eq!(s.physics.props.len(), 1);
    assert_eq!(units(&s), before);
}
#[test]
fn unloaded_neighbours_are_not_invented_and_nonstone_materials_keep_old_rules() {
    let mut s = scene();
    s.world.chunks.remove(&(1, 0));
    let groups = strata_native::stone_structure::impact(&s.world, [127.0, 100.0], 20.0, false, 24);
    for r in groups {
        for v in r.voxels() {
            assert!(s.world.get(v.x, v.y).is_some());
        }
    }
    for c in s.world.chunks.values_mut() {
        c.cells.fill(3);
    }
    assert!(
        strata_native::stone_structure::impact(&s.world, [80.0, 100.0], 20.0, false, 24).is_empty()
    );
}
#[test]
fn plain_rasters_keep_all_eight_material_bits_and_tree_masks_keep_their_flags() {
    let mut r = Raster::from_full_voxels(&[
        Voxel {
            x: 1,
            y: 1,
            mat: 200,
        },
        Voxel { x: 2, y: 1, mat: 2 },
    ])
    .unwrap();
    r.colors = vec![0xabcdef, 0x123456];
    assert_eq!(r.packed_pixel(0) & 255, 200);
    assert_eq!(r.packed_pixel(0) >> 8, 0xabcdef);
    let mut tree = Raster::from_full_voxels(&[
        Voxel { x: 1, y: 1, mat: 8 },
        Voxel {
            x: 2,
            y: 1,
            mat: 14,
        },
    ])
    .unwrap();
    tree.trunk = vec![1, 0];
    assert_eq!(tree.packed_pixel(1) & 128, 128);
    let _ = CHUNK;
}

#[test]
fn five_tone_material_palette_is_bounded_and_body_capacity_falls_back_without_loss() {
    let base = strata_native::catalog::get().definition(2).color;
    let colors: std::collections::HashSet<_> = (0..100)
        .flat_map(|y| {
            (0..100).map(move |x| strata_native::stone_structure::color([x, y], 137, 1, base))
        })
        .collect();
    assert!(colors.len() >= 4 && colors.len() <= 5);
    let mut s = scene();
    for _ in 0..strata_native::physics::MAX_BODIES {
        s.physics
            .spawn(strata_native::physics::BodyKind::Crate, 3000.0, 30.0);
    }
    let before = units(&s);
    assert!(s.chip_stones([127.0, 100.0], 20.0, false) > 0);
    assert!(!s.grains.is_empty());
    assert_eq!(units(&s), before);
}
