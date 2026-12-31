use strata_native::{
    kikimora::{Kikimoras, Mode},
    physics::{Physics, PhysicsStep},
    save::Snapshot,
    simulation::{Input, Player, Simulation},
    weapons::{Shot, Weapon},
    world::World,
};
fn arena() -> (World, Physics, Player) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.background.fill(0);
            c.anchors.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 180, 2);
    }
    let p = Player {
        x: 100.0,
        y: 161.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    let physics = Physics::new(p.x, p.y);
    (w, physics, p)
}
fn tick(enemies: &mut Kikimoras, w: &World, physics: &mut Physics, p: &mut Player, n: u64) -> f32 {
    enemies.before_physics(w, physics, Some(p), [0.0; 2], n, 1.0 / 60.0);
    physics.step(
        w,
        p,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: false,
            tick: n,
            dt: 1.0 / 60.0,
        },
    );
    enemies.after_physics(w, physics, Some(p), [0.0; 2], n)
}
#[test]
fn all_provided_animations_use_their_source_frames() {
    let mut k = Kikimoras::default();
    k.spawn([200.0, 100.0]);
    let e = &mut k.entities[0];
    for (mode, age, frame) in [
        (Mode::Walk, 1.75, 7),
        (Mode::Idle, 0.75, 15),
        (Mode::Attack, 0.2, 10),
        (Mode::Rest, 1.5, 19),
        (Mode::Dead, 50.0, 27),
    ] {
        e.mode = mode;
        e.mode_age = age;
        assert_eq!(e.frame(), frame);
    }
    let atlas = strata_native::kikimora::atlas();
    assert_eq!(atlas.len(), 28 * 20 * 28);
    for frame in atlas.chunks(560) {
        assert!(frame.iter().any(|p| p >> 24 != 0));
    }
    assert_eq!(
        strata_native::actor::WIDTH * strata_native::actor::HEIGHT,
        29120
    );
}
#[test]
fn enemy_walks_to_player_and_attacks_on_cooldown() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn([220.0, 159.0]);
    let mut damage = 0.0;
    for n in 1..=420 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(k.entities[0].position[0] < 150.0);
    assert!((8.0..=32.0).contains(&damage), "damage={damage}");
    assert!(k.entities[0].position[1] + 21.0 < 181.0);
    assert!(physics.props.is_empty());
}
#[test]
fn melee_has_windup_and_one_hit_per_swing() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn([113.0, 159.0]);
    let mut damage = 0.0;
    for n in 1..=10 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert_eq!(damage, 0.0);
    for n in 11..=40 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert_eq!(damage, 8.0);
}
#[test]
fn walls_block_detection_attacks_and_motion() {
    let (mut w, mut physics, mut p) = arena();
    for y in 0..180 {
        w.set(160, y, 2);
    }
    let mut k = Kikimoras::default();
    k.spawn([185.0, 159.0]);
    let mut damage = 0.0;
    for n in 1..=240 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
        assert!(k.entities[0].position[0] > 164.0);
    }
    assert_eq!(damage, 0.0);
    assert_eq!(k.entities[0].alert, 0.0);
}
fn shoot(wall: bool) -> f32 {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.enemies.spawn([160.0, 159.0]);
    if wall {
        for y in 140..180 {
            s.world.set(132, y, 2);
        }
    }
    s.shots.push(Shot {
        barrel: None,
        x: 110.0,
        y: 169.0,
        vx: 460.0,
        vy: 0.0,
        life: 1.0,
        kind: Weapon::MachineGun,
        target: None,
    });
    for _ in 0..20 {
        s.step(&Input::default(), [200.0, 169.0], 1.0 / 60.0);
    }
    s.enemies.entities[0].health
}
#[test]
fn bullets_damage_enemy_and_do_not_pass_through_terrain() {
    assert!((shoot(false) - 46.0).abs() < 0.01);
    assert_eq!(shoot(true), 64.0);
}
#[test]
fn explosives_and_tools_kill_and_death_does_not_loop() {
    let mut k = Kikimoras::default();
    let id = k.spawn([160.0, 159.0]).unwrap();
    k.strike([160.0, 165.0], 4.0, 14.0);
    assert_eq!(k.entities[0].health, 50.0);
    k.blast([170.0, 170.0], 32.0);
    assert_eq!(k.entities[0].mode, Mode::Dead);
    assert!(!k.damage(id, 10.0, [0.0; 2]));
    assert!(k.entities[0].shattered);
    assert_eq!(k.entities[0].opacity(), 0.0);
    assert_eq!(k.bursts.len(), 1);
    k.entities[0].shattered = false; // Ordinary deaths still use the non-looping fade.
    k.entities[0].mode_age = 2.0;
    assert_eq!(k.entities[0].frame(), 27);
    assert_eq!(k.entities[0].opacity(), 1.0);
    k.entities[0].mode_age = 7.0;
    assert!((k.entities[0].opacity() - 0.5).abs() < 0.001);
}
#[test]
fn gpu_heat_feedback_can_kill_enemy() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn([200.0, 159.0]).unwrap();
    for n in 1..=120 {
        let e = &k.entities[0];
        k.feedback(id, [e.position[0], e.position[1] + 10.5], 1.5, 0.0, n);
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert_eq!(k.entities[0].mode, Mode::Dead);
}
#[test]
fn streaming_releases_bodies_and_return_preserves_actor() {
    let (w, mut physics, p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn([200.0, 159.0]).unwrap();
    k.before_physics(&w, &mut physics, Some(&p), [0.0; 2], 1, 1.0 / 60.0);
    assert_eq!(physics.scene.bodies.len(), 2);
    let age = k.entities[0].age;
    k.before_physics(&w, &mut physics, None, [2048.0, 0.0], 2, 1.0 / 60.0);
    assert_eq!(physics.scene.bodies.len(), 1);
    assert_eq!(k.entities[0].age, age);
    k.before_physics(&w, &mut physics, Some(&p), [0.0; 2], 3, 1.0 / 60.0);
    assert_eq!(physics.scene.bodies.len(), 2);
    assert_eq!(k.entities[0].id, id);
}
#[test]
fn saves_restore_without_reusing_old_rapier_handles() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.camera = [0.0; 2];
    s.enemies.spawn([200.0, 159.0]);
    s.enemies.before_physics(
        &s.world,
        &mut s.physics,
        Some(&s.player),
        s.camera,
        1,
        1.0 / 60.0,
    );
    s.enemies.entities[0].health = 31.0;
    let expected = serde_json::to_value(&s.enemies).unwrap();
    let snapshot = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(&snapshot).unwrap();
    let mut restored = snapshot.restore().unwrap();
    assert_eq!(serde_json::to_value(&restored.enemies).unwrap(), expected);
    restored.enemies.before_physics(
        &restored.world,
        &mut restored.physics,
        Some(&restored.player),
        [0.0; 2],
        2,
        1.0 / 60.0,
    );
    assert_eq!(
        restored.physics.scene.bodies[restored.physics.player].user_data,
        0
    );
    assert_eq!(restored.physics.scene.bodies.len(), 2);
    json.as_object_mut().unwrap().remove("enemies");
    let old: Snapshot = serde_json::from_value(json).unwrap();
    assert!(old.restore().unwrap().enemies.entities.is_empty());
}
#[test]
fn surface_population_is_once_and_config_is_backward_compatible() {
    let mut w = World::with_terrain(strata_native::terrain::Terrain::with_version(137, 6).unwrap());
    let y = w.terrain.surface(200);
    w.bootstrap(200, y - 25);
    let physics = Physics::new(20.0, y as f32 - 19.0);
    let mut k = Kikimoras::default();
    k.populate(&w, &physics, [0.0, y as f32 - 170.0]);
    assert_eq!(
        k.entities
            .iter()
            .filter(|e| e.kind == strata_native::kikimora::Kind::Kikimora)
            .count(),
        1
    );
    let snapshot = serde_json::to_value(&k).unwrap();
    k.populate(&w, &physics, [0.0, y as f32 - 170.0]);
    assert_eq!(serde_json::to_value(&k).unwrap(), snapshot);
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    cfg["kikimora"]["attack_cooldown"] = 0.01.into();
    assert!(Catalog::parse(MATERIALS_JSON, &cfg.to_string()).is_err());
    cfg.as_object_mut().unwrap().remove("kikimora");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &cfg.to_string())
            .unwrap()
            .kikimora
            .health,
        64.0
    );
}

#[test]
fn walking_direction_matches_left_facing_source_art() {
    for (start, right) in [(145.0, false), (55.0, true)] {
        let (w, mut physics, mut p) = arena();
        let mut k = Kikimoras::default();
        k.spawn([start, 159.0]);
        for n in 1..=5 {
            tick(&mut k, &w, &mut physics, &mut p, n);
        }
        let e = &k.entities[0];
        assert_eq!(e.facing_right, right);
        assert_eq!(
            e.sprite_code() & 32 != 0,
            right,
            "left-facing source must mirror only when moving right"
        );
        assert_eq!(e.velocity[0] > 0.0, right);
    }
}

#[test]
fn red_thread_extends_retracts_and_stops_at_walls() {
    use strata_native::red_thread::RedThread;
    let mut t = RedThread::new(true, 40.0);
    t.update([100.0, 100.0], 0.1, |_| false);
    assert!(t.points.is_empty());
    t.update([100.0, 100.0], 0.3, |_| false);
    assert!(t.hits([134.0, 90.0], [142.0, 110.0]));
    assert!(!t.hits([80.0, 90.0], [90.0, 110.0]));
    assert!(t.pixels().len() < 180);
    t.update([100.0, 100.0], 0.3, |q| q[0] == 120);
    assert!(t.points.iter().all(|p| p[0] < 120.0));
    assert!(!t.hits([134.0, 90.0], [142.0, 110.0]));
    t.update([100.0, 100.0], 0.58, |_| false);
    assert!(t.points.last().unwrap()[0] < 105.0);
    t.update([100.0, 100.0], 0.6, |_| false);
    assert!(t.points.is_empty());
    t.right = false;
    t.update([100.0, 100.0], 0.3, |_| false);
    assert!(t.hits([60.0, 90.0], [70.0, 110.0]));
}

#[test]
fn thread_hits_from_several_blocks_once_and_hurt_interrupts_it() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn([135.0, 159.0]).unwrap();
    let mut damage = 0.0;
    for n in 1..=40 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert_eq!(damage, 8.0);
    k.entities[0].cooldown = 0.0;
    tick(&mut k, &w, &mut physics, &mut p, 41);
    assert!(k.entities[0].thread.is_some());
    k.damage(id, 1.0, [90.0, -35.0]);
    assert!(k.entities[0].thread.is_none());
    tick(&mut k, &w, &mut physics, &mut p, 42);
    assert!(
        k.entities[0].velocity[0] > 70.0,
        "hit must beat opposing AI movement"
    );
    assert!(k.entities[0].velocity[1] < 0.0);
    assert!(k.entities[0].hurt > 0.0);
}

#[test]
fn ignition_persists_without_heat_emits_sparks_and_water_extinguishes() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn([200.0, 159.0]).unwrap();
    k.feedback(id, [200.0, 169.0], 0.8, 0.0, 1);
    for n in 1..=16 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(k.entities[0].burning > 3.0);
    assert!(k.entities[0].burn_fuel < 6.0);
    let mut sparks = Vec::new();
    let mut sources = Vec::new();
    k.emit_effects(&mut sparks, &mut sources, &mut Vec::new(), [0.0; 2], 19);
    assert!(sparks.iter().any(|s| s.kind == 49 && s.vy < 0.0));
    assert_eq!(sources.len(), 3);
    assert!(
        sources
            .iter()
            .any(|s| s.position[1] < k.entities[0].position[1])
    );
    let e = &k.entities[0];
    k.feedback(id, [e.position[0], e.position[1] + 10.5], 0.0, 1.0, 17);
    tick(&mut k, &w, &mut physics, &mut p, 17);
    assert_eq!(k.entities[0].burning, 0.0);
    sources.clear();
    sparks.clear();
    k.emit_effects(&mut sparks, &mut sources, &mut Vec::new(), [0.0; 2], 18);
    assert!(sources.is_empty() && sparks.is_empty());
}

#[test]
fn burn_fuel_is_bounded_and_old_enemy_states_have_defaults() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn([200.0, 159.0]);
    k.entities[0].burn_fuel = 0.02;
    k.entities[0].burning = 4.0;
    for n in 1..=3 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert_eq!(k.entities[0].burning, 0.0);
    assert_eq!(k.entities[0].burn_fuel, 0.0);
    let mut json = serde_json::to_value(&k).unwrap();
    let e = json["entities"][0].as_object_mut().unwrap();
    for key in ["burning", "burn_fuel", "thread"] {
        e.remove(key);
    }
    let restored: Kikimoras = serde_json::from_value(json).unwrap();
    assert!(restored.valid());
    assert_eq!(restored.entities[0].burn_fuel, 6.0);
    assert!(restored.entities[0].thread.is_none());
}

#[test]
fn saved_thread_rejects_unbounded_geometry() {
    let mut t = strata_native::red_thread::RedThread::new(true, 40.0);
    t.update([100.0, 100.0], 0.3, |_| false);
    assert!(t.valid());
    let roundtrip: strata_native::red_thread::RedThread =
        serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
    assert_eq!(t.points, roundtrip.points);
    t.points[1][0] = 1e30;
    assert!(!t.valid());
}

#[test]
fn exploding_sprite_preserves_every_source_pixel_in_physical_pieces() {
    use strata_native::enemy_debris::{BloodTrails, Burst};
    let burst = Burst {
        kind: strata_native::kikimora::Kind::Kikimora,
        position: [170.0, 159.0],
        frame: 12,
        right: false,
        source: [170.0, 170.0],
        radius: 32.0,
    };
    let pieces = burst.pieces();
    let source = strata_native::kikimora::atlas();
    assert!(pieces.len() >= 4);
    let mut reconstructed = vec![0u32; 560];
    for r in &pieces {
        for y in 0..r.height {
            for x in 0..r.width {
                let i = y * r.width + x;
                if r.cells[i] == 0 {
                    continue;
                }
                let sx = r.origin[0] + x as i32 - 160;
                let sy = r.origin[1] + y as i32 - 152;
                let dst = sy as usize * 20 + sx as usize;
                assert_eq!(reconstructed[dst], 0, "duplicate source pixel");
                reconstructed[dst] = r.colors[i] | 0xff000000;
            }
        }
    }
    assert_eq!(reconstructed, &source[12 * 560..13 * 560]);
    let mut physics = Physics::new(20.0, 161.0);
    let mut grains = Vec::new();
    let mut trails = BloodTrails::default();
    trails.spawn(burst, &mut physics, &mut grains);
    assert_eq!(trails.len(), pieces.len());
    let mut blood = Vec::new();
    for tick in 1..=3 {
        trails.step(&physics, &mut blood, [0.0; 2], tick, 1.0 / 60.0);
    }
    assert_eq!(blood.len(), pieces.len());
    assert!(blood.iter().all(|p| p.kind == 52));
    for p in &physics.props {
        let b = &physics.scene.bodies[p.handle];
        assert!(b.linvel().length() > 0.1);
    }
    let velocities: Vec<_> = physics
        .props
        .iter()
        .map(|p| physics.scene.bodies[p.handle].linvel() * strata_native::physics::PX)
        .collect();
    assert!(
        velocities.iter().any(|v| v.x.abs() > 140.0),
        "grenade fragments need a strong outward throw"
    );
    assert!(
        velocities.iter().any(|v| v.y < -220.0),
        "fragments need enough lift to travel before landing"
    );
    assert!(
        velocities.iter().all(|v| v.y <= -140.0),
        "lower pieces should launch rather than drop immediately"
    );
    trails.step(&physics, &mut blood, [0.0; 2], 4, 2.0);
    assert!(trails.is_empty());
}

#[test]
fn ground_enemy_stops_at_water_but_can_be_knocked_into_it() {
    let (mut w, mut physics, mut p) = arena();
    for x in 150..190 {
        w.set(x, 180, 0);
        for y in 171..200 {
            let (key, i) = World::location(x, y);
            w.chunks.get_mut(&key).unwrap().water[i] = 1.0;
        }
        w.set(x, 200, 2);
    }
    let mut k = Kikimoras::default();
    let id = k.spawn([220.0, 159.0]).unwrap();
    for n in 1..=240 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    let before = k.entities[0].position[0];
    assert!(before >= 190.0, "enemy walked into water: {before}");
    k.damage(id, 1.0, [-240.0, 0.0]);
    for n in 241..=260 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(
        k.entities[0].position[0] < before - 5.0,
        "water acted as a collision wall"
    );
}
