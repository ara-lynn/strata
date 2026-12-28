use strata_native::{
    engine::{
        fields::{Channel, RadialSource},
        flows::FlowSource,
    },
    game_data,
    kikimora::{Kikimoras, Kind},
    physics::{PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
fn arena() -> (World, Physics, Player) {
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
    let player = Player {
        x: 100.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    (w, Physics::new(player.x, player.y), player)
}
fn flow() -> FlowSource {
    FlowSource {
        id: 1,
        position: [180.0, 120.0],
        radius: 400.0,
        velocity: [200.0, -50.0],
        influence: 1.0,
        owner: Some(1),
    }
}
fn tick(p: &mut Physics, w: &World, player: &mut Player, n: u64, direction: f32, free: bool) {
    p.step(
        w,
        player,
        PhysicsStep {
            camera: [0.0; 2],
            direction,
            jump: false,
            free_camera: free,
            tick: n,
            dt: 1.0 / 60.0,
        },
    );
}
#[test]
fn player_flow_uses_command_relative_speed_actual_mass_and_one_step() {
    for (mass, command, speed) in [
        (70.0, 0.0, 200.0),
        (140.0, 0.0, 200.0),
        (70.0, 1.0, 200.0),
        (70.0, 1.0, 0.0),
    ] {
        let (w, mut p, mut player) = arena();
        p.scene.bodies[p.player].set_additional_mass(mass - 70.0, true);
        p.scene.bodies[p.player].recompute_mass_properties_from_colliders(&p.scene.colliders);
        p.flows
            .replace(vec![FlowSource {
                velocity: [speed, 0.0],
                ..flow()
            }])
            .unwrap();
        let t = p.scene.bodies[p.player].center_of_mass() * PX;
        let profile = game_data::initial().actors[0].physics();
        let expected = p.flows.sample([t.x, t.y], None).delta_velocity(
            [command * 76.0, 0.0],
            profile.flow_resistance / (mass * 60.0),
        );
        tick(&mut p, &w, &mut player, 1, command, false);
        assert!((player.vx - command * 76.0 - expected[0]).abs() < 0.001);
        assert!((p.player_field_drive.0 - expected[0]).abs() < 0.001);
    }
}
#[test]
fn wall_blocks_accumulation_and_flow_removal_decays_carry() {
    let (mut w, mut p, mut player) = arena();
    for x in 0..400 {
        w.set(x, 220, 2);
    }
    for y in 0..220 {
        w.set(120, y, 2);
    }
    p.flows.replace(vec![flow()]).unwrap();
    for n in 1..=300 {
        tick(&mut p, &w, &mut player, n, 0.0, false);
    }
    assert!(player.x < 117.0);
    assert!(p.player_field_drive.0.abs() < 0.2);
    p.flows.replace(vec![]).unwrap();
    tick(&mut p, &w, &mut player, 301, 0.0, false);
    assert!(player.vx.abs() < 0.2);
    p.teleport_player(100.0, 100.0);
    player.x = 100.0;
    player.y = 100.0;
    p.flows.replace(vec![flow()]).unwrap();
    for n in 302..=310 {
        tick(&mut p, &w, &mut player, n, 0.0, false);
    }
    assert!(player.vx > 0.0);
    p.flows.replace(vec![]).unwrap();
    let old = player.vx;
    tick(&mut p, &w, &mut player, 311, 0.0, false);
    assert!(player.vx > 0.0 && player.vx < old);
    let before = [player.x, player.y];
    p.flows.replace(vec![flow()]).unwrap();
    tick(&mut p, &w, &mut player, 312, 0.0, true);
    assert_eq!([player.x, player.y], before);
}
#[test]
fn ground_actor_retains_flow_once_during_inertial_jump_without_weapon_knockback() {
    let (w, mut p, mut player) = arena();
    let mut ai = Kikimoras::default();
    ai.spawn_kind(Kind::Hare, [180.0, 70.0]).unwrap();
    ai.entities[0].hurt = 1.0;
    p.flows.replace(vec![flow()]).unwrap();
    for n in 1..=8 {
        let e = &ai.entities[0];
        let old = e.field_drive.0;
        let carry = old * (-e.kind.physics().field_decay / 60.0).exp();
        let sample = p.flows.sample(
            [e.position[0], e.position[1] + Kind::Hare.height() * 0.5],
            None,
        );
        let expected = carry
            + sample.delta_velocity(
                [carry, e.velocity[1]],
                e.kind.physics().flow_resistance / (e.kind.physics().mass * 60.0),
            )[0];
        ai.before_physics(&w, &mut p, None, [0.0; 2], n, 1.0 / 60.0);
        tick(&mut p, &w, &mut player, n, 0.0, true);
        ai.after_physics(&w, &p, None, [0.0; 2], n);
        assert!(
            (ai.entities[0].velocity[0] - expected).abs() < 0.01,
            "hare double flow: {} vs {expected}",
            ai.entities[0].velocity[0]
        );
        assert_eq!(ai.entities[0].knockback, [0.0; 2]);
    }
}
#[test]
fn flying_bird_combines_field_and_flow_exactly_once_after_steering() {
    let (w, mut a, mut player) = arena();
    let mut b = Physics::new(player.x, player.y);
    let mut left = Kikimoras::default();
    let mut right = Kikimoras::default();
    left.spawn_kind(Kind::Raven, [180.0, 80.0]).unwrap();
    right.spawn_kind(Kind::Raven, [180.0, 80.0]).unwrap();
    a.fields
        .replace(vec![RadialSource {
            id: 1,
            position: [300.0, 80.0],
            radius: 400.0,
            core_radius: 8.0,
            strength: 1000.0,
            channel: Channel::Acceleration,
            owner: None,
        }])
        .unwrap();
    a.flows.replace(vec![flow()]).unwrap();
    left.before_physics(&w, &mut a, None, [0.0; 2], 1, 1.0 / 60.0);
    right.before_physics(&w, &mut b, None, [0.0; 2], 1, 1.0 / 60.0);
    tick(&mut a, &w, &mut player, 1, 0.0, true);
    tick(&mut b, &w, &mut player, 1, 0.0, true);
    left.after_physics(&w, &a, None, [0.0; 2], 1);
    right.after_physics(&w, &b, None, [0.0; 2], 1);
    let pos = [180.0, 83.0];
    let base = right.entities[0].velocity;
    let field = a
        .fields
        .acceleration(pos, Default::default(), None)
        .map(|v| v / 60.0);
    let profile = Kind::Raven.physics();
    let drag = a.flows.sample(pos, None).delta_velocity(
        [base[0] + field[0], base[1] + field[1]],
        profile.flow_resistance / (profile.mass * 60.0),
    );
    assert!((left.entities[0].velocity[0] - base[0] - field[0] - drag[0]).abs() < 0.01);
    assert_eq!(left.entities[0].knockback, [0.0; 2]);
    assert!(left.entities[0].field_drive.is_zero());
}
