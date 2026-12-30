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
    let mut rates = ParticleRates::new(dt);
    for _ in 0..120 {
        rates.update_dt(dt);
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

#[test]
#[ignore = "manual isolated old-cache versus data-cache CPU timing"]
fn data_cache_matches_the_previous_cached_hot_path_cost() {
    struct Previous {
        air: [f32; 16],
        floor: [f32; 16],
        dt: f32,
    }
    impl Previous {
        fn new(dt: f32) -> Self {
            let mut air = [1.0 - (-0.6 * dt).exp(); 16];
            for (m, d) in [(3, 1.0), (4, 0.22), (5, 0.55), (7, 0.25), (11, 3.0)] {
                air[m] = 1.0 - (-d * dt).exp();
            }
            let mut floor = [(-12.0 * dt).exp(); 16];
            for (m, f) in [(3, 5.0), (4, 9.0), (7, 20.0), (14, 8.0)] {
                floor[m] = (-f * dt).exp();
            }
            Self { air, floor, dt }
        }
        #[inline]
        fn air(&self, m: u8, d: f32) -> f32 {
            if m == 14 {
                1.0 - (-d * self.dt).exp()
            } else {
                self.air[usize::from(m).min(15)]
            }
        }
        #[inline]
        fn floor(&self, m: u8) -> f32 {
            self.floor[usize::from(m).min(15)]
        }
    }
    let materials: Vec<_> = (0..24000).map(|i| [3, 4, 5, 7, 11][i % 5]).collect();
    let dt = std::hint::black_box(1.0 / 60.0);
    let mut before = Vec::new();
    let mut after = Vec::new();
    for sample in 0..10 {
        let mut sums = [0.0_f32; 2];
        for side in if sample % 2 == 0 { [0, 1] } else { [1, 0] } {
            let mut rates = ParticleRates::new(dt);
            let start = std::time::Instant::now();
            for _ in 0..120 {
                if side == 0 {
                    let r = Previous::new(std::hint::black_box(dt));
                    for &m in &materials {
                        sums[side] += r.air(std::hint::black_box(m), 2.1) + r.floor(m);
                    }
                } else {
                    rates.update_dt(std::hint::black_box(dt));
                    for &m in &materials {
                        sums[side] += rates.air(std::hint::black_box(m), 2.1) + rates.floor(m);
                    }
                }
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            if sample > 0 {
                if side == 0 {
                    before.push(ms)
                } else {
                    after.push(ms)
                }
            }
        }
        assert_eq!(sums[0].to_bits(), sums[1].to_bits());
    }
    before.sort_by(f64::total_cmp);
    after.sort_by(f64::total_cmp);
    eprintln!(
        "24k particles x120 ticks, alternating order, 9 measured samples: previous cache median {:.3} ms, data cache {:.3} ms",
        before[4], after[4]
    );
}
