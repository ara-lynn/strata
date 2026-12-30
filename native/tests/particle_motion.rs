use strata_native::engine::particle_motion::{DampingProfile, RateCache};

#[test]
fn engine_cache_accepts_arbitrary_profiles_without_a_game_catalog() {
    let profiles = [
        DampingProfile {
            air_drag: 0.0,
            floor_drag: 0.0,
        },
        DampingProfile {
            air_drag: 2.75,
            floor_drag: 13.25,
        },
        DampingProfile {
            air_drag: 9.0,
            floor_drag: 4.5,
        },
    ];
    let mut cache = RateCache::new(&profiles, 1.0 / 60.0);
    for dt in [0.0, 1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.1] {
        cache.update_dt(&profiles, dt);
        assert!(
            !cache.update_dt(&profiles, dt),
            "unchanged dt rebuilt rates"
        );
        for (i, p) in profiles.iter().enumerate() {
            assert_eq!(
                cache.air(i, None).to_bits(),
                (1.0 - (-p.air_drag * dt).exp()).to_bits()
            );
            for instance_drag in [0.0_f32, 1.3, 2.7] {
                let drag = instance_drag;
                assert_eq!(
                    cache.air(i, Some(instance_drag)).to_bits(),
                    (1.0 - (-drag * dt).exp()).to_bits()
                );
                assert_eq!(
                    cache.floor(i).to_bits(),
                    (-p.floor_drag * dt).exp().to_bits()
                );
            }
        }
    }
}

#[test]
fn engine_rejects_invalid_damping_properties() {
    let p = DampingProfile {
        air_drag: 1.0,
        floor_drag: 2.0,
    };
    assert!(p.valid());
    for value in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(
            !DampingProfile {
                air_drag: value,
                ..p
            }
            .valid()
        );
        assert!(
            !DampingProfile {
                floor_drag: value,
                ..p
            }
            .valid()
        );
    }
}

fn parsed(value: &serde_json::Value) -> anyhow::Result<strata_native::catalog::Catalog> {
    strata_native::catalog::Catalog::parse(&value.to_string(), strata_native::catalog::OBJECTS_JSON)
}
#[test]
fn legacy_materials_and_reordered_catalogs_preserve_all_particle_rates() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let modern = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let mut legacy: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    for m in legacy["materials"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("particle_motion");
    }
    legacy["materials"].as_array_mut().unwrap().reverse();
    let old = parsed(&legacy).unwrap();
    assert_eq!(modern.particle_motion_table(), old.particle_motion_table());
    for dt in [0.0, 1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.1] {
        let rates = RateCache::new(modern.particle_motion_table(), dt);
        for id in 0..256 {
            let drag = match id {
                3 => 1.0,
                4 => 0.22,
                5 => 0.55,
                7 => 0.25,
                11 => 3.0,
                _ => 0.6,
            };
            let floor = match id {
                3 => 5.0,
                4 => 9.0,
                7 => 20.0,
                14 => 8.0,
                _ => 12.0,
            };
            for instance_drag in [1.3, 1.7, 2.1, 2.7] {
                let air: f32 = if id == 14 { instance_drag } else { drag };
                assert_eq!(
                    rates.air(id, (id == 14).then_some(instance_drag)).to_bits(),
                    (1.0 - (-air * dt).exp()).to_bits()
                );
                assert_eq!(rates.floor(id).to_bits(), (-floor * dt).exp().to_bits());
            }
        }
    }
}
#[test]
fn material_motion_is_complete_bounded_and_compiles_to_dense_rates() {
    let original: serde_json::Value =
        serde_json::from_str(strata_native::catalog::MATERIALS_JSON).unwrap();
    for value in [
        serde_json::json!({"air_drag":1.0}),
        serde_json::json!({"air_drag":-1.0,"floor_drag":12.0}),
        serde_json::json!({"air_drag":1.0,"floor_drag":101.0}),
        serde_json::json!({"air_drag":1.0,"floor_drag":12.0,"typo":0}),
    ] {
        let mut bad = original.clone();
        bad["materials"][3]["particle_motion"] = value;
        assert!(parsed(&bad).is_err());
    }
    let mut edited = original;
    edited["materials"][3]["particle_motion"] =
        serde_json::json!({"air_drag":8.0,"floor_drag":17.0});
    let c = parsed(&edited).unwrap();
    let rates = RateCache::new(c.particle_motion_table(), 1.0 / 60.0);
    assert_eq!(
        rates.air(3, None).to_bits(),
        (1.0_f32 - (-8.0_f32 / 60.0).exp()).to_bits()
    );
    assert_eq!(rates.floor(3).to_bits(), (-17.0_f32 / 60.0).exp().to_bits());
}

#[test]
fn external_profile_changes_real_cpu_particle_transport() {
    use strata_native::{
        catalog,
        physics::Physics,
        simulation::{Grain, Input, Simulation},
    };
    if let Some(path) = std::env::var_os("STRATA_PARTICLE_PROFILE_TEST") {
        catalog::initialize(Some(std::path::Path::new(&path))).unwrap();
        let mut s = Simulation::new(137);
        s.physics = Physics::new(350.0, 20.0);
        s.physics.fields = Default::default();
        s.physics.flows = Default::default();
        s.free_camera = true;
        s.camera = [0.0; 2];
        s.weather.enabled = false;
        s.world.chunks.clear();
        for cy in 0..4 {
            for cx in 0..5 {
                let mut c = s.world.terrain.generate(cx, cy);
                c.cells.fill(0);
                c.water.fill(0.0);
                s.world.chunks.insert((cx, cy), c);
            }
        }
        s.grains.push(Grain {
            x: 80.0,
            y: 40.0,
            vx: 60.0,
            vy: 0.0,
            mat: 3,
            color: 0,
            seed: 987,
            burning: 0.0,
            ember: 0.0,
        });
        for dt in [1.0 / 60.0, 1.0 / 60.0, 1.0 / 30.0, 1.0 / 60.0] {
            let before = s.grains.iter().find(|g| g.seed == 987).unwrap().vx;
            s.step(&Input::default(), [200.0, 100.0], dt);
            let g = s.grains.iter().find(|g| g.seed == 987).unwrap();
            let expected = before + (s.wind - before) * (1.0 - (-8.0 * dt).exp());
            assert_eq!(g.vx.to_bits(), expected.to_bits());
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut m: serde_json::Value = serde_json::from_str(catalog::MATERIALS_JSON).unwrap();
    m["materials"][3]["particle_motion"]["air_drag"] = 8.0.into();
    std::fs::write(dir.path().join("materials.json"), m.to_string()).unwrap();
    std::fs::write(dir.path().join("objects.json"), catalog::OBJECTS_JSON).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "external_profile_changes_real_cpu_particle_transport",
            "--nocapture",
        ])
        .env("STRATA_PARTICLE_PROFILE_TEST", dir.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
