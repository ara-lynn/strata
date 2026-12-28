use strata_native::{
    engine::{
        drive::DrivenAxis,
        fields::{Channel, RadialSource},
    },
    kikimora::{Kikimoras, Kind},
    physics::{PX, Physics, PhysicsStep},
    save::Snapshot,
    simulation::{Player, Simulation},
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
    for x in 0..400 {
        w.set(x, 220, 2);
    }
    let p = Player {
        x: 100.0,
        y: 160.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    (w, Physics::new(p.x, p.y), p)
}
fn source(channel: Channel) -> RadialSource {
    RadialSource {
        id: 1,
        position: [300.0, 180.0],
        radius: 400.0,
        core_radius: 8.0,
        strength: 1000.0,
        channel,
        owner: None,
    }
}
fn step(p: &mut Physics, w: &World, player: &mut Player, n: u64, direction: f32, free: bool) {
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
fn drive_component_accumulates_external_momentum_and_rejects_blocked_part() {
    let mut d = DrivenAxis::default();
    for _ in 0..10 {
        let carry = d.begin(1.0);
        d.finish(76.0 + carry + 1.0, 76.0, 1.0);
    }
    assert_eq!(d.0, 10.0);
    d.finish(0.0, 76.0, 1.0);
    assert_eq!(d.0, 0.0);
    d = DrivenAxis(20.0);
    d.finish(-66.0, -76.0, 0.0);
    assert_eq!(d.0, 10.0);
    d = DrivenAxis(-20.0);
    d.finish(66.0, 76.0, 0.0);
    assert_eq!(d.0, -10.0);
}
#[test]
fn player_accumulates_field_motion_without_double_force_and_releases_it_smoothly() {
    let (w, mut p, mut player) = arena();
    p.fields
        .replace(vec![source(Channel::Acceleration)])
        .unwrap();
    step(&mut p, &w, &mut player, 1, 0.0, false);
    let first = player.vx;
    assert!(first > 1.0);
    let expected = p
        .fields
        .acceleration([100.0, 169.5], Default::default(), None)[0]
        / 60.0;
    assert!(
        (first - expected).abs() < 0.001,
        "force counted once: {first} vs {expected}"
    );
    for n in 2..=20 {
        step(&mut p, &w, &mut player, n, 0.0, false);
    }
    assert!(player.vx > first * 3.0, "controller erased force momentum");
    p.fields.replace(vec![]).unwrap();
    let before = player.vx;
    step(&mut p, &w, &mut player, 21, 0.0, false);
    assert!(player.vx > 0.0 && player.vx < before);
    for n in 22..=180 {
        step(&mut p, &w, &mut player, n, 0.0, false);
    }
    assert_eq!(p.player_field_drive.0, 0.0);
}
#[test]
fn zero_response_and_free_camera_do_not_move_player_from_fields() {
    let (w, mut a, mut player) = arena();
    let mut b = Physics::new(player.x, player.y);
    let mut other = Player {
        x: player.x,
        y: player.y,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    a.fields.replace(vec![source(Channel::Magnetic)]).unwrap();
    for n in 1..=30 {
        step(&mut a, &w, &mut player, n, 1.0, false);
        step(&mut b, &w, &mut other, n, 1.0, false);
    }
    assert_eq!(
        [player.x, player.y, player.vx, player.vy],
        [other.x, other.y, other.vx, other.vy]
    );
    a.fields
        .replace(vec![source(Channel::Acceleration)])
        .unwrap();
    let before = [player.x, player.y];
    step(&mut a, &w, &mut player, 31, 0.0, true);
    assert_eq!([player.x, player.y], before);
}
#[test]
fn wall_contact_does_not_store_an_unbounded_field_launch() {
    let (mut w, mut p, mut player) = arena();
    for y in 0..220 {
        w.set(120, y, 2);
    }
    p.fields
        .replace(vec![source(Channel::Acceleration)])
        .unwrap();
    for n in 1..=300 {
        step(&mut p, &w, &mut player, n, 0.0, false);
    }
    assert!(player.x < 117.0);
    assert!(
        p.player_field_drive.0.abs() < 1.0,
        "stored push: {}",
        p.player_field_drive.0
    );
    p.fields.replace(vec![]).unwrap();
    step(&mut p, &w, &mut player, 301, 0.0, false);
    assert!(player.vx.abs() < 1.0);
}
#[test]
fn fields_reach_ground_actors_and_do_not_treat_prop_owner_id_as_enemy_id() {
    let (w, mut p, mut player) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn_kind(Kind::Fox, [180.0, 190.0]).unwrap();
    k.entities[0].hurt = 1.0; // Isolate passive field motion from autonomous walking.
    p.fields
        .replace(vec![RadialSource {
            owner: Some(id),
            ..source(Channel::Acceleration)
        }])
        .unwrap();
    k.before_physics(&w, &mut p, None, [0.0; 2], 1, 1.0 / 60.0);
    assert_eq!(k.entities[0].knockback, [0.0; 2]);
    step(&mut p, &w, &mut player, 1, 0.0, true);
    k.after_physics(&w, &p, None, [0.0; 2], 1);
    assert!(k.entities[0].velocity[0] > 0.0);
    assert!(k.entities[0].field_drive.0 > 1.0);
    assert!(
        p.scene
            .bodies
            .iter()
            .any(|(_, b)| b.user_data != 0 && (b.mass() - 18.0).abs() < 0.0001)
    );
}
#[test]
fn player_field_state_survives_save_and_teleport_clears_it() {
    let mut s = Simulation::new(137);
    s.physics.player_field_drive = DrivenAxis(25.0);
    let snapshot = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(&snapshot).unwrap();
    let mut loaded = snapshot.restore().unwrap();
    assert_eq!(loaded.physics.player_field_drive.0, 25.0);
    loaded.physics.teleport_player(100.0, 100.0);
    assert_eq!(loaded.physics.player_field_drive.0, 0.0);
    json["player_field_drive"] = serde_json::json!(1e100);
    // Reject overflow before publication, regardless of serde's conversion path.
    if let Ok(snapshot) = serde_json::from_value::<Snapshot>(json.clone()) {
        assert!(snapshot.restore().is_err());
    }
    json.as_object_mut().unwrap().remove("player_field_drive");
    let old = serde_json::from_value::<Snapshot>(json)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(old.physics.player_field_drive.0, 0.0);
    assert_eq!(old.physics.scene.gravity.y, 1200.0 / PX);
}

#[test]
fn flying_actor_receives_one_step_impulse_without_persistent_knockback_copy() {
    let (w, mut a, mut player) = arena();
    let mut b = Physics::new(player.x, player.y);
    let mut left = Kikimoras::default();
    let mut right = Kikimoras::default();
    left.spawn_kind(Kind::Raven, [180.0, 140.0]).unwrap();
    right.spawn_kind(Kind::Raven, [180.0, 140.0]).unwrap();
    a.fields
        .replace(vec![source(Channel::Acceleration)])
        .unwrap();
    left.before_physics(&w, &mut a, None, [0.0; 2], 1, 1.0 / 60.0);
    right.before_physics(&w, &mut b, None, [0.0; 2], 1, 1.0 / 60.0);
    assert_eq!(left.entities[0].knockback, right.entities[0].knockback);
    step(&mut a, &w, &mut player, 1, 0.0, true);
    step(&mut b, &w, &mut player, 1, 0.0, true);
    left.after_physics(&w, &a, None, [0.0; 2], 1);
    right.after_physics(&w, &b, None, [0.0; 2], 1);
    let acceleration = a
        .fields
        .acceleration([180.0, 143.0], Default::default(), None);
    let delta = left.entities[0].velocity[0] - right.entities[0].velocity[0];
    assert!(
        (delta - acceleration[0] / 60.0).abs() < 0.01,
        "bird field impulse {delta} vs {}",
        acceleration[0] / 60.0
    );
}

#[test]
fn airborne_hare_retains_external_velocity_once_across_controller_modes() {
    let (w, mut p, mut player) = arena();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Hare, [180.0, 70.0]).unwrap();
    k.entities[0].hurt = 1.0;
    k.entities[0].velocity[0] = 10.0;
    k.entities[0].field_drive = DrivenAxis(10.0);
    p.fields
        .replace(vec![source(Channel::Acceleration)])
        .unwrap();
    for n in 1..=5 {
        let e = &k.entities[0];
        let old = e.field_drive.0;
        let acc = p.fields.acceleration(
            [e.position[0], e.position[1] + Kind::Hare.height() * 0.5],
            Default::default(),
            None,
        );
        k.before_physics(&w, &mut p, None, [0.0; 2], n, 1.0 / 60.0);
        step(&mut p, &w, &mut player, n, 0.0, true);
        k.after_physics(&w, &p, None, [0.0; 2], n);
        let expected = old * (-8.0f32 / 60.0).exp() + acc[0] / 60.0;
        assert!(
            (k.entities[0].velocity[0] - expected).abs() < 0.01,
            "hare field counted twice: {} vs {expected}",
            k.entities[0].velocity[0]
        );
        assert_eq!(k.entities[0].knockback, [0.0; 2]);
    }
    let json = serde_json::to_value(&k).unwrap();
    let saved = serde_json::from_value::<Kikimoras>(json.clone()).unwrap();
    assert_eq!(saved.entities[0].field_drive, k.entities[0].field_drive);
    let mut old = json;
    old["entities"][0]
        .as_object_mut()
        .unwrap()
        .remove("field_drive");
    assert!(
        serde_json::from_value::<Kikimoras>(old).unwrap().entities[0]
            .field_drive
            .is_zero()
    );
}
