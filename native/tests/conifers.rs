use std::collections::HashSet;
use strata_native::{
    conifer::needles,
    fracture,
    physics::{PX, Physics},
    save::PackedRaster,
    vegetation::{Forest, TreeSpecies, spruce_raster, tree_species},
};
#[test]
fn spruces_are_conical_connected_padded_and_have_a_distinct_needle_palette() {
    for (height, seed) in [
        (90, 8),
        (150, 0),
        (210, 4),
        (260, 137),
        (360, 42),
        (430, 983),
    ] {
        let r = spruce_raster(200, 600, height, seed);
        assert!(r.width <= 512 && r.height <= 512);
        assert!(r.cells[..r.width * 2].iter().all(|&m| m == 0));
        assert!(
            r.cells
                .chunks(r.width)
                .all(|row| row[..2] == [0, 0] && row[r.width - 2..] == [0, 0])
        );
        let wood = r
            .voxels()
            .into_iter()
            .filter(|v| matches!(v.mat, 8 | 15))
            .collect();
        assert_eq!(
            fracture::components(wood).len(),
            1,
            "floating bough at seed {seed}"
        );
        assert_eq!(r.trunk.len(), r.cells.len());
        let leaf: HashSet<_> = r
            .cells
            .iter()
            .zip(&r.colors)
            .filter(|(m, _)| matches!(**m, 14 | 15))
            .map(|(_, c)| *c)
            .collect();
        assert!(leaf.len() >= 4);
        assert!(leaf.iter().all(|c| needles().contains(c)));
        let span = |a: i32, b: i32| {
            r.voxels()
                .into_iter()
                .filter(|v| v.mat == 14 && v.y >= a && v.y < b)
                .map(|v| (v.x - 200).abs())
                .max()
                .unwrap()
        };
        let top = 600 - height;
        let (upper, lower) = if height >= 340 {
            (
                span(top, top + height / 8),
                span(top + height / 4, top + height / 2),
            )
        } else {
            (span(top, top + height / 4), span(top + height / 2, 600 - 5))
        };
        assert!(
            lower as f32 > upper as f32 * 1.3,
            "missing crown taper h={height} upper={upper} lower={lower}"
        );
        if height >= 340 {
            let bare = r
                .voxels()
                .iter()
                .filter(|v| v.mat == 14 && v.y > 600 - height / 4)
                .count();
            assert!(
                bare < 120,
                "old growth must have a long trunk with sparse remnant boughs"
            );
        }
        assert!(
            r.trunk
                .iter()
                .zip(&r.cells)
                .all(|(&t, &m)| t == 0 || matches!(m, 8 | 15))
        );
        let saved = PackedRaster::pack(&r).unpack().unwrap();
        assert_eq!(r.colors, saved.colors);
        assert_eq!(r.trunk, saved.trunk);
    }
}
#[test]
fn mixed_forest_contains_both_species_and_spruces_keep_tree_physics_and_needle_debris() {
    let forest = Forest::new(137);
    let pine = forest
        .sites
        .iter()
        .filter(|s| s.height >= 80 && tree_species(s.seed) == TreeSpecies::Spruce)
        .count();
    let broad = forest
        .sites
        .iter()
        .filter(|s| s.height >= 80 && tree_species(s.seed) == TreeSpecies::Deciduous)
        .count();
    assert!(pine > 20 && broad > pine);
    let r = spruce_raster(200, 300, 210, 137);
    let leaf = r
        .voxels()
        .into_iter()
        .find(|v| v.mat == 14 && (v.x - 200).abs() > 20)
        .unwrap();
    let mut p = Physics::new(0.0, 0.0);
    let id = p.make_tree(r, [200.0, 300.0], true).unwrap();
    let still = p.props[0].skeleton.as_ref().unwrap().grid.clone();
    for tick in 0..120 {
        p.step_skeletons([0.0, 0.0], tick, 28.0, &[]);
    }
    assert_ne!(p.props[0].skeleton.as_ref().unwrap().grid, still);
    let prop = &p.props[0];
    let r = prop.raster.as_ref().unwrap();
    let q = prop.bend([
        leaf.x as f32 + 0.5 - r.origin[0] as f32 - r.width as f32 * 0.5,
        leaf.y as f32 + 0.5 - r.origin[1] as f32 - r.height as f32 * 0.5,
    ]);
    let q = p.scene.bodies[prop.handle]
        .position()
        .transform_point(rapier2d::prelude::Vector::from(q) / PX)
        * PX;
    p.shed_leaves(id, q.x, q.y, 14.0);
    assert!(
        p.released_pixels
            .iter()
            .any(|v| v.mat == 14 && needles().contains(&v.color))
    );
    let r = p.props[0].raster.as_ref().unwrap();
    let branch = r
        .voxels()
        .into_iter()
        .find(|v| matches!(v.mat, 8 | 15) && (v.x - 200).abs() > 18)
        .unwrap();
    let x = (branch.x - r.origin[0]) as usize;
    let y = (branch.y - r.origin[1]) as usize;
    let hit = p.wood_position(id, x as i32, y as i32).unwrap();
    let before = p.mineral_units();
    let chips = p.damage_wood(id, hit[0], hit[1], 3.0);
    assert!(!chips.is_empty());
    assert_eq!(before, p.mineral_units() + chips.len());
    assert!(
        p.props
            .iter()
            .filter_map(|p| p.raster.as_ref())
            .all(|r| !r.trunk.is_empty())
    );
}
