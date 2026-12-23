use std::collections::{HashSet, VecDeque};
use strata_native::{
    physics::Physics,
    save::PackedRaster,
    vegetation::{Forest, TreeShape, tree_raster_variant, tree_shape},
};
fn connected(r: &strata_native::fracture::Raster) -> bool {
    let mut wood: HashSet<_> = r
        .voxels()
        .into_iter()
        .filter(|v| matches!(v.mat, 8 | 15))
        .map(|v| (v.x, v.y))
        .collect();
    let start = *wood.iter().next().unwrap();
    wood.remove(&start);
    let mut q = VecDeque::from([start]);
    while let Some((x, y)) = q.pop_front() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if wood.remove(&(x + dx, y + dy)) {
                q.push_back((x + dx, y + dy));
            }
        }
    }
    wood.is_empty()
}
#[test]
fn shapes_have_connected_trunks_padding_and_leafless_trees_have_no_hidden_leaves() {
    for shape in [
        TreeShape::Straight,
        TreeShape::Bent,
        TreeShape::Forked,
        TreeShape::Giant,
    ] {
        for seed in 0..8 {
            let height = if shape == TreeShape::Giant { 420 } else { 210 };
            for bare in [false, true] {
                let r = tree_raster_variant(200, 600, height, seed, shape, bare);
                assert!(r.width <= 512 && r.height <= 512);
                assert!(connected(&r), "disconnected {shape:?} seed {seed}");
                assert!(r.cells[..r.width * 2].iter().all(|&m| m == 0));
                assert_eq!(r.trunk.len(), r.cells.len());
                assert_eq!(r.cells.iter().any(|m| matches!(m, 14 | 15)), !bare);
                assert!(
                    r.trunk
                        .iter()
                        .zip(&r.cells)
                        .all(|(&t, &m)| t == 0 || matches!(m, 8 | 15))
                );
                if shape == TreeShape::Bent {
                    let means = (0..r.height)
                        .filter_map(|y| {
                            let xs = (0..r.width)
                                .filter(|&x| r.trunk[y * r.width + x] != 0)
                                .collect::<Vec<_>>();
                            (!xs.is_empty())
                                .then(|| xs.iter().sum::<usize>() as f32 / xs.len() as f32)
                        })
                        .collect::<Vec<_>>();
                    assert!(
                        means.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                            - means.iter().copied().fold(f32::INFINITY, f32::min)
                            > 20.0
                    );
                }
                if shape == TreeShape::Forked {
                    let y = (600 - height * 3 / 4 - r.origin[1]) as usize;
                    let row = &r.trunk[y * r.width..(y + 1) * r.width];
                    let runs = row
                        .iter()
                        .enumerate()
                        .filter(|&(i, &t)| t != 0 && (i == 0 || row[i - 1] == 0))
                        .count();
                    assert_eq!(runs, 2, "fork did not split into two trunks");
                }
                let saved = PackedRaster::pack(&r).unpack().unwrap();
                assert_eq!(r.trunk, saved.trunk);
            }
        }
    }
}
#[test]
fn forest_contains_taller_wider_giants_and_all_tree_forms() {
    let f = Forest::new(137);
    let shapes = f
        .sites
        .iter()
        .filter(|s| s.height >= 80)
        .map(|s| format!("{:?}", tree_shape(s.seed, s.height)))
        .collect::<HashSet<_>>();
    assert_eq!(shapes.len(), 4);
    let site = f
        .sites
        .iter()
        .find(|s| {
            s.height >= 400
                && strata_native::vegetation::tree_species(s.seed)
                    == strata_native::vegetation::TreeSpecies::Deciduous
        })
        .unwrap();
    let r = strata_native::vegetation::tree_raster(site.x, 700, site.height, site.seed);
    let y = (700 - 8 - r.origin[1]) as usize;
    assert!(
        r.trunk[y * r.width..(y + 1) * r.width]
            .iter()
            .filter(|&&m| m != 0)
            .count()
            >= 14
    );
    let mut p = Physics::new(0.0, 0.0);
    let id = p.make_tree(r, [site.x as f32, 700.0], true).unwrap();
    assert!(
        p.props
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .skeleton
            .is_some()
    );
}

#[test]
fn every_trunk_tapers_to_a_fine_tip_including_giants_and_split_leaders() {
    for shape in [
        TreeShape::Straight,
        TreeShape::Bent,
        TreeShape::Forked,
        TreeShape::Giant,
    ] {
        let h = if shape == TreeShape::Giant { 420 } else { 210 };
        let r = tree_raster_variant(200, 600, h, 137, shape, true);
        let count = |y: i32| {
            r.trunk[(y - r.origin[1]) as usize * r.width..(y - r.origin[1] + 1) as usize * r.width]
                .iter()
                .filter(|&&m| m != 0)
                .count()
        };
        let base = count(590);
        let tip = count(600 - h + 4);
        assert!(tip < base / 2, "{shape:?} base={base} tip={tip}");
    }
}
