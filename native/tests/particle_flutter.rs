use strata_native::{
    physics::Physics,
    simulation::{Grain, Input, Simulation},
};
fn arena(wind: f32) -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(350.0, 20.0);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.weather.enabled = false;
    s.wind = wind;
    s.world.chunks.clear();
    for cy in 0..4 {
        for cx in 0..5 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        for y in 240..248 {
            s.world.set(x, y, 2);
        }
    }
    s.world.structural_changes.clear();
    for i in 0..48 {
        s.grains.push(Grain {
            x: 150.5 + (i % 12) as f32 * 8.0,
            y: 40.5 + (i / 12) as f32 * 13.0,
            vx: (i % 7) as f32 * 3.0 - 9.0,
            vy: (i % 9) as f32 - 12.0,
            mat: 14,
            seed: 123 + i * 7919,
            color: 0,
            burning: 0.0,
            ember: 0.0,
        });
    }
    s
}
fn signature(wind: f32, variable_step: bool) -> u64 {
    let mut s = arena(wind);
    let mut hash = 0xcbf29ce484222325u64;
    let mut word = |v: u32| {
        for b in v.to_le_bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
    };
    for tick in 0..300 {
        let dt = if variable_step && tick % 3 == 0 {
            1.0 / 120.0
        } else {
            1.0 / 60.0
        };
        s.step(&Input::default(), [200.0, 100.0], dt);
        word(s.grains.len() as u32);
        for g in &s.grains {
            word(g.seed);
            for v in [g.x, g.y, g.vx, g.vy] {
                word((v * 64.0).round() as i32 as u32);
            }
        }
    }
    let mut keys: Vec<_> = s.world.chunks.iter().map(|(&k, _)| k).collect();
    keys.sort();
    for k in keys {
        let c = &s.world.chunks[&k];
        for &mat in &c.cells {
            word(u32::from(mat));
        }
    }
    hash
}
#[test]
fn leaf_trajectories_and_deposition_match_the_pre_transfer_scenes() {
    let actual = [
        signature(0.0, false),
        signature(-25.0, false),
        signature(35.0, true),
    ];
    assert_eq!(
        actual,
        [
            4817391294158079586,
            4574770735618495196,
            17279986310754258907
        ]
    );
}

fn random(seed: u32) -> [f32; 5] {
    [7, 11, 13, 17, 19]
        .map(|salt| strata_native::noise::Noise(seed).hash(salt, 71) as f32 / u32::MAX as f32)
}
fn previous(time: f32, dt: f32, r: [f32; 5]) -> [f32; 3] {
    let phase = r[1] * std::f32::consts::TAU;
    [
        1.3 + r[0] * 1.4,
        (time * (2.3 + r[2] * 3.0) + phase).sin() * (16.0 + r[3] * 24.0),
        (time * (3.1 + r[4] * 2.0) + phase).cos() * 24.0 * dt,
    ]
}
#[test]
fn default_flutter_math_preserves_every_component_bit_for_seed_time_and_dt() {
    let p = strata_native::particle_flutter_data::legacy(14)
        .compile()
        .unwrap()
        .unwrap();
    for seed in 0..4096 {
        let r = random(seed * 7919);
        for time in [0.0, 1.0 / 60.0, 1.3, 60.0, 10000.0] {
            for dt in [0.0, 1.0 / 120.0, 1.0 / 60.0, 0.1] {
                let expected = previous(time, dt, r);
                let s = p.sample(time, dt, r);
                assert_eq!(
                    [
                        s.air_drag,
                        s.lateral_air_velocity,
                        s.vertical_delta_velocity
                    ]
                    .map(f32::to_bits),
                    expected.map(f32::to_bits)
                );
            }
        }
    }
}
#[test]
fn engine_flutter_is_parameterized_without_game_data_or_material_identity() {
    use strata_native::engine::flutter::{FlutterProfile, Variation};
    let p = FlutterProfile {
        air_drag: Variation {
            base: 5.0,
            spread: 2.0,
        },
        lateral_angular_frequency: Variation {
            base: 0.0,
            spread: 0.0,
        },
        lateral_air_speed: Variation {
            base: 7.0,
            spread: 3.0,
        },
        vertical_angular_frequency: Variation {
            base: 0.0,
            spread: 0.0,
        },
        vertical_acceleration: 12.0,
    };
    assert!(p.valid());
    let s = p.sample(99.0, 0.5, [0.5, 0.0, 0.5, 0.5, 0.5]);
    assert_eq!(s.air_drag, 6.0);
    assert_eq!(s.lateral_air_velocity, 0.0);
    assert_eq!(s.vertical_delta_velocity, 6.0);
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(
            !FlutterProfile {
                vertical_acceleration: bad,
                ..p
            }
            .valid()
        );
        assert!(
            !Variation {
                base: bad,
                spread: 0.0
            }
            .valid()
        );
    }
}
#[test]
fn flutter_catalog_is_optional_reorderable_explicitly_disabled_and_validated() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let original: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    let current = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let mut old = original.clone();
    for m in old["materials"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("particle_flutter");
    }
    old["materials"].as_array_mut().unwrap().reverse();
    let legacy = Catalog::parse(&old.to_string(), OBJECTS_JSON).unwrap();
    assert_eq!(
        current.particle_flutter_table(),
        legacy.particle_flutter_table()
    );
    let mut disabled = original.clone();
    disabled["materials"][14]["particle_flutter"] = serde_json::json!({"model":"disabled"});
    assert!(
        Catalog::parse(&disabled.to_string(), OBJECTS_JSON)
            .unwrap()
            .particle_flutter_table()[14]
            .is_none()
    );
    for bad in [
        serde_json::json!({"model":"unknown"}),
        serde_json::json!({"model":"harmonic"}),
        serde_json::json!({"model":"disabled","profile":{}}),
    ] {
        let mut v = original.clone();
        v["materials"][14]["particle_flutter"] = bad;
        assert!(Catalog::parse(&v.to_string(), OBJECTS_JSON).is_err());
    }
    for (field, key, value) in [
        ("air_drag", "spread", -1.0),
        ("lateral_angular_frequency", "base", 101.0),
        ("lateral_air_speed", "spread", 1001.0),
    ] {
        let mut v = original.clone();
        v["materials"][14]["particle_flutter"]["profile"][field][key] = value.into();
        assert!(Catalog::parse(&v.to_string(), OBJECTS_JSON).is_err());
    }
}
#[test]
fn external_flutter_runs_on_cpu_and_disabled_leaves_use_material_drag() {
    use strata_native::catalog;
    if let Some(root) = std::env::var_os("STRATA_FLUTTER_TEST") {
        catalog::initialize(Some(std::path::Path::new(&root))).unwrap();
        let mut s = arena(0.0);
        s.grains.clear();
        s.gpu_grains.enabled = true;
        s.gpu_grains.region = Some([0.0, 0.0, 400.0, 300.0]);
        let make = |mat, seed| Grain {
            x: 160.0,
            y: 40.0,
            vx: 60.0,
            vy: 0.0,
            mat,
            seed,
            color: 0,
            burning: 0.0,
            ember: 0.0,
        };
        s.grains.push(make(3, 987));
        assert!(
            !s.gpu_grains.eligible(&s.grains[0]),
            "GPU claimed unsupported flutter profile"
        );
        assert!(
            s.gpu_grains.eligible(&make(4, 988)),
            "unrelated GPU eligibility changed"
        );
        assert!(catalog::get().particle_flutter_table()[14].is_none());
        s.grains.push(make(14, 989));
        let dt = 1.0 / 60.0;
        s.step(&Input::default(), [200.0, 100.0], dt);
        assert_eq!(s.gpu_grains.leases.len(), 0);
        for (seed, drag) in [(987, 8.0_f32), (989, 0.6)] {
            let g = s.grains.iter().find(|g| g.seed == seed).unwrap();
            let expected = 60.0 + (0.0 - 60.0) * (1.0 - (-drag * dt).exp());
            assert_eq!(g.vx.to_bits(), expected.to_bits());
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(catalog::MATERIALS_JSON).unwrap();
    let mut profile = v["materials"][14]["particle_flutter"].clone();
    profile["profile"]["air_drag"] = serde_json::json!({"base":8,"spread":0});
    profile["profile"]["lateral_air_speed"] = serde_json::json!({"base":0,"spread":0});
    profile["profile"]["vertical_acceleration"] = 0.into();
    v["materials"][3]["particle_flutter"] = profile;
    v["materials"][14]["particle_flutter"] = serde_json::json!({"model":"disabled"});
    std::fs::write(dir.path().join("materials.json"), v.to_string()).unwrap();
    std::fs::write(dir.path().join("objects.json"), catalog::OBJECTS_JSON).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "external_flutter_runs_on_cpu_and_disabled_leaves_use_material_drag",
            "--nocapture",
        ])
        .env("STRATA_FLUTTER_TEST", dir.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
#[test]
#[ignore = "manual isolated legacy/data flutter CPU benchmark"]
fn flutter_cost() {
    let p = std::hint::black_box(
        strata_native::particle_flutter_data::legacy(14)
            .compile()
            .unwrap()
            .unwrap(),
    );
    let seeds: Vec<_> = (0..24000_u32).map(|i| i.wrapping_mul(7919)).collect();
    let mut timings = [Vec::new(), Vec::new()];
    for sample in 0..10 {
        let mut sums = [0.0_f32; 2];
        for side in if sample % 2 == 0 { [0, 1] } else { [1, 0] } {
            let start = std::time::Instant::now();
            for tick in 0..120 {
                for &seed in &seeds {
                    let r = random(std::hint::black_box(seed));
                    let time = tick as f32 / 60.0;
                    let data = if side == 0 {
                        previous(time, 1.0 / 60.0, r)
                    } else {
                        let s = p.sample(time, 1.0 / 60.0, r);
                        [
                            s.air_drag,
                            s.lateral_air_velocity,
                            s.vertical_delta_velocity,
                        ]
                    };
                    sums[side] += data[0] + data[1] + data[2];
                }
            }
            if sample > 0 {
                timings[side].push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        assert_eq!(sums[0].to_bits(), sums[1].to_bits());
    }
    for times in &mut timings {
        times.sort_by(f64::total_cmp);
    }
    eprintln!(
        "24k flutter evaluations x120, nine alternating samples: legacy {:.3} ms; data {:.3} ms",
        timings[0][4], timings[1][4]
    );
}
