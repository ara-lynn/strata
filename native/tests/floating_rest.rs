use strata_native::{
    physics::{BodyKind, FluidSample, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
#[test]
fn wood_settles_on_water_with_delayed_buoyancy_feedback() {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..400 {
        w.set(x, 260, 2);
    }
    let mut p = Physics::new(20.0, 20.0);
    let id = p.spawn(BodyKind::Crate, 160.0, 170.0).unwrap();
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].lock_rotations(true, true);
    let mut player = Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    let mut history = std::collections::VecDeque::new();
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    let mut speed = 0.0f32;
    for tick in 1..=900 {
        let pos = p.scene.bodies[h].translation() * PX;
        let area = (pos.y + 8.0 - 120.0).clamp(0.0, 16.0) * 16.0;
        history.push_back(FluidSample {
            id,
            area,
            moment: 0.0,
            velocity: [0.0; 2],
            x: pos.x,
            y: pos.y,
            tick,
        });
        if history.len() > 2 {
            p.accept_fluid(history.pop_front().unwrap());
        }
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        if tick > 720 {
            let b = &p.scene.bodies[h];
            let y = b.translation().y * PX;
            low = low.min(y);
            high = high.max(y);
            speed = speed.max(b.linvel().y.abs() * PX);
        }
    }
    assert!(
        high - low < 1.0 && speed < 3.0,
        "floating crate keeps bouncing: range={}, max speed={speed}, y={low}..{high}",
        high - low
    );
    assert!(
        low > 118.0 && high < 125.0,
        "wood did not float on surface: {low}..{high}"
    );
    assert!(
        p.scene.bodies[h].is_sleeping(),
        "resting float was woken every tick"
    );
    let x = p.scene.bodies[h].translation().x;
    p.scene.bodies[h].apply_impulse(rapier2d::prelude::Vector::new(8.0, 0.0), true);
    p.step(
        &w,
        &mut player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: 901,
            dt: 1.0 / 60.0,
        },
    );
    assert!(
        p.scene.bodies[h].translation().x > x,
        "floating rest incorrectly locks movement"
    );
}
