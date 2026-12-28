use strata_native::engine::{
    flow_tiles::{FlowTiles, HEADERS, REFERENCES, ROWS},
    flows::{FlowSample, FlowSource, Flows},
};
fn sample(tiles: &FlowTiles, p: [f32; 2]) -> FlowSample {
    if !tiles.active {
        return Default::default();
    }
    let bin = p.map(|v| (v.floor() as i32).div_euclid(128));
    let b = [bin[0] - tiles.origin[0], bin[1] - tiles.origin[1]];
    let header = tiles.table[HEADERS + (b[1] * 5 + b[0]) as usize];
    let mut sum = [0.0; 2];
    let mut weight = 0.0;
    for r in header[0] as usize..(header[0] + header[1]) as usize {
        let k = tiles.table[tiles.table[REFERENCES + r / 8][r % 8] as usize];
        let d = [p[0] - k[0], p[1] - k[1]];
        let edge = 1.0 - (d[0] * d[0] + d[1] * d[1]) * k[2];
        if edge > 0.0 {
            let w = edge * edge;
            weight += w * k[3];
            sum[0] += w * k[4];
            sum[1] += w * k[5];
        }
    }
    if weight > 0.0 {
        FlowSample {
            velocity: sum.map(|v| v / weight),
            coverage: weight.min(1.0),
        }
    } else {
        Default::default()
    }
}
#[test]
fn packed_candidates_match_cpu_in_negative_bins_edges_and_rebases() {
    let mut flows = Flows::default();
    flows
        .replace(
            (1..=128)
                .map(|i| FlowSource {
                    id: i,
                    position: [
                        (i % 16) as f32 * 70.0 - 350.0,
                        (i / 16) as f32 * 73.0 - 200.0,
                    ],
                    radius: 70.0,
                    velocity: [120.0, (i % 3) as f32 * 15.0],
                    influence: 1.0,
                    owner: Some(i % 3),
                })
                .collect(),
        )
        .unwrap();
    let mut tiles = FlowTiles::default();
    for origin in [
        [-192, -128],
        [-128, -64],
        [0, 0],
        [64, 64],
        [128, 128],
        [640, 512],
    ] {
        tiles.prepare(&flows, origin);
        assert_eq!(tiles.table.len(), ROWS);
        for y in (origin[1]..origin[1] + 512).step_by(7) {
            for x in (origin[0]..origin[0] + 512).step_by(7) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let a = sample(&tiles, p);
                let b = flows.sample(p, None);
                assert_eq!(a, b, "packed field differs at {p:?}");
            }
        }
    }
}
#[test]
fn stable_window_reuses_table_and_empty_or_far_sources_disable_sampling() {
    let mut flows = Flows::default();
    let mut tiles = FlowTiles::default();
    assert!(tiles.prepare(&flows, [0; 2]));
    assert!(!tiles.active);
    assert!(tiles.table.is_empty());
    assert!(!tiles.prepare(&flows, [64; 2]));
    let source = FlowSource {
        id: 1,
        position: [250.0; 2],
        radius: 512.0,
        velocity: [100.0; 2],
        influence: 1.0,
        owner: None,
    };
    flows
        .replace(
            (1..=128)
                .map(|id| FlowSource {
                    id,
                    owner: Some(id),
                    ..source
                })
                .collect(),
        )
        .unwrap();
    assert!(tiles.prepare(&flows, [0; 2]));
    assert!(tiles.active);
    for i in 0..25 {
        assert_eq!(tiles.table[HEADERS + i][1], 128.0);
    }
    assert!(!tiles.prepare(&flows, [64; 2]));
    assert!(tiles.prepare(&flows, [128; 2]));
    assert!(tiles.prepare(&flows, [5000; 2]));
    assert!(!tiles.active);
    tiles.invalidate();
    assert!(tiles.prepare(&flows, [5000; 2]));
    flows.replace(vec![]).unwrap();
    assert!(tiles.prepare(&flows, [0; 2]));
    assert!(!tiles.active);
}
#[test]
fn exposed_rectangles_cover_exactly_new_pixels_without_overlap() {
    use strata_native::engine::flow_tiles::exposed_rects;
    for d in [
        [0, 0],
        [64, 0],
        [-64, 0],
        [0, 64],
        [0, -64],
        [64, 64],
        [-64, -64],
        [-192, 64],
        [700, 0],
        [0, -700],
        [511, -511],
    ] {
        let (rects, count) = exposed_rects(Some([0; 2]), d, false);
        for y in 0..512 {
            for x in 0..512 {
                let n = rects[..count]
                    .iter()
                    .filter(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
                    .count();
                let world = [x + d[0], y + d[1]];
                let exposed = world.iter().any(|&v| !(0..512).contains(&v));
                assert_eq!(n, usize::from(exposed), "{d:?} at {x},{y}");
            }
        }
    }
    assert_eq!(exposed_rects(Some([0; 2]), [0; 2], true).1, 1);
    let (r, n) = exposed_rects(Some([0; 2]), [64, 0], false);
    assert_eq!(n, 1);
    assert_eq!(r[0][2] * r[0][3], 512 * 64);
}
