use strata_native::engine::{
    field_tiles::{FieldTiles, HEADERS, REFERENCES, ROWS},
    fields::{Channel, Fields, RadialSource},
    material::FieldResponse,
};
fn sample(t: &FieldTiles, p: [f32; 2], response: f32) -> [f32; 2] {
    if !t.active {
        return [0.0; 2];
    }
    let bin = p.map(|v| (v.floor() as i32).div_euclid(128));
    let h = t.table[HEADERS + ((bin[1] - t.origin[1]) * 5 + bin[0] - t.origin[0]) as usize];
    let mut basis = [0.0; 4];
    for r in h[0] as usize..(h[0] + h[1]) as usize {
        let k = t.table[t.table[REFERENCES + r / 8][r % 8] as usize];
        let d = [k[0] - p[0], k[1] - p[1]];
        let r2 = d[0] * d[0] + d[1] * d[1];
        let edge = 1.0 - r2 / k[2];
        if edge > 0.0 {
            let a = k[4] * edge * edge / r2.sqrt().max(k[3]);
            let offset = if k[5] == 0.0 { 0 } else { 2 };
            for i in 0..2 {
                basis[offset + i] += d[i] * a;
            }
        }
    }
    let a = [
        basis[0] + basis[2] * response,
        basis[1] + basis[3] * response,
    ];
    let limit = (6000.0 / a[0].hypot(a[1]).max(0.000001)).min(1.0);
    a.map(|x| x * limit)
}
#[test]
fn packed_basis_matches_material_queries_across_signed_bins_and_responses() {
    let mut f = Fields::default();
    f.replace(
        (1..=128)
            .map(|i| RadialSource {
                id: i,
                position: [
                    (i % 16) as f32 * 70.0 - 350.0,
                    (i / 16) as f32 * 73.0 - 200.0,
                ],
                radius: 100.0,
                core_radius: 4.0,
                strength: if i % 3 == 0 { -6000.0 } else { 6000.0 },
                channel: if i % 2 == 0 {
                    Channel::Acceleration
                } else {
                    Channel::Magnetic
                },
                owner: Some(i % 3),
            })
            .collect(),
    )
    .unwrap();
    let mut t = FieldTiles::default();
    for origin in [
        [-192, -128],
        [-128, -64],
        [0, 0],
        [64, 64],
        [128, 128],
        [640, 512],
    ] {
        t.prepare(&f, origin);
        assert_eq!(t.table.len(), ROWS);
        for y in (origin[1]..origin[1] + 512).step_by(17) {
            for x in (origin[0]..origin[0] + 512).step_by(17) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                for magnetic in [0.0, 0.25, 1.0, 16.0] {
                    let expected = f.acceleration(p, FieldResponse { magnetic }, None);
                    let actual = sample(&t, p, magnetic);
                    for i in 0..2 {
                        assert!(
                            (actual[i] - expected[i]).abs() < 0.02,
                            "{p:?} {magnetic}: {actual:?}/{expected:?}"
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn empty_cancelled_and_distant_sources_disable_tiles_and_static_state_reuses_table() {
    let mut f = Fields::default();
    let mut t = FieldTiles::default();
    assert!(t.prepare(&f, [0; 2]));
    assert!(!t.active);
    assert!(t.table.is_empty());
    let source = RadialSource {
        id: 1,
        position: [200.0; 2],
        radius: 256.0,
        core_radius: 4.0,
        strength: 6000.0,
        channel: Channel::Acceleration,
        owner: None,
    };
    f.replace(vec![source]).unwrap();
    assert!(t.prepare(&f, [0; 2]));
    assert!(t.active);
    let data = t.table.clone();
    assert!(!t.prepare(&f, [64; 2]));
    assert_eq!(data, t.table);
    f.replace(vec![
        source,
        RadialSource {
            id: 2,
            strength: -6000.0,
            ..source
        },
    ])
    .unwrap();
    t.prepare(&f, [0; 2]);
    assert!(!t.active);
    f.replace(vec![RadialSource {
        position: [4000.0; 2],
        ..source
    }])
    .unwrap();
    t.prepare(&f, [0; 2]);
    assert!(!t.active);
}
#[test]
fn clamp_occurs_after_material_coupling_so_large_opposed_bases_can_cancel() {
    let mut f = Fields::default();
    f.replace(
        (1..=6)
            .map(|id| RadialSource {
                id,
                position: [64.5; 2],
                radius: 100.0,
                core_radius: 4.0,
                strength: if id <= 4 { 5000.0 } else { -5000.0 },
                channel: if id <= 4 {
                    Channel::Acceleration
                } else {
                    Channel::Magnetic
                },
                owner: None,
            })
            .collect(),
    )
    .unwrap();
    let mut t = FieldTiles::default();
    t.prepare(&f, [0; 2]);
    assert_eq!(sample(&t, [56.5, 64.5], 2.0), [0.0; 2]);
    assert_eq!(
        f.acceleration([56.5, 64.5], FieldResponse { magnetic: 2.0 }, None),
        [0.0; 2]
    );
}
