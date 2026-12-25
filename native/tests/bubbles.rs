use strata_native::{
    bubbles::Bubbles,
    reactive_liquids::{ACID, LAVA},
    world::World,
};
fn pool(mat: u8) -> World {
    let mut w = World::new(137);
    let mut c = w.terrain.generate(0, 0);
    c.cells.fill(0);
    c.water.fill(0.0);
    w.chunks.insert((0, 0), c);
    for y in 50..120 {
        for x in 10..120 {
            if mat == 0 {
                let (k, i) = World::location(x, y);
                w.chunks.get_mut(&k).unwrap().water[i] = 1.0;
            } else {
                w.set(x, y, mat);
            }
        }
    }
    w
}
#[test]
fn trails_create_bubbles_in_all_liquids_but_not_in_dry_air() {
    for mat in [0, LAVA, ACID] {
        let w = pool(mat);
        let mut b = Bubbles::default();
        b.begin_tick(&w, [0.0; 2], 1, 1.0 / 60.0);
        b.trail(&w, [20.0, 80.0], [80.0, 80.0], [500.0, 0.0], 1);
        assert!(b.particles.len() > 10);
        assert!(b.particles.len() <= 256);
    }
    let w = pool(0);
    let mut b = Bubbles::default();
    b.begin_tick(&w, [0.0; 2], 1, 1.0 / 60.0);
    b.trail(&w, [20.0, 20.0], [80.0, 20.0], [500.0, 0.0], 1);
    assert!(b.particles.is_empty());
}
#[test]
fn gpu_water_requires_actual_feedback_and_bubbles_pop_at_the_surface() {
    let mut w = pool(0);
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
        c.water.fill(0.0);
    }
    let mut b = Bubbles::default();
    b.begin_tick(&w, [0.0; 2], 1, 1.0 / 60.0);
    b.request(&w, [30.0, 51.0], [0.0, 100.0], 1);
    assert!(b.particles.is_empty());
    let id = b.probes[0][2] as u32;
    b.feedback(id, 1.0, 50.0);
    assert!(
        b.particles.is_empty(),
        "GPU collection must not animate a paused frame"
    );
    b.begin_tick(&w, [0.0; 2], 2, 1.0 / 60.0);
    assert_eq!(b.particles.len(), 1);
    for tick in 2..=60 {
        b.begin_tick(&w, [0.0; 2], tick, 1.0 / 60.0);
    }
    assert!(b.particles.is_empty());
}
#[test]
fn bubbles_are_bounded_and_lava_bubbles_rise_more_slowly() {
    let mut risen = vec![];
    for mat in [0, LAVA] {
        let w = pool(mat);
        let mut b = Bubbles::default();
        b.begin_tick(&w, [0.0; 2], 1, 1.0 / 60.0);
        b.request(&w, [50.0, 90.0], [0.0, 0.0], 1);
        for tick in 2..=16 {
            b.begin_tick(&w, [0.0; 2], tick, 1.0 / 60.0);
        }
        risen.push(90.0 - b.particles[0].y);
    }
    assert!(risen[0] > risen[1] * 1.4);
}
#[test]
fn moving_actor_and_crate_emit_trails_while_a_resting_body_does_not() {
    use rapier2d::prelude::Vector;
    use strata_native::{
        physics::{BodyKind, Physics},
        simulation::Player,
    };
    let w = pool(0);
    let mut p = Physics::new(20.0, 20.0);
    let id = p.spawn(BodyKind::Crate, 50.0, 90.0).unwrap();
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    let mut b = Bubbles::default();
    b.begin_tick(&w, [0.0; 2], 3, 1.0 / 60.0);
    b.bodies(&w, &p, None, 3);
    assert!(b.particles.is_empty());
    p.scene.bodies[h].set_linvel(Vector::new(0.0, 3.0), true);
    b.bodies(&w, &p, None, 3);
    assert!(!b.particles.is_empty());
    let mut actor = Bubbles::default();
    actor.begin_tick(&w, [0.0; 2], 2, 1.0 / 60.0);
    actor.bodies(
        &w,
        &Physics::new(20.0, 20.0),
        Some(&Player {
            x: 40.0,
            y: 70.0,
            vx: 0.0,
            vy: 120.0,
            grounded: false,
        }),
        2,
    );
    assert!(!actor.particles.is_empty());
}
#[test]
fn bubble_budget_stays_bounded_under_many_emissions() {
    let w = pool(0);
    let mut b = Bubbles::default();
    b.begin_tick(&w, [0.0; 2], 1, 1.0 / 60.0);
    for y in 55..110 {
        for x in 15..115 {
            b.request(&w, [x as f32, y as f32], [100.0, 0.0], 1);
        }
    }
    assert_eq!(b.particles.len(), strata_native::bubbles::LIMIT);
}
