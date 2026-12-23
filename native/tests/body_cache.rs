use strata_native::{
    body_cache::BodyPixelCache,
    fracture::Raster,
    physics::{MAX_BODY_PIXELS, Physics},
    vegetation::tree_raster,
};
fn upload(cache: &BodyPixelCache, gpu: &mut Vec<u32>) {
    for (offset, words) in &cache.uploads {
        gpu.resize(gpu.len().max(offset + words.len()), 0);
        gpu[*offset..offset + words.len()].copy_from_slice(words);
    }
}
#[test]
fn unchanged_art_has_zero_uploads_and_changes_keep_exact_texels() {
    let mut physics = Physics::new(0.0, 0.0);
    physics
        .make_tree(tree_raster(170, 260, 170, 137), [170.0, 260.0], false)
        .unwrap();
    let mut cache = BodyPixelCache::default();
    let mut gpu = Vec::new();
    for frame in 0..4 {
        if frame == 2 {
            let r = physics.props[0].raster.as_mut().unwrap();
            let i = r.cells.iter().position(|m| *m != 0).unwrap();
            r.cells[i] = 0;
            r.colors[i + 1] ^= 0x112233;
        }
        let (legacy, pixels) = physics.render_data([0.0; 2]);
        let cached = physics.render_data_cached([0.0; 2], &mut cache);
        if frame == 1 || frame == 3 {
            assert!(cache.uploads.is_empty());
        }
        if frame == 2 {
            assert!(!cache.uploads.is_empty());
        }
        upload(&cache, &mut gpu);
        for (a, b) in legacy.iter().zip(&cached) {
            let n = (a.art[1] * a.art[2]) as usize;
            assert_eq!(
                &pixels[a.art[0] as usize..a.art[0] as usize + n],
                &gpu[b.art[0] as usize..b.art[0] as usize + n]
            );
            let n = (a.skeleton[1] * a.skeleton[2] * 2.0) as usize;
            assert_eq!(
                &pixels[a.skeleton[0] as usize..a.skeleton[0] as usize + n],
                &gpu[b.skeleton[0] as usize..b.skeleton[0] as usize + n]
            );
            assert_eq!(a.pose, b.pose);
        }
    }
}
#[test]
fn arena_reset_resize_reuse_and_bone_motion_are_safe() {
    let mut c = BodyPixelCache::default();
    let mut r =
        Raster::from_full_voxels(&[strata_native::fracture::Voxel { x: 0, y: 0, mat: 2 }]).unwrap();
    c.begin_frame(1);
    c.raster(1, &r);
    c.begin_frame(0);
    c.raster(1, &r);
    assert!(c.uploads.is_empty());
    r.cells = vec![2; 32];
    r.width = 32;
    c.begin_frame(32);
    c.raster(1, &r);
    assert_eq!(c.uploads[0].1.len(), 32);
    c.begin_frame(MAX_BODY_PIXELS);
    assert_eq!(c.raster(1, &r), 0);
    c.grid(1, &[[1.0, 2.0]]);
    c.begin_frame(0);
    c.grid(1, &[[1.0, 3.0]]);
    assert_eq!(c.uploads.len(), 1);
    assert_eq!(c.uploads[0].1, vec![1f32.to_bits(), 3f32.to_bits()]);
    c.clear();
    c.begin_frame(32);
    assert_eq!(c.raster(1, &r), 0);
    assert_eq!(c.uploads.len(), 1);
}
#[test]
fn crowded_static_scene_eliminates_repeated_texture_traffic() {
    let mut p = Physics::new(0.0, 0.0);
    for i in 0..80 {
        p.make_tree(
            tree_raster(100 + i % 8 * 20, 280, 160, i as u32 + 1),
            [(100 + i % 8 * 20) as f32, 280.0],
            false,
        )
        .unwrap();
    }
    let mut c = BodyPixelCache::default();
    p.render_data_cached([0.0; 2], &mut c);
    let first: usize = c.uploads.iter().map(|(_, v)| v.len() * 4).sum();
    let start = std::time::Instant::now();
    for _ in 0..120 {
        p.render_data_cached([0.0; 2], &mut c);
        assert!(c.uploads.is_empty());
    }
    let cached = start.elapsed();
    let start = std::time::Instant::now();
    for _ in 0..120 {
        std::hint::black_box(p.render_data([0.0; 2]));
    }
    eprintln!(
        "80 trees: initial upload {first} bytes; unchanged frames 0 bytes; 120 cached frames {cached:?}, legacy {:?}",
        start.elapsed()
    );
    assert!(first > 100_000);
}
#[test]
fn screen_bins_cover_bounds_keep_order_and_reduce_candidates() {
    use bytemuck::Zeroable;
    use strata_native::{
        body_tiles::{BodyTiles, COLS, ROWS},
        physics::BodyInstance,
    };
    let mut bodies = Vec::new();
    for i in 0..200 {
        let mut b = BodyInstance::zeroed();
        b.pose = [
            (i % 20) as f32 * 20.0 + 5.0,
            (i / 20) as f32 * 28.0 + 5.0,
            1.0,
            0.0,
        ];
        b.meta = [i as f32, 6.0, 9.0, 0.0];
        bodies.push(b);
    }
    let mut tiles = BodyTiles::default();
    tiles.update(&bodies, [0.3, 0.7]);
    let mut candidates = 0;
    for y in 0..300 {
        for x in 0..400 {
            let header = (y / 16 * COLS + x / 16) * 2;
            let start = tiles.words[header] as usize;
            let count = tiles.words[header + 1] as usize;
            let bin = &tiles.words[start..start + count];
            assert!(bin.windows(2).all(|v| v[0] < v[1]));
            for (i, b) in bodies.iter().enumerate() {
                if (x as f32 + 0.5 - b.pose[0]).abs() <= b.meta[1]
                    && (y as f32 + 0.5 - b.pose[1]).abs() <= b.meta[2]
                {
                    assert!(bin.contains(&(i as u32)));
                }
            }
            candidates += count;
        }
    }
    assert!(candidates < 400 * 300 * bodies.len() / 10);
    tiles.update(&[], [1000.0, 1000.0]);
    assert_eq!(tiles.words.len(), COLS * ROWS * 2);
    assert!(tiles.words.as_chunks::<2>().0.iter().all(|h| h[1] == 0));
}

#[test]
fn changing_only_trunk_mask_updates_gpu_collisions_without_recoloring_art() {
    let mut r =
        Raster::from_full_voxels(&[strata_native::fracture::Voxel { x: 0, y: 0, mat: 8 }]).unwrap();
    r.colors = vec![0x805533];
    r.trunk = vec![1];
    let mut cache = BodyPixelCache::default();
    cache.raster(1, &r);
    cache.begin_frame(0);
    r.trunk[0] = 0;
    cache.raster(1, &r);
    assert_eq!(cache.uploads.len(), 1);
    let pixel = cache.uploads[0].1[0];
    assert_eq!(pixel & 31, 8);
    assert_eq!(pixel & 128, 128);
    assert_eq!(pixel >> 8, 0x805533);
}

#[test]
fn hidden_canopy_bridge_is_cached_and_invalidated_when_a_leaf_is_cut() {
    use strata_native::fracture::{Raster, Voxel};
    let mut r = Raster::from_full_voxels(
        &(0..41)
            .flat_map(|y| {
                (0..41).map(move |x| Voxel {
                    x,
                    y,
                    mat: if (19..22).contains(&x) { 8 } else { 14 },
                })
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = vec![0x805533; r.cells.len()];
    let mut cache = BodyPixelCache::default();
    cache.raster(1, &r);
    let index = 20 * 41 + 20;
    let word = cache.uploads[0].1[index];
    assert_eq!(word & 31, 8);
    assert_eq!((word >> 5) & 3, 1);
    assert_eq!(word >> 8, 0x805533);
    cache.begin_frame(0);
    cache.raster(1, &r);
    assert!(cache.uploads.is_empty());
    r.cells[20 * 41 + 18] = 0;
    cache.raster(1, &r);
    assert_eq!(cache.uploads.len(), 1);
    assert_eq!((cache.uploads[0].1[index] >> 5) & 3, 0);
}
