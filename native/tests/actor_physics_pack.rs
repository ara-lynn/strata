//! A separate process owns its custom startup pack; globals cannot affect other tests.
use std::path::Path;
use strata_native::{
    catalog,
    engine::fields::{Channel, RadialSource},
    game_data,
    kikimora::{Kikimoras, Kind},
    physics::{Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &p)
        } else {
            std::fs::copy(e.path(), p).unwrap();
        }
    }
}
#[test]
fn custom_actor_mass_gravity_and_response_reach_real_rapier_bodies() {
    let root = tempfile::tempdir().unwrap();
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../games/strata"),
        root.path(),
    );
    let path = root.path().join("actors.json");
    let mut data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    data["actors"][0]["physics"]["mass"] = 123.into();
    data["actors"][0]["physics"]["gravity_scale"] = 0.into();
    data["actors"][0]["physics"]["flow_resistance"] = 0.into();
    data["actors"][3]["physics"]["mass"] = 99.into();
    data["actors"][3]["physics"]["gravity_scale"] = 0.into();
    data["actors"][3]["physics"]["field_response"]["magnetic"] = 1.into();
    std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    game_data::initialize(Some(root.path()), None).unwrap();
    catalog::initialize(None).unwrap();
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((x, y), c);
        }
    }
    let mut p = Physics::new(100.0, 100.0);
    assert!((p.scene.bodies[p.player].mass() - 123.0).abs() < 0.001);
    p.fields
        .replace(vec![RadialSource {
            id: 1,
            position: [300.0, 110.0],
            radius: 400.0,
            core_radius: 8.0,
            strength: 1000.0,
            channel: Channel::Magnetic,
            owner: None,
        }])
        .unwrap();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Fox, [180.0, 100.0]).unwrap();
    k.entities[0].hurt = 1.0;
    k.before_physics(&w, &mut p, None, [0.0; 2], 1, 1.0 / 60.0);
    assert_eq!(k.entities[0].knockback, [0.0; 2]);
    let mut player = Player {
        x: 100.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    p.step(
        &w,
        &mut player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: false,
            tick: 1,
            dt: 1.0 / 60.0,
        },
    );
    assert_eq!(player.vx, 0.0);
    assert_eq!(player.vy, 0.0);
    assert!(
        p.scene
            .bodies
            .iter()
            .any(|(_, b)| b.user_data != 0 && b.linvel().x > 0.0)
    );
    assert!(
        p.scene
            .bodies
            .iter()
            .any(|(_, b)| b.user_data != 0 && (b.mass() - 99.0).abs() < 0.001)
    );
    p.fields.replace(vec![]).unwrap();
    p.flows
        .replace(vec![strata_native::engine::flows::FlowSource {
            id: 1,
            position: [150.0, 110.0],
            radius: 300.0,
            velocity: [200.0, 0.0],
            influence: 1.0,
            owner: None,
        }])
        .unwrap();
    p.step(
        &w,
        &mut player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: false,
            tick: 2,
            dt: 1.0 / 60.0,
        },
    );
    assert_eq!(
        player.vx, 0.0,
        "zero game-defined resistance must ignore local flow"
    );
}
