use strata_native::{
    camera::follow_y,
    physics::Physics,
    simulation::{Input, Simulation},
};
#[test]
fn repeated_small_height_changes_do_not_move_the_camera_even_across_pixel_boundaries() {
    let initial = 416.02;
    let mut y = initial;
    for i in 0..600 {
        let step = [-0.2, 0.1, -1.0, 2.0, -3.0, 4.0, -5.0, 5.0][i % 8];
        y = follow_y(y, initial + step, 10.0, 1.0 / 60.0);
        assert_eq!(y, initial, "footstep changed camera position");
    }
}
#[test]
fn slopes_follow_smoothly_without_overshooting_and_fast_falls_keep_up() {
    let mut y = 400.0;
    for _ in 0..120 {
        let next = follow_y(y, 424.0, 0.0, 1.0 / 60.0);
        assert!(next >= y && next <= 418.001);
        assert!(next - y < 3.0, "camera snapped to a normal terrain step");
        y = next;
    }
    assert!((y - 418.0).abs() < 0.01);
    let mut target = y;
    for _ in 0..120 {
        target += 500.0 / 60.0;
        y = follow_y(y, target, 500.0, 1.0 / 60.0);
        assert!(target - y < 35.0, "falling player outran the camera");
    }
}
#[test]
fn following_is_independent_of_step_rate_and_teleports_snap() {
    let mut a = 400.0;
    let mut b = a;
    for _ in 0..60 {
        a = follow_y(a, 430.0, 0.0, 1.0 / 60.0);
    }
    for _ in 0..120 {
        b = follow_y(b, 430.0, 0.0, 1.0 / 120.0);
    }
    assert!((a - b).abs() < 0.001);
    assert_eq!(follow_y(400.0, 1400.0, 0.0, 1.0 / 60.0), 1400.0);
}
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 3..7 {
        for cx in 0..6 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.anchors.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..640 {
        let floor = 600 + [0, 2, 0, -2, 1, -1][(x / 24) as usize % 6];
        for y in floor..632 {
            s.world.set(x, y, 2);
        }
    }
    s.physics = Physics::new(80.0, 581.0);
    s.teleport(80.0, 581.0);
    s.camera = [0.0, 416.0];
    s.weather.enabled = false;
    s.wind = 0.0;
    s
}
#[test]
fn walking_rough_ground_keeps_the_view_still_but_jumping_moves_it() {
    let mut s = scene();
    let aim = [700.0, 580.0];
    for _ in 0..60 {
        s.step(&Input::default(), aim, 1.0 / 60.0);
    }
    let initial = s.camera[1];
    let mut low = s.player.y;
    let mut high = low;
    for _ in 0..240 {
        s.step(
            &Input {
                right: true,
                ..Default::default()
            },
            aim,
            1.0 / 60.0,
        );
        low = low.min(s.player.y);
        high = high.max(s.player.y);
        assert_eq!(s.camera[1], initial, "rough terrain made the view bounce");
    }
    assert!(high - low > 1.0, "test never crossed a height change");
    s.step(
        &Input {
            jump: true,
            ..Default::default()
        },
        aim,
        1.0 / 60.0,
    );
    let mut top = s.camera[1];
    for _ in 0..90 {
        s.step(&Input::default(), aim, 1.0 / 60.0);
        top = top.min(s.camera[1]);
        assert!((s.player.y - 165.0 - s.camera[1]).abs() < 45.0);
    }
    assert!(
        top < initial - 8.0,
        "camera failed to follow an actual jump"
    );
    s.free_camera = true;
    s.camera = [0.0, 450.0];
    for _ in 0..30 {
        s.step(
            &Input {
                right: true,
                ..Default::default()
            },
            aim,
            1.0 / 60.0,
        );
    }
    assert_eq!(s.camera[1], 450.0, "follow filter changed the free camera");
}

#[test]
fn quiet_band_never_keeps_the_character_outside_the_view_at_world_edges() {
    use strata_native::terrain::{CHUNK, HEIGHT};
    let mut s = scene();
    s.teleport(80.0, 8.0);
    s.camera = [0.0, 6.0];
    s.step(&Input::default(), [100.0, 50.0], 1.0 / 60.0);
    assert!(
        s.camera[1] <= s.player.y - 5.0 + 0.001,
        "head clipped at the upper world edge"
    );
    s.teleport(80.0, (HEIGHT - 20) as f32);
    for cy in HEIGHT / CHUNK - 2..HEIGHT / CHUNK {
        for cx in 0..3 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..384 {
        s.world.set(x, HEIGHT - 1, 2);
    }
    s.camera = [0.0, (HEIGHT - 300 - 6) as f32];
    s.step(&Input::default(), [100.0, (HEIGHT - 50) as f32], 1.0 / 60.0);
    assert!(
        s.player.y + 19.0 - s.camera[1] <= 299.1,
        "feet clipped at the lower world edge"
    );
}
