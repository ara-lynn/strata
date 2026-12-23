use strata_native::particle_rates::ParticleRates;
fn reference_air(mat: u8, leaf_drag: f32, dt: f32) -> f32 {
    let drag = match mat {
        14 => leaf_drag,
        11 => 3.0,
        3 => 1.0,
        4 => 0.22,
        5 => 0.55,
        7 => 0.25,
        _ => 0.6,
    };
    1.0 - (-drag * dt).exp()
}
fn reference_floor(mat: u8, dt: f32) -> f32 {
    let friction = match mat {
        14 => 8.0,
        3 => 5.0,
        4 => 9.0,
        7 => 20.0,
        _ => 12.0,
    };
    (-friction * dt).exp()
}
#[test]
fn cached_drag_is_bit_identical_for_all_materials_steps_and_leaf_seeds() {
    for dt in [0.0, 1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.1] {
        let rates = ParticleRates::new(dt);
        for mat in 0..=255 {
            for drag in [1.3, 1.7, 2.1, 2.7] {
                assert_eq!(
                    rates.air(mat, drag).to_bits(),
                    reference_air(mat, drag, dt).to_bits()
                );
                assert_eq!(
                    rates.floor(mat).to_bits(),
                    reference_floor(mat, dt).to_bits()
                );
            }
        }
    }
}
#[test]
fn cached_material_rates_throughput() {
    let materials: Vec<_> = (0..24000).map(|i| [3, 4, 5, 7, 11][i % 5]).collect();
    let dt = std::hint::black_box(1.0 / 60.0);
    let mut old_sum = 0.0;
    let start = std::time::Instant::now();
    for _ in 0..120 {
        for &mat in &materials {
            old_sum += reference_air(std::hint::black_box(mat), 2.1, dt) + reference_floor(mat, dt);
        }
    }
    let old = start.elapsed();
    let start = std::time::Instant::now();
    let mut new_sum = 0.0;
    for _ in 0..120 {
        let rates = ParticleRates::new(dt);
        for &mat in &materials {
            new_sum += rates.air(std::hint::black_box(mat), 2.1) + rates.floor(mat);
        }
    }
    assert_eq!(old_sum.to_bits(), new_sum.to_bits());
    eprintln!(
        "24000 material drag+friction calculations x120: reference {old:?}; cached {:?}",
        start.elapsed()
    );
}
