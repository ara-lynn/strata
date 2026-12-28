use strata_native::{
    engine::{flows::FlowSource, medium_drag::MediumSample},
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
            w.chunks.insert((x, y), c);
        }
    }
    let p = Player {
        x: 100.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    let physics = Physics::new(p.x, p.y);
    (w, physics, p)
}
fn tick(w: &World, p: &mut Physics, player: &mut Player, n: u64, command: f32, free: bool) {
    p.step(
        w,
        player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: command,
            jump: false,
            free_camera: free,
            tick: n,
            dt: 1.0 / 60.0,
        },
    );
}
fn sample(player: &Player, n: u64, fraction: f32) -> MediumSample {
    MediumSample {
        position: [player.x, player.y + 8.0],
        velocity: [120.0, -20.0],
        fraction,
        tick: n,
    }
}
fn source() -> FlowSource {
    FlowSource {
        id: 1,
        position: [150.0, 120.0],
        radius: 400.0,
        velocity: [200.0, 0.0],
        influence: 1.0,
        owner: None,
    }
}
#[test]
fn player_current_uses_actual_mass_and_replaces_immersed_direct_load() {
    for mass in [70.0, 140.0] {
        for fraction in [0.5, 1.0] {
            for command in [-1.0, 0.0, 1.0] {
                let (w, mut p, mut player) = arena();
                p.scene.bodies[p.player].set_additional_mass(mass - 70.0, true);
                p.scene.bodies[p.player]
                    .recompute_mass_properties_from_colliders(&p.scene.colliders);
                p.flows.replace(vec![source()]).unwrap();
                let current = sample(&player, 1, fraction);
                p.accept_player_current(current);
                let profile = game_data::initial().actors[0].physics();
                let centre = p.scene.bodies[p.player].center_of_mass() * PX;
                let mut air = p.flows.sample([centre.x, centre.y], None);
                air.coverage *= 1.0 - fraction;
                let mut expected = [command * 76.0, 0.0];
                let a = air.delta_velocity(expected, profile.flow_resistance / (mass * 60.0));
                expected[0] += a[0];
                expected[1] += a[1];
                let water = current.at(current.position, 1, 6, 24.0);
                expected[0] +=
                    water.delta_velocity(expected, profile.water_resistance / (mass * 60.0))[0];
                tick(&w, &mut p, &mut player, 1, command, false);
                assert!(
                    (player.vx - expected[0]).abs() < 0.01,
                    "mass={mass}, wet={fraction}, command={command}: {} vs {}",
                    player.vx,
                    expected[0]
                );
            }
        }
    }
}
#[test]
fn player_can_swim_against_current_and_then_drift_without_input() {
    let (w, mut p, mut player) = arena();
    p.scene.bodies[p.player].set_gravity_scale(0.0, false);
    for n in 1..=100 {
        let mut s = sample(&player, n, 1.0);
        s.velocity[1] = 0.0;
        p.accept_player_current(s);
        tick(&w, &mut p, &mut player, n, -1.0, false);
    }
    assert!(
        player.vx < -1.0 && player.x < 100.0,
        "counter-steering was lost: {}",
        player.vx
    );
    for n in 101..=180 {
        let mut s = sample(&player, n, 1.0);
        s.velocity[1] = 0.0;
        p.accept_player_current(s);
        tick(&w, &mut p, &mut player, n, 0.0, false);
    }
    assert!(
        player.vx > 10.0,
        "controller erased passive drift: {}",
        player.vx
    );
}
#[test]
fn stale_distant_invalid_and_teleported_samples_do_not_push_player() {
    for mode in 0..5 {
        let (w, mut p, mut player) = arena();
        let mut s = sample(&player, 1, 1.0);
        match mode {
            0 => s.tick = 99,
            1 => s.position[0] += 100.0,
            2 => s.velocity[0] = f32::NAN,
            _ => (),
        }
        p.accept_player_current(s);
        if mode == 3 {
            p.teleport_player(player.x, player.y);
        }
        tick(
            &w,
            &mut p,
            &mut player,
            if mode == 4 { 8 } else { 1 },
            0.0,
            false,
        );
        assert_eq!(player.vx, 0.0, "bad sample pushed player, case={mode}");
    }
}
#[test]
fn wall_blocks_current_without_accumulating_external_momentum() {
    let (mut w, mut p, mut player) = arena();
    for y in 0..300 {
        w.set(140, y, 2);
    }
    p.scene.bodies[p.player].set_gravity_scale(0.0, false);
    for n in 1..=180 {
        let mut s = sample(&player, n, 1.0);
        s.velocity = [200.0, 0.0];
        p.accept_player_current(s);
        tick(&w, &mut p, &mut player, n, 0.0, false);
    }
    assert!(player.x < 136.2 && player.vx.abs() < 0.2);
    assert!(
        p.player_field_drive.0.abs() < 0.2,
        "wall retained hidden momentum"
    );
}
#[test]
fn ground_species_receive_liquid_motion_once_without_hit_knockback() {
    for kind in [
        Kind::Kikimora,
        Kind::Leshy,
        Kind::Fox,
        Kind::Hare,
        Kind::Wolf,
    ] {
        let (w, mut p, mut player) = arena();
        let mut ai = Kikimoras::default();
        let id = ai.spawn_kind(kind, [180.0, 70.0]).unwrap();
        ai.entities[0].hurt = 1.0;
        p.flows.replace(vec![source()]).unwrap();
        for n in 1..=8 {
            let e = &ai.entities[0];
            let profile = kind.physics();
            let carry = e.field_drive.0 * (-profile.field_decay / 60.0).exp();
            let expected = carry
                + strata_native::engine::flows::FlowSample {
                    velocity: [120.0, 0.0],
                    coverage: 1.0,
                }
                .delta_velocity(
                    [carry, e.velocity[1]],
                    profile.water_resistance / (profile.mass * 60.0),
                )[0];
            let pos = [e.position[0], e.position[1] + kind.height() * 0.5];
            ai.feedback_current(id, pos, 0.0, 1.0, [120.0, 0.0], n);
            ai.before_physics(&w, &mut p, None, [0.0; 2], n, 1.0 / 60.0);
            tick(&w, &mut p, &mut player, n, 0.0, true);
            ai.after_physics(&w, &p, None, [0.0; 2], n);
            assert!(
                (ai.entities[0].velocity[0] - expected).abs() < 0.02,
                "{kind:?} doubled/lost current: {} vs {expected}",
                ai.entities[0].velocity[0]
            );
            assert_eq!(ai.entities[0].knockback, [0.0; 2]);
        }
    }
}
