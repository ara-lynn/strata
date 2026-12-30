use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
fn previous(id: u8) -> f32 {
    1.0 / match id {
        14 | 11 => 0.6,
        3 => 1.0,
        4 => 2.5,
        7 => 2.0,
        _ => 1.5,
    }
}
#[test]
fn frozen_blast_responses_preserve_all_256_previous_values_and_old_files() {
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let mut legacy: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    for m in legacy["materials"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("particle_blast_response");
    }
    legacy["materials"].as_array_mut().unwrap().reverse();
    let old = Catalog::parse(&legacy.to_string(), OBJECTS_JSON).unwrap();
    for id in 0..=255 {
        assert_eq!(
            c.particle_blast_responses()[id as usize].to_bits(),
            previous(id).to_bits(),
            "material {id}"
        );
        assert_eq!(
            old.particle_blast_responses()[id as usize].to_bits(),
            previous(id).to_bits(),
            "legacy material {id}"
        );
    }
}
#[test]
fn edited_responses_are_dense_and_invalid_data_is_rejected() {
    let original: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    for bad in [
        serde_json::json!(-1),
        serde_json::json!(16.01),
        serde_json::json!("fast"),
        serde_json::json!({"response":1}),
    ] {
        let mut v = original.clone();
        v["materials"][4]["particle_blast_response"] = bad;
        assert!(Catalog::parse(&v.to_string(), OBJECTS_JSON).is_err());
    }
    assert!(!strata_native::particle_blast_data::valid(f32::NAN));
    assert!(!strata_native::particle_blast_data::valid(f32::INFINITY));
    for response in [0.0, 1.25, 16.0] {
        let mut v = original.clone();
        v["materials"][4]["particle_blast_response"] = response.into();
        let c = Catalog::parse(&v.to_string(), OBJECTS_JSON).unwrap();
        assert_eq!(c.particle_blast_responses()[4], response as f32);
        assert_eq!(c.particle_blast_responses()[3], previous(3));
    }
}
#[test]
fn external_material_response_reaches_cpu_blast_and_late_gpu_correction() {
    use strata_native::{
        catalog,
        physics::Physics,
        simulation::{Grain, Simulation},
    };
    if let Some(root) = std::env::var_os("STRATA_PARTICLE_BLAST_TEST") {
        catalog::initialize(Some(std::path::Path::new(&root))).unwrap();
        let mut s = Simulation::new(137);
        s.physics = Physics::new(350.0, 20.0);
        s.world.chunks.clear();
        s.world.structural_changes.clear();
        for cy in 0..3 {
            for cx in 0..4 {
                let mut c = s.world.terrain.generate(cx, cy);
                c.cells.fill(0);
                c.water.fill(0.0);
                s.world.chunks.insert((cx, cy), c);
            }
        }
        let grain = || Grain {
            x: 160.0,
            y: 100.0,
            vx: 0.0,
            vy: 0.0,
            mat: 4,
            seed: 987,
            color: 0,
            burning: 0.0,
            ember: 0.0,
        };
        s.grains.push(grain());
        s.blast(150.0, 100.0, 10.0);
        let expected = (1.0_f32 - 10.0 / 30.0) * 140.0 * 1.25;
        let actual = s.grains.iter().find(|g| g.seed == 987).unwrap();
        assert_eq!(actual.vx.to_bits(), expected.to_bits());
        s.gpu_grains.history = vec![
            (8, [150.0, 100.0, 10.0, 140.0]),
            (10, [150.0, 100.0, 10.0, 140.0]),
        ];
        let mut late = grain();
        s.gpu_grains.late_impulses(&mut late, 8);
        assert_eq!(late.vx.to_bits(), expected.to_bits());
        let mut batch = grain();
        s.gpu_grains.late_impulses_with_response(
            &mut batch,
            8,
            catalog::get().particle_blast_responses()[4],
        );
        assert_eq!(late.vx.to_bits(), batch.vx.to_bits());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    v["materials"][4]["particle_blast_response"] = 1.25.into();
    std::fs::write(dir.path().join("materials.json"), v.to_string()).unwrap();
    std::fs::write(dir.path().join("objects.json"), OBJECTS_JSON).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "external_material_response_reaches_cpu_blast_and_late_gpu_correction",
            "--nocapture",
        ])
        .env("STRATA_PARTICLE_BLAST_TEST", dir.path())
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
#[ignore = "manual isolated response lookup CPU timing"]
fn response_lookup_cost() {
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    let table = c.particle_blast_responses();
    let ids: Vec<_> = (0..24000)
        .map(|i| [3, 4, 5, 7, 11, 14, 21, 200][i % 8])
        .collect();
    let mut timings = [Vec::new(), Vec::new()];
    for sample in 0..10 {
        let mut sums = [0.0_f32; 2];
        for side in if sample % 2 == 0 { [0, 1] } else { [1, 0] } {
            let start = std::time::Instant::now();
            for _ in 0..120 {
                for &id in &ids {
                    let id = std::hint::black_box(id);
                    sums[side] += if side == 0 {
                        previous(id)
                    } else {
                        table[id as usize]
                    };
                }
            }
            if sample > 0 {
                timings[side].push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        assert_eq!(sums[0].to_bits(), sums[1].to_bits());
    }
    for t in &mut timings {
        t.sort_by(f64::total_cmp);
    }
    eprintln!(
        "24k response lookups x120, 9 alternating samples: ID switch {:.3} ms; material table {:.3} ms",
        timings[0][4], timings[1][4]
    );
}
