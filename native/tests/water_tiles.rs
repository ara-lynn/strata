use bytemuck::Zeroable;
use strata_native::{
    physics::{BodyInstance, MAX_BODIES},
    water_tiles::{COLS, GPU_WORDS, ROWS, WaterTiles},
};
fn fixture(x: f32, y: f32, ex: f32, ey: f32) -> BodyInstance {
    let mut b = BodyInstance::zeroed();
    b.pose = [x, y, 1.0, 0.0];
    b.meta = [1.0, ex, ey, 0.0];
    b.shape = [ex * 2.0, ey * 2.0, 0.0, 0.0];
    b
}
#[test]
fn bins_cover_rotated_flexible_and_edge_bodies_without_changing_order() {
    let mut a = fixture(170.0, 140.0, 82.0, 93.0);
    a.flex_left = [0.2, 0.1, -0.3, 0.0];
    a.flex_right = [0.1, -0.2, 0.1, 1.0];
    let mut passable = fixture(160.0, 160.0, 200.0, 200.0);
    passable.meta[3] = 1.0;
    let bodies = vec![
        fixture(-2.0, 90.0, 8.0, 9.0),
        a,
        passable,
        fixture(446.0, 334.0, 16.0, 16.0),
    ];
    let mut tiles = WaterTiles::default();
    for origin in [[-32, -32], [0, 0], [96, 64]] {
        tiles.update(&bodies, origin);
        for row in 0..ROWS {
            for col in 0..COLS {
                let h = (row * COLS + col) * 2;
                let start = tiles.words[h] as usize;
                let n = tiles.words[h + 1] as usize;
                let candidates = &tiles.words[start..start + n];
                assert!(candidates.windows(2).all(|v| v[0] < v[1]));
                assert!(!candidates.contains(&2));
                for yy in 0..32 {
                    for xx in 0..32 {
                        let x = origin[0] as f32 + (col * 32 + xx) as f32 + 0.5;
                        let y = origin[1] as f32 + (row * 32 + yy) as f32 + 0.5;
                        for (i, b) in bodies.iter().enumerate() {
                            let flex = if b.flex_right[3] != 0.0 {
                                0.3 * b.shape[0] * 0.5
                            } else {
                                0.0
                            };
                            if b.meta[3] < 0.5
                                && (x - b.pose[0]).abs() <= b.meta[1] + flex + 2.0
                                && (y - b.pose[1]).abs() <= b.meta[2] + flex + 2.0
                            {
                                assert!(
                                    candidates.contains(&(i as u32)),
                                    "lost candidate at {x},{y}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    tiles.update(&[], [0, 0]);
    assert!(
        tiles
            .words
            .as_chunks::<2>()
            .0
            .iter()
            .take(COLS * ROWS)
            .all(|h| h[1] == 0)
    );
}
#[test]
fn maximum_overlap_fits_gpu_buffer_and_preserves_all_candidates() {
    let bodies = vec![fixture(256.0, 192.0, 1024.0, 1024.0); MAX_BODIES];
    let mut tiles = WaterTiles::default();
    tiles.update(&bodies, [0, 0]);
    assert!(tiles.words.len() <= GPU_WORDS);
    assert_eq!(tiles.words.len() % 4, 0);
    for i in 0..COLS * ROWS {
        assert_eq!(tiles.words[i * 2 + 1] as usize, MAX_BODIES);
    }
}
#[test]
fn compact_pair_mapping_matches_original_for_every_phase_and_window() {
    for origin in [-32, 0, 96, 1024] {
        for extent in [320, 352, 448] {
            for stride in [1, 4, 16] {
                for phase in [0, 1] {
                    let old: Vec<_> = (origin..origin + extent)
                        .filter(|&a| {
                            a >= 0
                                && (a + stride * phase) % (stride * 2) < stride
                                && a + stride < origin + extent
                        })
                        .collect();
                    let new: Vec<_> = (0..extent / 2)
                        .map(|i| origin + i + (i & !(stride - 1)) + stride * phase)
                        .filter(|&a| a >= 0 && a + stride < origin + extent)
                        .collect();
                    assert_eq!(old, new);
                }
            }
        }
    }
}
