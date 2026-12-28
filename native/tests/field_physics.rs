use strata_native::{
    engine::fields::{Channel, RadialSource},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    save::Snapshot,
    simulation::{Grain, Input, Player, Simulation},
    world::World,
};
fn source() -> RadialSource {
    RadialSource {
        id: 1,
        position: [300.0, 80.0],
        radius: 256.0,
        core_radius: 8.0,
        strength: 800.0,
        channel: Channel::Acceleration,
        owner: None,
    }
}
fn world() -> World {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            w.chunks.insert((x, y), c);
        }
    }
    w
}
fn tick(p: &mut Physics, w: &World, n: u64) {
    let mut player = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    p.step(
        w,
        &mut player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: n,
            dt: 1.0 / 60.0,
        },
    );
}
#[test]
fn force_scales_with_mass_and_empty_field_path_is_unchanged() {
    let w = world();
    let mut a = Physics::new(20.0, 20.0);
    let mut b = Physics::new(20.0, 20.0);
    a.spawn(BodyKind::Crate, 120.0, 80.0).unwrap();
    b.spawn(BodyKind::Crate, 120.0, 80.0).unwrap();
    b.fields
        .replace(vec![RadialSource {
            strength: 0.0,
            ..source()
        }])
        .unwrap();
    tick(&mut a, &w, 1);
    tick(&mut b, &w, 1);
    assert_eq!(
        a.scene.bodies[a.props[0].handle].translation(),
        b.scene.bodies[b.props[0].handle].translation()
    );
    let mut heavy = Physics::new(20.0, 20.0);
    heavy.spawn(BodyKind::Rock, 120.0, 80.0).unwrap();
    heavy.fields.replace(vec![source()]).unwrap();
    a.fields.replace(vec![source()]).unwrap();
    // Compare the first loaded step, without external contact or inherited velocity.
    a.scene.bodies[a.props[0].handle].set_linvel(rapier2d::prelude::Vector::ZERO, true);
    tick(&mut a, &w, 2);
    tick(&mut heavy, &w, 1);
    let av = a.scene.bodies[a.props[0].handle].linvel().x;
    let hv = heavy.scene.bodies[heavy.props[0].handle].linvel().x;
    assert!(
        av > 0.0 && (av - hv).abs() < 0.0001,
        "same acceleration: {av} vs {hv}"
    );
}
#[test]
fn supported_body_sleeps_under_constant_load_and_wakes_when_field_changes() {
    let mut w = world();
    for x in 0..400 {
        w.set(x, 200, 2);
    }
    let mut p = Physics::new(20.0, 20.0);
    p.spawn(BodyKind::Crate, 150.0, 180.0).unwrap();
    p.fields
        .replace(vec![RadialSource {
            position: [150.0, 260.0],
            ..source()
        }])
        .unwrap();
    for n in 1..=600 {
        tick(&mut p, &w, n);
    }
    let h = p.props[0].handle;
    assert!(
        p.scene.bodies[h].is_sleeping(),
        "steady load must not continually wake the crate"
    );
    p.fields
        .replace(vec![RadialSource {
            position: [320.0, 120.0],
            ..source()
        }])
        .unwrap();
    tick(&mut p, &w, 601);
    assert!(!p.scene.bodies[h].is_sleeping());
    assert!(p.scene.bodies[h].linvel().x > 0.0);
}
#[test]
fn removed_load_clears_force_and_disabled_body_is_not_accelerated() {
    let w = world();
    let mut p = Physics::new(20.0, 20.0);
    p.spawn(BodyKind::Crate, 150.0, 80.0).unwrap();
    p.fields.replace(vec![source()]).unwrap();
    tick(&mut p, &w, 1);
    let h = p.props[0].handle;
    assert!(p.scene.bodies[h].user_force().x > 0.0);
    p.fields.replace(vec![]).unwrap();
    tick(&mut p, &w, 2);
    assert_eq!(p.scene.bodies[h].user_force().x, 0.0);
    p.props[0].physics_enabled = false;
    p.fields.replace(vec![source()]).unwrap();
    tick(&mut p, &w, 3);
    assert!(!p.scene.bodies[h].is_enabled());
    assert_eq!(p.scene.bodies[h].user_force().x, 0.0);
}
#[test]
fn sources_roundtrip_old_saves_default_empty_and_bad_sources_fail_load() {
    let mut s = Simulation::new(137);
    s.physics.fields.replace(vec![source()]).unwrap();
    let saved = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(&saved).unwrap();
    let loaded = saved.restore().unwrap();
    assert_eq!(loaded.physics.fields.sources(), &[source()]);
    json["field_sources"][0]["radius"] = (-1).into();
    assert!(
        serde_json::from_value::<Snapshot>(json.clone())
            .unwrap()
            .restore()
            .is_err()
    );
    json.as_object_mut().unwrap().remove("field_sources");
    assert!(
        serde_json::from_value::<Snapshot>(json)
            .unwrap()
            .restore()
            .unwrap()
            .physics
            .fields
            .is_empty()
    );
}
#[test]
fn magnetic_field_moves_only_responding_free_grain_without_gpu_readback() {
    let mut s = Simulation::new(137);
    s.world = world();
    s.physics = Physics::new(20.0, 20.0);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    s.physics
        .fields
        .replace(vec![RadialSource {
            channel: Channel::Magnetic,
            ..source()
        }])
        .unwrap();
    for mat in [20, 2] {
        s.grains.push(Grain {
            x: 150.0,
            y: 80.0,
            vx: 0.0,
            vy: 0.0,
            mat,
            seed: 17,
            color: 0,
            ember: 0.0,
            burning: 0.0,
        });
    }
    s.step(&Input::default(), [200.0, 80.0], 1.0 / 60.0);
    let metal = s.grains.iter().find(|g| g.mat == 20).unwrap();
    let stone = s.grains.iter().find(|g| g.mat == 2).unwrap();
    assert!(
        metal.vx > 1.0 && metal.x > stone.x,
        "metal vx {} vs {}",
        metal.vx,
        stone.vx
    );
    assert_eq!(stone.vx, 0.0);
    assert!(metal.y < 200.0 && stone.y < 200.0);
    assert_eq!(s.physics.scene.gravity.y, 1200.0 / PX);
}

#[test]
fn rigid_raster_responds_to_its_material_not_its_body_kind() {
    let w = world();
    let mut speeds = Vec::new();
    for mat in [20, 2] {
        let mut p = Physics::new(20.0, 20.0);
        let raster = strata_native::fracture::Raster {
            width: 8,
            height: 8,
            origin: [140, 80],
            cells: vec![mat; 64],
            colors: vec![],
            trunk: vec![],
        };
        p.spawn_raster(raster).unwrap();
        p.fields
            .replace(vec![RadialSource {
                channel: Channel::Magnetic,
                ..source()
            }])
            .unwrap();
        tick(&mut p, &w, 1);
        speeds.push(p.scene.bodies[p.props[0].handle].linvel().x);
    }
    assert!(speeds[0] > 0.0);
    assert_eq!(speeds[1], 0.0);
}

#[test]
fn restoring_registry_preserves_supported_sleep_and_snapshot_sleep_flag() {
    let mut s = Simulation::new(137);
    s.world = world();
    s.physics = Physics::new(20.0, 20.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    for x in 0..400 {
        s.world.set(x, 200, 2);
    }
    s.physics.spawn(BodyKind::Crate, 150.0, 180.0).unwrap();
    s.physics
        .fields
        .replace(vec![RadialSource {
            position: [150.0, 260.0],
            ..source()
        }])
        .unwrap();
    for n in 1..=600 {
        tick(&mut s.physics, &s.world, n);
    }
    assert!(s.physics.scene.bodies[s.physics.props[0].handle].is_sleeping());
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert!(restored.physics.scene.bodies[restored.physics.props[0].handle].is_sleeping());
    tick(&mut restored.physics, &restored.world, 601);
    assert!(restored.physics.scene.bodies[restored.physics.props[0].handle].is_sleeping());
}

#[test]
fn saving_before_applying_a_new_field_or_flow_does_not_freeze_its_target() {
    for flow in [false, true] {
        let mut s = Simulation::new(137);
        s.world = world();
        s.physics = Physics::new(20.0, 20.0);
        s.camera = [0.0; 2];
        s.free_camera = true;
        for x in 0..400 {
            s.world.set(x, 200, 2);
        }
        s.physics.spawn(BodyKind::Crate, 150.0, 180.0).unwrap();
        for n in 1..=300 {
            tick(&mut s.physics, &s.world, n);
        }
        assert!(s.physics.scene.bodies[s.physics.props[0].handle].is_sleeping());
        if flow {
            s.physics
                .flows
                .replace(vec![strata_native::engine::flows::FlowSource {
                    id: 1,
                    position: [150.0, 120.0],
                    radius: 300.0,
                    velocity: [1000.0, 0.0],
                    influence: 1.0,
                    owner: None,
                }])
                .unwrap();
        } else {
            s.physics
                .fields
                .replace(vec![RadialSource {
                    position: [150.0, 120.0],
                    strength: 6000.0,
                    ..source()
                }])
                .unwrap();
        }
        // Save with the new registry, before any physics tick has observed it.
        let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
        let h = restored.physics.props[0].handle;
        assert!(
            !restored.physics.scene.bodies[h].is_sleeping(),
            "pending flow={flow} was swallowed"
        );
        tick(&mut restored.physics, &restored.world, 301);
        assert!(!restored.physics.scene.bodies[h].is_sleeping());
        let force = restored.physics.scene.bodies[h].user_force();
        if flow {
            assert!(force.x > 0.0);
        } else {
            assert!(force.y < 0.0);
        }
    }
}
