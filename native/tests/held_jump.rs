use strata_native::{
    physics::Physics,
    simulation::{Input, Player, Simulation},
};
fn scene(top: f32) -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        s.world.set(x, 180, 2);
    }
    s.physics = Physics::new(100.0, top);
    s.player = Player {
        x: 100.0,
        y: top,
        vx: 0.0,
        vy: 0.0,
        grounded: top == 161.0,
    };
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    s
}
fn step(s: &mut Simulation, held: bool) -> bool {
    let (before_y, before_vy) = (s.player.y, s.player.vy);
    s.step(
        &Input {
            jump: held,
            ..Default::default()
        },
        [350.0, 120.0],
        1.0 / 60.0,
    );
    let launch = before_vy >= 0.0 && s.player.vy < -100.0;
    if launch {
        assert!(
            (before_y - 161.0).abs() < 1.0,
            "jump started away from floor: {}",
            before_y
        );
    }
    launch
}
#[test]
fn holding_jump_repeats_after_multiple_landings() {
    let mut s = scene(161.0);
    let mut launches = 0;
    for _ in 0..180 {
        launches += step(&mut s, true) as usize;
    }
    assert!(
        launches >= 3,
        "holding jump produced only {launches} launches"
    );
}
#[test]
fn releasing_jump_stops_repetition_and_pressing_again_works() {
    let mut s = scene(161.0);
    assert!(step(&mut s, true));
    for _ in 0..120 {
        assert!(!step(&mut s, false));
    }
    assert!(s.player.grounded);
    assert!((s.player.y - 161.0).abs() < 1.0);
    assert!(step(&mut s, true));
}
#[test]
fn holding_jump_in_midair_waits_for_landing() {
    let mut s = scene(125.0);
    for _ in 0..5 {
        assert!(!step(&mut s, true));
        assert!(s.player.vy > 0.0);
    }
    let mut launches = 0;
    for _ in 0..180 {
        launches += step(&mut s, true) as usize;
    }
    assert!(launches >= 2);
}
