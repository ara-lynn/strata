use strata_native::{
    flexible::FlexibleBody,
    simulation::{Player, Simulation},
    weather::Weather,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    s.camera = [0.0, 0.0];
    s
}
#[test]
fn vine_sways_under_impulse_keeps_root_and_drops_without_attachment() {
    let mut s = arena();
    s.world.set(80, 49, 2);
    let mut vine = FlexibleBody::vine(80.0, 50.0, 12);
    let player = Player {
        x: 300.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    vine.impulse(70.0, 75.0, 30.0, 5.0);
    for t in 0..30 {
        vine.step(&s.world, &player, t, 8.0);
    }
    assert_eq!(vine.nodes[0].position, [80.0, 50.0]);
    assert!(vine.nodes.last().unwrap().position[0] > 81.0);
    for pair in vine.nodes.windows(2) {
        let d = [
            pair[0].position[0] - pair[1].position[0],
            pair[0].position[1] - pair[1].position[1],
        ];
        assert!((d[0].hypot(d[1]) - 3.0).abs() < 0.6);
    }
    s.world.set(80, 49, 0);
    for t in 30..90 {
        vine.step(&s.world, &player, t, 0.0);
    }
    assert!(!vine.anchored);
    assert!(vine.nodes[0].position[1] > 65.0);
}
#[test]
fn rain_follows_wind_and_feeds_the_water_solver() {
    let mut s = arena();
    let base = strata_native::game_data::initial()
        .world
        .weather
        .rain
        .region
        .unwrap()[0]
        + 64;
    for cy in 0..3 {
        for cx in (base - 128) / 128..=(base + 640) / 128 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in base - 32..base + 512 {
        s.world.set(x, 100, 2);
    }
    let mut weather = Weather::default();
    let mut pours = Vec::new();
    for t in 0..180 {
        weather.step(&s.world, [base as f32, 0.0], t, 30.0, &mut pours);
    }
    assert!(!weather.drops.is_empty());
    assert!(!pours.is_empty());
    assert!(pours.iter().all(|p| p[1] < 100 && p[3] == 256));
    assert!(weather.drops.len() < 1200);
}
#[test]
fn swimming_limits_fall_speed_and_can_move_up() {
    let mut s = arena();
    s.teleport(30.0, 80.0);
    s.physics.restore_player_velocity(0.0, 180.0);
    for _ in 0..30 {
        s.physics.swim(1.0, false, false);
    }
    let b = &s.physics.scene.bodies[s.physics.player];
    assert!(b.linvel().y * 16.0 < 45.0);
    s.physics.swim(1.0, true, false);
    assert!(s.physics.scene.bodies[s.physics.player].linvel().y < 0.0);
}
