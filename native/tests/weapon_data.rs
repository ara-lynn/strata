use strata_native::weapon_data::BlastImpulseProfile;
#[test]
fn default_and_legacy_blast_curve_are_bit_identical_to_previous_balance() {
    let p = BlastImpulseProfile::default().compile().unwrap();
    for radius in [
        -1.0_f32, 0.0, 1.0, 2.6, 20.0, 21.99, 22.0, 32.0, 44.0, 48.0, 128.0, 10000.0,
    ] {
        assert_eq!(
            p.scale(radius).to_bits(),
            (radius / 22.0).clamp(1.0, 2.0).to_bits()
        );
    }
}
#[test]
fn invalid_blast_curve_cannot_reach_the_live_snapshot() {
    let p = BlastImpulseProfile::default();
    for radius in [0.0, -1.0, f32::NAN, f32::INFINITY, 4097.0] {
        assert!(
            BlastImpulseProfile {
                reference_radius: radius,
                ..p
            }
            .compile()
            .is_err()
        );
    }
    for range in [
        [2.0, 1.0],
        [-1.0, 2.0],
        [1.0, 17.0],
        [f32::NAN, 2.0],
        [1.0, f32::INFINITY],
    ] {
        assert!(
            BlastImpulseProfile {
                scale_range: range,
                ..p
            }
            .compile()
            .is_err()
        );
    }
}
#[test]
fn loaded_curve_reaches_grains_bodies_and_queued_gpu_impulses() {
    use strata_native::{
        game_data::{self, LiveData},
        physics::{BodyKind, Physics},
        simulation::{Grain, Simulation},
    };
    if let Some(root) = std::env::var_os("STRATA_BLAST_PROFILE_TEST") {
        game_data::initialize(Some(std::path::Path::new(&root)), None).unwrap();
        strata_native::catalog::initialize(None).unwrap();
        fn grain(seed: u32) -> Grain {
            Grain {
                x: 160.0,
                y: 100.0,
                vx: 0.0,
                vy: 0.0,
                mat: 3,
                seed,
                color: 0,
                burning: 0.0,
                ember: 0.0,
            }
        }
        fn scene() -> (Simulation, u32) {
            let mut s = Simulation::new(137);
            s.physics = Physics::new(350.0, 20.0);
            s.world.chunks.clear();
            for cy in 0..3 {
                for cx in 0..4 {
                    let mut c = s.world.terrain.generate(cx, cy);
                    c.cells.fill(0);
                    c.water.fill(0.0);
                    s.world.chunks.insert((cx, cy), c);
                }
            }
            s.world.structural_changes.clear();
            let id = s.physics.spawn(BodyKind::Crate, 170.0, 100.0).unwrap();
            s.physics
                .props
                .iter_mut()
                .find(|p| p.id == id)
                .unwrap()
                .destructible = false;
            s.grains.push(grain(987));
            s.gpu_grains.enroll(grain(988)).ok().unwrap();
            (s, id)
        }
        let old = game_data::live();
        assert_eq!(strata_native::weapons::blast_impulse(32.0), 2.0);
        let (mut a, id) = scene();
        a.blast(150.0, 100.0, 32.0);
        let g = a.grains.iter().find(|g| g.seed == 987).unwrap();
        let expected = (1.0_f32 - 10.0 / (32.0 * 3.0)) * 140.0 * 2.0;
        assert_eq!(g.vx.to_bits(), expected.to_bits());
        let h = a.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        assert!((a.physics.scene.bodies[h].linvel().x - 7.0).abs() < 0.00001);
        assert_eq!(a.gpu_grains.blasts[0][3], 280.0);
        let command = a.gpu_grains.blasts[0];
        let replacement = BlastImpulseProfile {
            reference_radius: 22.0,
            scale_range: [1.0, 1.0],
        }
        .compile()
        .unwrap();
        game_data::install_live(std::sync::Arc::new(LiveData {
            gravity_gun: old.gravity_gun,
            blast_impulse: replacement,
            effects: old.effects,
            atlases: old.atlases.clone(),
            atlas: old.atlas.clone(),
            weapons: old.weapons.clone(),
        }));
        let (mut b, id) = scene();
        b.blast(150.0, 100.0, 32.0);
        let g = b.grains.iter().find(|g| g.seed == 987).unwrap();
        assert_eq!(g.vx.to_bits(), (expected * 0.5).to_bits());
        let h = b.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        assert!((b.physics.scene.bodies[h].linvel().x - 3.5).abs() < 0.00001);
        assert_eq!(b.gpu_grains.blasts[0][3], 140.0);
        assert_eq!(a.gpu_grains.blasts[0], command);
        assert_eq!(a.gpu_grains.history[0].1, command);
        return;
    }
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let out = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy(&e.path(), &out);
            } else {
                std::fs::copy(e.path(), out).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    copy(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata"),
        dir.path(),
    );
    let path = dir.path().join("weapons.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["blast_impulse"]["scale_range"] = serde_json::json!([2.0, 2.0]);
    std::fs::write(path, v.to_string()).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "loaded_curve_reaches_grains_bodies_and_queued_gpu_impulses",
            "--nocapture",
        ])
        .env("STRATA_BLAST_PROFILE_TEST", dir.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
