use strata_native::{
    leaf_water::{LeafWater, Sample},
    simulation::Grain,
    world::World,
};
fn pond(gpu: bool) -> World {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..3 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.water_on_gpu = gpu;
            for y in 0..128 {
                if (150..230).contains(&(cy * 128 + y)) {
                    for x in 0..128 {
                        c.water[y as usize * 128 + x] = 1.0;
                    }
                }
            }
            w.chunks.insert((cx, cy), c);
        }
    }
    w
}
fn grain(seed: u32) -> Grain {
    Grain {
        x: 150.5,
        y: 149.2,
        vx: 20.0,
        vy: 40.0,
        ember: 0.0,
        burning: 0.0,
        color: 0x65a240,
        seed,
        mat: 14,
    }
}
fn signature(gpu: bool, dry_cycle: bool) -> u64 {
    let w = pond(gpu);
    let mut h = 0xcbf29ce484222325u64;
    for seed in [1, 100, 987] {
        let mut water = LeafWater::default();
        let mut g = grain(seed);
        for tick in 0..600 {
            if dry_cycle && tick == 250 {
                g.y = 100.0;
            }
            if dry_cycle && tick == 330 {
                g.y = 149.2;
            }
            if gpu && tick % 3 == 0 && !(120..135).contains(&tick) {
                water.accept(Sample {
                    position: [g.x.floor() as i32, g.y.floor() as i32],
                    water: if dry_cycle && (250..330).contains(&tick) {
                        0.0
                    } else {
                        0.6
                    },
                    surface: if dry_cycle && (250..330).contains(&tick) {
                        -1.0
                    } else {
                        150.0 + (tick as f32 / 60.0).sin() * 0.3
                    },
                    flow: [12.0, -2.0],
                    tick,
                });
            }
            let dt = if (280..290).contains(&tick) {
                0.0
            } else if dry_cycle && tick % 3 == 0 {
                1.0 / 120.0
            } else {
                1.0 / 60.0
            };
            let wet = water.apply(&mut g, &w, 8.0, tick, dt);
            g.x += g.vx * dt;
            g.y += g.vy * dt;
            for value in [
                u32::from(wet),
                (g.x * 64.0).round() as i32 as u32,
                (g.y * 64.0).round() as i32 as u32,
                (g.vx * 64.0).round() as i32 as u32,
                (g.vy * 64.0).round() as i32 as u32,
                (g.ember * 1024.0).round() as i32 as u32,
            ] {
                for b in value.to_le_bytes() {
                    h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
                }
            }
        }
    }
    h
}
#[test]
fn waterlogging_trajectories_match_pre_transfer_scenes() {
    let actual = [
        signature(false, false),
        signature(true, false),
        signature(true, true),
    ];
    assert_eq!(
        actual,
        [
            16378672140000400066,
            11043651285238599570,
            8828172205258229860
        ]
    );
}

use strata_native::engine::surface_float::{Contact, Forcing, State, Variations};
fn previous(s: &mut State, c: Contact, f: Forcing, v: Variations) -> bool {
    if f.dt <= 0.0 {
        return c.is_wet();
    }
    if !c.is_wet() {
        s.wet_time = (s.wet_time - f.dt * 0.25).max(0.0);
        return false;
    }
    s.wet_time = (s.wet_time + f.dt).min(10.0);
    let hold = 2.0 + v.hold_unit * 2.5;
    let soak = ((s.wet_time - hold) / 2.0).clamp(0.0, 1.0);
    let drag = 1.0 - (-3.5 * f.dt).exp();
    s.vx += (c.flow_x.clamp(-80.0, 80.0) * 0.45 + f.wind * 0.035 - s.vx) * drag;
    if let Some(surface) = c.surface
        && soak == 0.0
    {
        let target = surface - 0.9 + (f.time * 2.0 + v.bob_phase).sin() * 0.08;
        s.y += (target - s.y) * (1.0 - (-20.0 * f.dt).exp());
        s.vy = 0.0;
    } else {
        s.vy = 1.0 + soak * 2.5 + v.sink_steps * 0.08;
    }
    true
}
fn bits(s: State) -> [u32; 4] {
    [s.y, s.vx, s.vy, s.wet_time].map(f32::to_bits)
}
#[test]
fn surface_evolution_is_bit_identical_to_the_previous_leaf_formula() {
    let p = strata_native::leaf_water_data::legacy();
    for seed in [0, 1, 72, 100, 987, 7919, u32::MAX] {
        let v = Variations {
            hold_unit: (seed % 101) as f32 / 100.0,
            bob_phase: (seed % 73) as f32,
            sink_steps: (seed % 11) as f32,
        };
        for wet_time in [0.0, 1.99, 2.1, 4.49, 7.0, 10.0] {
            for surface in [None, Some(150.0)] {
                for immersed in [false, true] {
                    for flow_x in [-200.0, 0.0, 60.0, 200.0] {
                        for time in [0.0, 1.3, 60.0] {
                            for dt in [0.0, 1.0 / 120.0, 1.0 / 60.0, 0.1] {
                                let c = Contact {
                                    surface,
                                    immersed,
                                    flow_x,
                                };
                                let f = Forcing {
                                    wind: 8.0,
                                    time,
                                    dt,
                                };
                                let mut a = State {
                                    y: 149.2,
                                    vx: 20.0,
                                    vy: 40.0,
                                    wet_time,
                                };
                                let mut b = a;
                                assert_eq!(previous(&mut a, c, f, v), p.step(&mut b, c, f, v));
                                assert_eq!(bits(a), bits(b));
                            }
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn engine_surface_support_accepts_an_arbitrary_profile_without_game_identity() {
    use strata_native::engine::surface_float::Profile;
    let p = Profile {
        drying_rate: 0.5,
        max_wet_time: 9.0,
        hold_time_base: 5.0,
        hold_time_spread: 0.0,
        saturation_time: 3.0,
        lateral_drag: 0.0,
        max_flow_speed: 0.0,
        flow_coupling: 0.0,
        wind_coupling: 0.0,
        surface_offset: 0.25,
        bob_angular_frequency: 0.0,
        bob_amplitude: 0.0,
        surface_relaxation: 0.0,
        sink_speed: 7.0,
        soaked_sink_increment: 2.0,
        sink_seed_step: 0.5,
    };
    assert!(p.valid());
    let mut s = State {
        y: -10.0,
        vx: 12.0,
        vy: 4.0,
        wet_time: 0.0,
    };
    let f = Forcing {
        wind: 0.0,
        time: 99.0,
        dt: 0.5,
    };
    let v = Variations {
        hold_unit: 0.0,
        bob_phase: 0.0,
        sink_steps: 4.0,
    };
    assert!(p.step(
        &mut s,
        Contact {
            surface: Some(-10.0),
            immersed: false,
            flow_x: 100.0
        },
        f,
        v
    ));
    assert_eq!(
        s,
        State {
            y: -10.0,
            vx: 12.0,
            vy: 0.0,
            wet_time: 0.5
        }
    );
    s.wet_time = 9.0;
    assert!(p.step(
        &mut s,
        Contact {
            surface: None,
            immersed: true,
            flow_x: 0.0
        },
        f,
        v
    ));
    assert_eq!(s.vy, 11.0);
    let before = s;
    assert!(p.step(
        &mut s,
        Contact {
            surface: None,
            immersed: true,
            flow_x: 0.0
        },
        Forcing { dt: 0.0, ..f },
        v
    ));
    assert_eq!(s, before);
    assert!(!p.step(
        &mut s,
        Contact {
            surface: None,
            immersed: false,
            flow_x: 0.0
        },
        f,
        v
    ));
    assert_eq!(s.wet_time, 8.75);
}
#[test]
fn leaf_water_catalog_supports_legacy_and_rejects_incomplete_or_unstable_parameters() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let original: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    let current = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let mut old = original.clone();
    old.as_object_mut().unwrap().remove("leaf_water");
    assert_eq!(
        current.leaf_water.data(),
        Catalog::parse(MATERIALS_JSON, &old.to_string())
            .unwrap()
            .leaf_water
            .data()
    );
    for (field, value) in [
        ("saturation_time", 0.0),
        ("lateral_drag", -1.0),
        ("max_wet_time", 3601.0),
        ("surface_offset", 1.6),
        ("flow_coupling", 4.1),
    ] {
        let mut v = original.clone();
        v["leaf_water"][field] = value.into();
        assert!(Catalog::parse(MATERIALS_JSON, &v.to_string()).is_err());
    }
    let mut v = original;
    v["leaf_water"] = serde_json::json!({"hold_time_base":3});
    assert!(Catalog::parse(MATERIALS_JSON, &v.to_string()).is_err());
    let mut p = strata_native::leaf_water_data::legacy();
    p.sink_speed = f32::NAN;
    assert!(strata_native::leaf_water_data::compile(p).is_err());
}
#[test]
fn external_leaf_water_profile_changes_actual_feedback_driven_sinking() {
    use strata_native::catalog;
    if let Some(root) = std::env::var_os("STRATA_LEAF_WATER_TEST") {
        catalog::initialize(Some(std::path::Path::new(&root))).unwrap();
        let mut w = pond(true);
        for c in w.chunks.values_mut() {
            c.water.fill(0.0);
        }
        let mut water = LeafWater::default();
        let mut g = grain(1);
        assert!(!water.apply(&mut g, &w, 8.0, 10, 1.0 / 60.0));
        water.accept(Sample {
            position: [150, 149],
            water: 0.0,
            surface: 150.0,
            flow: [20.0, 0.0],
            tick: 10,
        });
        let y = g.y;
        assert!(water.apply(&mut g, &w, 8.0, 10, 1.0 / 60.0));
        assert_eq!(g.vy, 4.0);
        assert_eq!(g.y, y);
        assert_eq!(g.ember, (1.0_f32 / 60.0));
        let restored: Grain = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(g.ember, restored.ember);
        let before = [g.y, g.vx, g.vy, g.ember];
        assert!(!water.apply(&mut g, &w, 8.0, 20, 1.0 / 60.0));
        assert_eq!([g.y, g.vx, g.vy, g.ember], before);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(catalog::OBJECTS_JSON).unwrap();
    for (key, value) in [
        ("hold_time_base", 0.0),
        ("hold_time_spread", 0.0),
        ("saturation_time", 1.0),
        ("sink_speed", 4.0),
        ("soaked_sink_increment", 0.0),
        ("sink_seed_step", 0.0),
        ("flow_coupling", 0.0),
        ("wind_coupling", 0.0),
    ] {
        v["leaf_water"][key] = value.into();
    }
    std::fs::write(dir.path().join("objects.json"), v.to_string()).unwrap();
    std::fs::write(dir.path().join("materials.json"), catalog::MATERIALS_JSON).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "external_leaf_water_profile_changes_actual_feedback_driven_sinking",
            "--nocapture",
        ])
        .env("STRATA_LEAF_WATER_TEST", dir.path())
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
#[ignore = "manual isolated old/new surface evolution CPU timing"]
fn surface_float_cost() {
    let p = std::hint::black_box(strata_native::leaf_water_data::legacy());
    let seeds: Vec<_> = (0..24000_u32).map(|i| i.wrapping_mul(7919)).collect();
    let mut timings = [Vec::new(), Vec::new()];
    for sample in 0..10 {
        let mut final_states = [Vec::new(), Vec::new()];
        for side in if sample % 2 == 0 { [0, 1] } else { [1, 0] } {
            let mut states: Vec<_> = seeds
                .iter()
                .map(|seed| State {
                    y: 149.2,
                    vx: 20.0,
                    vy: 40.0,
                    wet_time: (seed % 600) as f32 / 60.0,
                })
                .collect();
            let start = std::time::Instant::now();
            for tick in 0..120 {
                for (s, &seed) in states.iter_mut().zip(&seeds) {
                    let seed = std::hint::black_box(seed);
                    let c = Contact {
                        surface: (seed % 7 != 0).then_some(150.0),
                        immersed: seed % 7 != 0,
                        flow_x: 12.0,
                    };
                    let f = Forcing {
                        wind: 8.0,
                        time: tick as f32 / 60.0,
                        dt: 1.0 / 60.0,
                    };
                    let v = Variations {
                        hold_unit: (seed % 101) as f32 / 100.0,
                        bob_phase: (seed % 73) as f32,
                        sink_steps: (seed % 11) as f32,
                    };
                    if side == 0 {
                        previous(s, c, f, v);
                    } else {
                        p.step(s, c, f, v);
                    }
                }
            }
            if sample > 0 {
                timings[side].push(start.elapsed().as_secs_f64() * 1000.0);
            }
            final_states[side] = states;
        }
        for (a, b) in final_states[0].iter().zip(&final_states[1]) {
            assert_eq!(bits(*a), bits(*b));
        }
    }
    for t in &mut timings {
        t.sort_by(f64::total_cmp);
    }
    eprintln!(
        "24k surface updates x120, nine alternating samples: legacy {:.3} ms; profile {:.3} ms",
        timings[0][4], timings[1][4]
    );
}
