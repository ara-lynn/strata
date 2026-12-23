use std::collections::{HashMap, HashSet};
use strata_native::{physics::Physics, save::PackedRaster, vegetation::tree_raster};
#[test]
fn bark_and_foliage_have_detailed_palettes_saved_without_loss() {
    let r = tree_raster(180, 300, 190, 4);
    assert_eq!(r.colors.len(), r.cells.len());
    let bark: HashSet<_> = r
        .cells
        .iter()
        .zip(&r.colors)
        .filter(|(m, _)| **m == 8)
        .map(|(_, c)| *c)
        .collect();
    let leaf: HashSet<_> = r
        .cells
        .iter()
        .zip(&r.colors)
        .filter(|(m, _)| matches!(**m, 14 | 15))
        .map(|(_, c)| *c)
        .collect();
    assert!(bark.len() >= 5 && leaf.len() >= 6);
    assert!(
        r.cells
            .iter()
            .zip(&r.colors)
            .all(|(m, c)| *m == 0 || *c != 0)
    );
    let restored = PackedRaster::pack(&r).unpack().unwrap();
    assert_eq!(r.colors, restored.colors);
    assert_eq!(r.cells, restored.cells);
}
#[test]
fn severed_branches_keep_exact_source_texels_and_material_ids() {
    let r = tree_raster(180, 300, 190, 137);
    let original: HashMap<_, _> = r
        .voxels()
        .into_iter()
        .map(|v| {
            let i = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
            ((v.x, v.y), r.colors[i])
        })
        .collect();
    let target = r
        .voxels()
        .into_iter()
        .find(|v| v.mat == 8 && (v.x - 180).abs() > 15)
        .unwrap();
    let mut p = Physics::new(0.0, 0.0);
    let id = p.make_tree(r, [180.0, 300.0], false).unwrap();
    p.damage_wood(id, target.x as f32, target.y as f32, 3.0);
    for prop in &p.props {
        if let Some(r) = &prop.raster {
            for v in r.voxels() {
                let i = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
                assert_eq!(r.colors[i], original[&(v.x, v.y)]);
            }
        }
    }
    let (_, packed) = p.render_data([0.0, 0.0]);
    assert!(packed.iter().any(|v| *v > 255));
    assert!(packed.iter().all(|v| v & 255 <= 15));
}
#[test]
fn severed_foreground_branch_moves_to_actor_plane_and_restores_brightness() {
    use strata_native::fracture::{Raster, Voxel};
    let voxels: Vec<_> = (50..140)
        .flat_map(|y| (100..103).map(move |x| Voxel { x, y, mat: 8 }))
        .chain((75..78).flat_map(|y| (103..150).map(move |x| Voxel { x, y, mat: 8 })))
        .collect();
    let r = Raster::from_full_voxels(&voxels).unwrap();
    let mut p = Physics::new(0.0, 0.0);
    let root = p.make_tree(r, [101.0, 139.0], true).unwrap();
    p.damage_wood(root, 121.0, 76.0, 3.0);
    let draw = p.instances([0.0; 2]);
    let attached = draw.iter().find(|b| b.meta[0] == root as f32).unwrap();
    assert_eq!(attached.texture[3], 1.0);
    assert_eq!(attached.texture[2], 0.44);
    let loose: Vec<_> = p.props.iter().filter(|p| !p.passable).collect();
    assert!(!loose.is_empty());
    for prop in loose {
        let b = draw.iter().find(|b| b.meta[0] == prop.id as f32).unwrap();
        assert_eq!(b.texture[3], 0.0);
        assert_eq!(b.texture[2], 1.0);
    }
}
