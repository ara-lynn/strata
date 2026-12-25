use rapier2d::prelude::*;
use strata_native::{
    physics::{BodyKind, PX, Physics},
    simulation::{Input, Simulation},
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    for x in 0..512 {
        for y in 160..164 {
            s.world.set(x, y, 2);
        }
    }
    s.physics = Physics::new(35.0, 100.0);
    s.teleport(35.0, 100.0);
    s.camera = [0.0, 0.0];
    s
}
fn step(s: &mut Simulation, n: usize) {
    for _ in 0..n {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0)
    }
}
fn handle(s: &Simulation, id: u32) -> RigidBodyHandle {
    s.physics.props.iter().find(|p| p.id == id).unwrap().handle
}
#[test]
fn rotating_boxes_land_and_stack_without_continued_bouncing() {
    let mut s = arena();
    let a = s.physics.spawn(BodyKind::Crate, 135.0, 120.0).unwrap();
    let b = s.physics.spawn(BodyKind::Crate, 135.0, 90.0).unwrap();
    let spinning = s.physics.spawn(BodyKind::Beam, 230.0, 90.0).unwrap();
    let h = handle(&s, spinning);
    s.physics.scene.bodies[h].set_angvel(1.0, true);
    step(&mut s, 300);
    let lower = s.physics.scene.bodies[handle(&s, a)].translation() * PX;
    let upper = s.physics.scene.bodies[handle(&s, b)].translation() * PX;
    assert!((lower.y - 152.0).abs() < 1.0);
    assert!(upper.y < lower.y - 15.0);
    let beam = &s.physics.scene.bodies[h];
    assert!(beam.angvel().abs() < 0.1);
    assert!(beam.linvel().length() * PX < 1.0);
    assert!(beam.translation().y * PX < 160.0);
}
#[test]
fn removing_pixel_support_updates_collision_and_releases_a_body() {
    let mut s = arena();
    for x in 110..171 {
        s.world.set(x, 110, 2);
    }
    let id = s.physics.spawn(BodyKind::Crate, 140.0, 92.0).unwrap();
    step(&mut s, 90);
    let before = s.physics.scene.bodies[handle(&s, id)].translation().y * PX;
    assert!(before < 104.0);
    for x in 110..171 {
        s.world.set(x, 110, 0);
    }
    step(&mut s, 90);
    let after = s.physics.scene.bodies[handle(&s, id)].translation().y * PX;
    assert!(after > before + 30.0);
    assert!((after - 152.0).abs() < 1.0);
}
#[test]
fn player_physically_pushes_a_small_box() {
    let mut s = arena();
    s.teleport(75.0, 141.0);
    let id = s.physics.spawn(BodyKind::Crate, 105.0, 152.0).unwrap();
    for _ in 0..90 {
        s.step(
            &Input {
                right: true,
                ..Default::default()
            },
            [0.0, 0.0],
            1.0 / 60.0,
        )
    }
    let x = s.physics.scene.bodies[handle(&s, id)].translation().x * PX;
    assert!(x > 130.0, "box did not move: {x}");
    assert!(s.player.x > 90.0);
    assert!(s.player.x < x);
}

#[test]
fn walking_into_a_wall_does_not_cancel_gravity() {
    let mut s = arena();
    for y in 40..160 {
        for x in 110..114 {
            s.world.set(x, y, 2);
        }
    }
    s.teleport(100.0, 60.0);
    for _ in 0..90 {
        s.step(
            &Input {
                right: true,
                ..Default::default()
            },
            [0.0, 0.0],
            1.0 / 60.0,
        );
    }
    assert!(
        s.player.y > 139.0,
        "player stuck to wall at y={}",
        s.player.y
    );
    assert!(s.player.x < 107.0);
}
#[test]
fn player_weight_tips_a_beam_on_either_side_of_a_round_fulcrum() {
    for side in [-1.0, 1.0] {
        let mut s = arena();
        s.physics.spawn(BodyKind::Rock, 160.0, 153.5).unwrap();
        let beam = s.physics.spawn(BodyKind::Beam, 160.0, 144.0).unwrap();
        s.teleport(160.0 + side * 18.0, 122.0);
        step(&mut s, 50);
        let angle = s.physics.scene.bodies[handle(&s, beam)].rotation().angle();
        assert!(
            angle * side > 0.08,
            "weight did not tip beam: side={side}, angle={angle}"
        );
    }
}
#[test]
fn offscreen_body_freezes_and_resumes_without_duplicate_or_coordinate_shift() {
    let mut s = arena();
    let id = s.physics.spawn(BodyKind::Crate, 140.0, 60.0).unwrap();
    step(&mut s, 4);
    let h = handle(&s, id);
    let pos = s.physics.scene.bodies[h].translation();
    let vel = s.physics.scene.bodies[h].linvel();
    s.free_camera = true;
    s.camera = [3000.0, 2000.0];
    step(&mut s, 60);
    assert!(
        s.physics.scene.bodies.get(h).is_none(),
        "cold body still occupies Rapier"
    );
    let saved = s.physics.saved_prop(id).unwrap();
    assert_eq!(saved.position, [pos.x * PX, pos.y * PX]);
    assert_eq!(saved.velocity, [vel.x, vel.y]);
    assert_eq!(s.physics.props.len(), 0);
    s.camera = [0.0, 0.0];
    step(&mut s, 10);
    let restored = handle(&s, id);
    assert!(s.physics.scene.bodies[restored].translation().y > pos.y);
    assert_eq!(s.physics.props[0].id, id);
}
#[test]
fn shattered_wood_keeps_its_mass_and_rectangular_pieces() {
    let mut s = arena();
    let id = s.physics.spawn(BodyKind::Crate, 140.0, 80.0).unwrap();
    let before = s.physics.scene.bodies[handle(&s, id)].mass();
    assert!(before > 0.0);
    s.physics.blast(140.0, 80.0, 19.0);
    assert_eq!(s.physics.props.len(), 4);
    let after: f32 = s
        .physics
        .props
        .iter()
        .map(|p| s.physics.scene.bodies[p.handle].mass())
        .sum();
    assert!((before - after).abs() < 1e-5);
    assert!(
        s.physics
            .props
            .iter()
            .all(|p| p.kind == BodyKind::WoodFragment && p.size == [8.0, 8.0])
    );
}
#[test]
fn player_crosses_pixel_ridges_without_getting_stuck() {
    let mut s = arena();
    for x in (55..155).step_by(7) {
        for y in 157 + (x % 3)..160 {
            for xx in x..x + 3 {
                s.world.set(xx, y, 2);
            }
        }
    }
    step(&mut s, 50);
    for _ in 0..110 {
        s.step(
            &Input {
                right: true,
                ..Input::default()
            },
            [260.0, 120.0],
            1.0 / 60.0,
        );
    }
    assert!(s.player.x > 155.0, "player stuck at {}", s.player.x);
}
#[test]
fn unsupported_dirt_and_detached_stones_fall_with_weight() {
    let mut s = arena();
    s.free_camera = true;
    s.camera = [0.0, 0.0];
    s.world.set(300, 20, 5);
    let id = s.physics.spawn(BodyKind::Rock, 350.0, 20.0).unwrap();
    step(&mut s, 24);
    let h = handle(&s, id);
    assert!(s.physics.scene.bodies[h].translation().y * PX > 100.0);
    assert!(s.grains.iter().any(|p| p.mat == 5 && p.y > 95.0) || s.world.get(300, 159) == Some(5));
}
