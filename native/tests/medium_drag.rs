use strata_native::{
    engine::{flows::FlowSource, medium_drag::MediumDrag},
    physics::{BodyKind, FluidSample, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};

#[test]
fn relative_rest_and_small_observations_do_not_repeat_load_changes() {
    let mut drag = MediumDrag::default();
    for v in [0.2, -0.8, 0.9] {
        assert!(!drag.observe([v, 0.0], 1.0));
    }
    assert!(drag.observe([40.0, -10.0], 1.0));
    assert!(!drag.observe([40.7, -10.4], 1.0));
    assert_eq!(drag.relax([40.0, -10.0], [0.4, 0.6]), [40.0, -10.0]);
    assert!(drag.observe([41.2, -10.0], 1.0));
    assert!(!drag.observe([f32::NAN, 0.0], 1.0));
    assert!(drag.observe([0.0; 2], 1.0));
    assert_eq!(drag.relax([40.0, -10.0], [0.5; 2]), [20.0, -5.0]);
}

fn scene() -> (World, Physics, Player, u32) {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((x, y), c);
        }
    }
    let mut physics = Physics::new(20.0, 20.0);
    let id = physics.spawn(BodyKind::Crate, 160.0, 170.0).unwrap();
    let h = physics.props[0].handle;
    physics.scene.bodies[h].lock_rotations(true, true);
    physics.scene.bodies[h].set_enabled_translations(true, false, true);
    let player = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    (w, physics, player, id)
}
fn tick(w: &World, p: &mut Physics, player: &mut Player, id: u32, tick: u64, flow: f32, area: f32) {
    let pos = p.scene.bodies[p.props[0].handle].translation() * PX;
    p.accept_fluid(FluidSample {
        id,
        area,
        moment: 0.0,
        velocity: [flow, 0.0],
        x: pos.x,
        y: pos.y,
        tick,
    });
    p.step(
        w,
        player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick,
            dt: 1.0 / 60.0,
        },
    );
}

#[test]
fn liquid_current_moves_a_body_and_replaces_direct_flow_on_immersed_area() {
    let mut velocities = Vec::new();
    for direct in [false, true] {
        let (w, mut p, mut player, id) = scene();
        if direct {
            p.flows
                .replace(vec![FlowSource {
                    id: 1,
                    position: [160.0, 170.0],
                    radius: 300.0,
                    velocity: [200.0, 0.0],
                    influence: 1.0,
                    owner: None,
                }])
                .unwrap();
        }
        for n in 1..=30 {
            tick(&w, &mut p, &mut player, id, n, 40.0, 256.0);
        }
        let b = &p.scene.bodies[p.props[0].handle];
        assert!(b.translation().x * PX > 165.0);
        let v = b.linvel().x * PX;
        assert!(v > 20.0 && v < 40.0, "current overshot or failed: {v}");
        velocities.push(v);
        for n in 31..=60 {
            tick(&w, &mut p, &mut player, id, n, -40.0, 256.0);
        }
        assert!(p.scene.bodies[p.props[0].handle].linvel().x < 0.0);
    }
    assert_eq!(
        velocities[0], velocities[1],
        "immersed body received both air and liquid drag"
    );
}

#[test]
fn steady_current_allows_supported_sleep_but_a_changed_current_wakes() {
    let (mut w, mut p, mut player, id) = scene();
    for y in 120..220 {
        w.set(180, y, 2);
    }
    for n in 1..=600 {
        tick(&w, &mut p, &mut player, id, n, 40.0, 256.0);
    }
    let h = p.props[0].handle;
    assert!(
        p.scene.bodies[h].is_sleeping(),
        "constant current repeatedly woke a supported body"
    );
    let x = p.scene.bodies[h].translation().x;
    tick(&w, &mut p, &mut player, id, 601, -40.0, 256.0);
    assert!(!p.scene.bodies[h].is_sleeping());
    for n in 602..=630 {
        tick(&w, &mut p, &mut player, id, n, -40.0, 256.0);
    }
    assert!(p.scene.bodies[h].translation().x < x - 2.0 / PX);
}

#[test]
fn stale_and_invalid_feedback_cannot_replace_a_fresh_current() {
    let (w, mut p, mut player, id) = scene();
    tick(&w, &mut p, &mut player, id, 10, 40.0, 256.0);
    for (n, v) in [(9, -100.0), (11, f32::NAN)] {
        p.accept_fluid(FluidSample {
            id,
            area: 256.0,
            moment: 0.0,
            velocity: [v, 0.0],
            x: 160.0,
            y: 170.0,
            tick: n,
        });
    }
    p.step(
        &w,
        &mut player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: 11,
            dt: 1.0 / 60.0,
        },
    );
    assert!(p.scene.bodies[p.props[0].handle].linvel().x > 0.0);
}

#[test]
fn removing_liquid_support_wakes_a_sleeping_body() {
    let (w, mut p, mut player, id) = scene();
    tick(&w, &mut p, &mut player, id, 1, 0.0, 256.0);
    let h = p.props[0].handle;
    p.scene.bodies[h].sleep();
    tick(&w, &mut p, &mut player, id, 2, 0.0, 0.0);
    assert!(
        !p.scene.bodies[h].is_sleeping(),
        "removed liquid support did not wake body"
    );
}
