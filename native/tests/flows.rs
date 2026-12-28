use strata_native::{
    engine::flows::{FlowResponse, FlowSample, FlowSource, Flows},
    engine::material::{MaterialProfile, ResponseMass},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    save::Snapshot,
    simulation::{Grain, Input, Player, Simulation},
    world::World,
};
fn flow(id: u32) -> FlowSource {
    FlowSource {
        id,
        position: [150.0, 120.0],
        radius: 300.0,
        velocity: [200.0, 0.0],
        influence: 1.0,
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
fn implicit_drag_never_overshoots_and_stops_at_relative_rest() {
    let sample = FlowSample {
        velocity: [100.0, -20.0],
        coverage: 1.0,
    };
    for k in [0.0, 0.01, 1.0, 60.0, 100000.0] {
        let v = [-200.0, 400.0];
        let d = sample.delta_velocity(v, k);
        assert!((v[0] + d[0]) >= -200.0 && (v[0] + d[0]) <= 100.001);
        assert!((v[1] + d[1]) >= -20.001 && (v[1] + d[1]) <= 400.0);
    }
    assert_eq!(sample.delta_velocity(sample.velocity, 60.0), [0.0; 2]);
    assert!(!FlowResponse { linear_drag: -1.0 }.valid());
}
#[test]
fn overlapping_flows_blend_velocities_and_compile_coincident_geometry() {
    let mut f = Flows::default();
    f.replace((1..=128).map(flow).collect()).unwrap();
    assert_eq!(f.compiled_count(), 1);
    assert_eq!(
        f.sample([150.0, 120.0], None),
        FlowSample {
            velocity: [200.0, 0.0],
            coverage: 1.0
        }
    );
    assert_eq!(f.sample([451.0, 120.0], None), FlowSample::default());
    f.replace(vec![
        flow(1),
        FlowSource {
            velocity: [-200.0, 0.0],
            ..flow(2)
        },
    ])
    .unwrap();
    assert_eq!(
        f.sample([150.0, 120.0], None),
        FlowSample {
            velocity: [0.0; 2],
            coverage: 1.0
        }
    );
    f.replace(vec![FlowSource {
        owner: Some(7),
        ..flow(1)
    }])
    .unwrap();
    assert_eq!(f.sample([150.0, 120.0], Some(7)), FlowSample::default());
    let revision = f.revision();
    assert!(
        f.replace(vec![FlowSource {
            radius: -1.0,
            ..flow(1)
        }])
        .is_err()
    );
    assert_eq!(f.revision(), revision);
    assert_eq!(f.sources().len(), 1);
}
#[test]
fn composition_drag_is_mass_weighted_and_removed_incrementally() {
    let mut c = ResponseMass::default();
    let p = MaterialProfile {
        flow_response: FlowResponse { linear_drag: 10.0 },
        ..Default::default()
    };
    c.add_profile(3.0, &p);
    c.add_profile(1.0, &MaterialProfile::default());
    assert_eq!(c.flow_response().linear_drag, 7.5);
    c.add_profile(-2.0, &p);
    assert_eq!(c.flow_response().linear_drag, 5.0);
}
#[test]
fn heavier_same_shape_body_and_larger_objects_resist_the_same_flow_more() {
    let w = world();
    let mut velocities = Vec::new();
    for (size, extra_mass) in [(16.0, 0.0), (16.0, 90.0), (32.0, 0.0)] {
        let mut p = Physics::new(20.0, 20.0);
        p.spawn_custom(BodyKind::Crate, 150.0, 100.0, [size, size])
            .unwrap();
        let h = p.props[0].handle;
        if extra_mass > 0.0 {
            p.scene.bodies[h].set_additional_mass(extra_mass, true);
            p.scene.bodies[h].recompute_mass_properties_from_colliders(&p.scene.colliders);
        }
        p.flows.replace(vec![flow(1)]).unwrap();
        tick(&mut p, &w, 1);
        velocities.push(p.scene.bodies[h].linvel().x * PX);
    }
    assert!(velocities[0] > 0.0);
    assert!(velocities[1] < velocities[0] * 0.2);
    assert!(velocities[2] < velocities[0] * 0.6);
}
#[test]
fn constant_supported_flow_can_sleep_and_changes_wake_then_clear_force() {
    let mut w = world();
    for x in 0..400 {
        w.set(x, 220, 2);
    }
    let mut p = Physics::new(20.0, 20.0);
    p.spawn(BodyKind::Crate, 150.0, 200.0).unwrap();
    p.flows
        .replace(vec![FlowSource {
            velocity: [10.0, 0.0],
            ..flow(1)
        }])
        .unwrap();
    for n in 1..=600 {
        tick(&mut p, &w, n);
    }
    let h = p.props[0].handle;
    assert!(p.scene.bodies[h].is_sleeping());
    // Isolate restoring the load cache from rebuilding terrain contacts, which
    // Rapier may legitimately wake when new fixed colliders are inserted.
    p.restore_flow_sources(p.flows.sources().to_vec()).unwrap();
    tick(&mut p, &w, 600);
    assert!(p.scene.bodies[h].is_sleeping());
    p.flows
        .replace(vec![FlowSource {
            velocity: [-1000.0, -1000.0],
            ..flow(1)
        }])
        .unwrap();
    tick(&mut p, &w, 601);
    assert!(!p.scene.bodies[h].is_sleeping());
    assert!(p.scene.bodies[h].linvel().x < 0.0);
    p.flows.replace(vec![]).unwrap();
    tick(&mut p, &w, 602);
    assert_eq!(p.scene.bodies[h].user_force().x, 0.0);
}
#[test]
fn light_material_particles_respond_more_and_sources_survive_save() {
    let mut s = Simulation::new(137);
    s.world = world();
    s.physics = Physics::new(20.0, 20.0);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    s.physics.flows.replace(vec![flow(1)]).unwrap();
    for mat in [3, 2] {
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
    let sand = s.grains.iter().find(|g| g.mat == 3).unwrap();
    let stone = s.grains.iter().find(|g| g.mat == 2).unwrap();
    assert!(sand.vx > stone.vx * 4.0);
    let snapshot = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        snapshot.restore().unwrap().physics.flows.sources(),
        &[flow(1)]
    );
    json.as_object_mut().unwrap().remove("flow_sources");
    assert!(
        serde_json::from_value::<Snapshot>(json)
            .unwrap()
            .restore()
            .unwrap()
            .physics
            .flows
            .is_empty()
    );
}
