use strata_native::{
    insects::{Insects, Kind},
    particle_contacts::SolidQuery,
    save::Snapshot,
    simulation::{Player, Simulation},
    world::World,
};
struct Air;
impl SolidQuery for Air {
    fn point_solid(&self, _: f32, _: f32) -> bool {
        false
    }
}
fn world() -> World {
    let mut w = World::new(137);
    for cy in 0..2 {
        for cx in 0..8 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((cx, cy), c);
        }
    }
    w
}
fn player() -> Player {
    Player {
        x: 100.0,
        y: 90.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    }
}
fn distance(p: &Player, e: &strata_native::insects::Insect) -> f32 {
    (p.x - e.position[0]).hypot(p.y + 5.0 - e.position[1])
}
#[test]
fn flies_gather_around_slow_player() {
    for speed in [0.0, 10.0] {
        let w = world();
        let mut p = player();
        p.vx = speed;
        let mut bugs = Insects::default();
        bugs.spawn(Kind::Fly, [140.0, 95.0]);
        for _ in 0..240 {
            p.x += speed / 60.0;
            bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
        }
        assert!(bugs.entities[0].reacting);
        assert!(distance(&p, &bugs.entities[0]) < 19.0);
    }
}
#[test]
fn running_outruns_flies_and_breaks_pursuit() {
    let w = world();
    let mut p = player();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Fly, [90.0, 95.0]);
    for _ in 0..30 {
        bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
    }
    assert!(bugs.entities[0].reacting);
    p.vx = 76.0;
    for _ in 0..240 {
        p.x += p.vx / 60.0;
        bugs.step(&w, &Air, Some(&p), [p.x - 160.0, 0.0], 0.0, 1.0 / 60.0);
        assert!(bugs.entities[0].velocity[0].hypot(bugs.entities[0].velocity[1]) <= 42.001);
    }
    assert!(!bugs.entities[0].reacting);
    assert!(distance(&p, &bugs.entities[0]) > 120.0);
}
#[test]
fn fireflies_avoid_but_can_be_caught() {
    let w = world();
    let mut p = player();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Firefly, [110.0, 95.0]);
    for _ in 0..30 {
        bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
    }
    assert!(bugs.entities[0].position[0] > 120.0);
    let mut closest = 100.0f32;
    for _ in 0..120 {
        let e = &bugs.entities[0];
        let dx = e.position[0] - p.x;
        let dy = e.position[1] - (p.y + 5.0);
        let length = dx.hypot(dy).max(0.01);
        p.vx = dx / length * 76.0;
        p.vy = dy / length * 76.0;
        p.x += p.vx / 60.0;
        p.y += p.vy / 60.0;
        bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
        closest = closest.min(distance(&p, &bugs.entities[0]));
    }
    assert!(closest < 3.0, "closest={closest}");
}
#[test]
fn walls_block_acquisition_and_flight() {
    let mut w = world();
    for y in 0..256 {
        w.set(120, y, 2);
    }
    let p = player();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Fly, [125.0, 95.0]);
    for _ in 0..240 {
        bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
        assert!(bugs.entities[0].position[0] > 120.0);
        assert!(!bugs.entities[0].reacting);
    }
}
#[test]
fn solid_props_block_flight() {
    struct Wall;
    impl SolidQuery for Wall {
        fn point_solid(&self, x: f32, _: f32) -> bool {
            (119.0..122.0).contains(&x)
        }
    }
    let w = world();
    let p = player();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Fly, [130.0, 95.0]);
    for _ in 0..240 {
        bugs.step(&w, &Wall, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
        assert!(bugs.entities[0].position[0] >= 122.0);
    }
}
#[test]
fn offscreen_entities_freeze_and_keep_ids() {
    let w = world();
    let p = player();
    let mut bugs = Insects::default();
    let id = bugs.spawn(Kind::Firefly, [150.0, 90.0]).unwrap();
    let before = serde_json::to_value(&bugs).unwrap();
    for _ in 0..60 {
        bugs.step(&w, &Air, Some(&p), [2048.0, 0.0], 0.0, 1.0 / 60.0);
    }
    assert_eq!(serde_json::to_value(&bugs).unwrap(), before);
    bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
    assert_eq!(bugs.entities[0].id, id);
    assert!(bugs.entities[0].age > 0.0);
}
#[test]
fn generation_is_local_and_once_per_region() {
    let mut w = World::new(137);
    let y = w.terrain.surface(80);
    w.bootstrap(80, y - 20);
    let camera = [0.0, y as f32 - 200.0];
    let mut bugs = Insects::default();
    bugs.populate(&w, camera, &Air);
    let count = bugs.entities.len();
    assert!(count > 0 && count <= 25);
    let before = serde_json::to_value(&bugs).unwrap();
    bugs.populate(&w, camera, &Air);
    assert_eq!(serde_json::to_value(&bugs).unwrap(), before);
    assert!(
        bugs.entities
            .iter()
            .all(|e| !w.solid(e.position[0] as i32, e.position[1] as i32))
    );
}
#[test]
fn entity_state_round_trips_and_old_saves_default_empty() {
    let mut s = Simulation::new(137);
    s.insects.spawn(Kind::Fly, [50.0, 50.0]);
    s.insects.spawn(Kind::Firefly, [70.0, 60.0]);
    s.insects.entities[0].pursuit = 1.0;
    s.insects.entities[1].age = 2.5;
    s.insects.entities[1].glow.color = [20, 80, 255];
    s.insects.entities[0].burning = 0.6;
    s.insects.entities[0].heat = 0.02;
    s.insects.entities[0].raining = true;
    s.insects.entities[0].sheltered = true;
    s.insects.entities[0].shelter = Some([52.0, 48.0]);
    s.insects.generated.insert(0);
    let expected = serde_json::to_value(&s.insects).unwrap();
    let snapshot = Snapshot::capture(&s).unwrap();
    let mut json = serde_json::to_value(snapshot).unwrap();
    let restored: Snapshot = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(restored.restore().unwrap().insects).unwrap(),
        expected
    );
    json.as_object_mut().unwrap().remove("insects");
    let old: Snapshot = serde_json::from_value(json).unwrap();
    assert!(old.restore().unwrap().insects.entities.is_empty());
}
#[test]
fn catalog_validates_speed_and_glow() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    assert!(c.insects.fly.speed < 76.0 && c.insects.firefly.speed < 76.0);
    assert_eq!(c.insects.fly.glow.intensity, 0.0);
    assert!(c.insects.firefly.glow.intensity > 0.0);
    let mut json: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    json["insects"]["fly"]["speed"] = 1000.into();
    assert!(Catalog::parse(MATERIALS_JSON, &json.to_string()).is_err());
    json.as_object_mut().unwrap().remove("insects");
    let legacy = Catalog::parse(MATERIALS_JSON, &json.to_string()).unwrap();
    assert_eq!(legacy.insects.fly.speed, 42.0);
    assert!(legacy.insects.firefly.glow.intensity > 0.0);
}

fn rainy_world() -> World {
    let mut w = world();
    w.terrain.seed = (0..128)
        .find(|s| {
            [80.0, 130.0, 180.0]
                .into_iter()
                .all(|x| strata_native::noise::Noise(*s ^ 0x719).sample(x * 0.0017, 41.0) > 0.15)
        })
        .unwrap();
    w.terrain = strata_native::terrain::Terrain::with_version(w.terrain.seed, 5).unwrap();
    w
}
fn canopy(physics: &mut strata_native::physics::Physics) -> u32 {
    let mut cells = vec![0; 48 * 64];
    let mut trunk = vec![0; 48 * 64];
    for y in 4..24 {
        for x in 4..44 {
            cells[y * 48 + x] = 14;
        }
    }
    for y in 20..64 {
        for x in 22..26 {
            cells[y * 48 + x] = 8;
            trunk[y * 48 + x] = 1;
        }
    }
    physics
        .make_tree(
            strata_native::fracture::Raster {
                width: 48,
                height: 64,
                origin: [100, 40],
                cells,
                colors: vec![0; 48 * 64],
                trunk,
            },
            [124.0, 104.0],
            false,
        )
        .unwrap()
}
#[test]
fn rain_drives_both_species_below_real_canopy_and_stops_chase() {
    let w = rainy_world();
    let mut physics = strata_native::physics::Physics::new(20.0, 20.0);
    canopy(&mut physics);
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Fly, [80.0, 80.0]);
    bugs.spawn(Kind::Firefly, [83.0, 82.0]);
    let mut weather = strata_native::weather::Weather::default();
    let mut fire = strata_native::fire::FireSystem::default();
    let mut p = player();
    p.x = 45.0;
    for tick in 1..=240 {
        bugs.conditions(
            &w,
            &physics,
            &weather,
            &mut fire,
            [0.0; 2],
            0.0,
            tick,
            1.0 / 60.0,
        );
        bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
    }
    for e in &bugs.entities {
        assert!(e.raining && e.sheltered);
        assert!(!e.reacting);
        assert!(e.position[0] > 100.0 && e.position[1] > 64.0 && e.position[1] < 76.0);
    }
    weather.enabled = false;
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        241,
        1.0 / 60.0,
    );
    bugs.step(&w, &Air, Some(&p), [0.0; 2], 0.0, 1.0 / 60.0);
    assert!(
        bugs.entities
            .iter()
            .all(|e| !e.raining && e.shelter.is_none())
    );
    assert!(bugs.entities[0].reacting);
}
#[test]
fn destroyed_foliage_is_not_a_rain_refuge() {
    let w = rainy_world();
    let mut physics = strata_native::physics::Physics::new(20.0, 20.0);
    let id = canopy(&mut physics);
    let prop = physics.props.iter_mut().find(|p| p.id == id).unwrap();
    prop.physics_enabled = false;
    physics.scene.bodies[prop.handle].set_enabled(false);
    let weather = strata_native::weather::Weather::default();
    let mut fire = strata_native::fire::FireSystem::default();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Fly, [90.0, 80.0]);
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        1,
        1.0 / 60.0,
    );
    assert!(bugs.entities[0].shelter.is_some());
    bugs.entities[0].position = bugs.entities[0].shelter.unwrap();
    bugs.entities[0].burning = 0.8;
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        2,
        1.0 / 60.0,
    );
    assert!(
        bugs.entities[0].sheltered && bugs.entities[0].burning > 0.0,
        "canopy did not protect from rain"
    );
    let r = physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_mut()
        .unwrap();
    for m in &mut r.cells {
        if *m == 14 {
            *m = 0;
        }
    }
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        14,
        1.0 / 60.0,
    );
    assert!(bugs.entities[0].shelter.is_none());
    assert!(!bugs.entities[0].sheltered);
    assert_eq!(bugs.entities[0].burning, 0.0);
}
#[test]
fn thermal_feedback_ignites_and_burns_only_a_tiny_ash_residue() {
    let w = world();
    let physics = strata_native::physics::Physics::new(20.0, 20.0);
    let weather = strata_native::weather::Weather {
        enabled: false,
        ..Default::default()
    };
    let mut bugs = Insects::default();
    let id = bugs.spawn(Kind::Fly, [100.0, 80.0]).unwrap();
    let mut fire = strata_native::fire::FireSystem::default();
    bugs.feedback(id, [100.0, 80.0], 1.4, 0.0, 1);
    for tick in 1..=4 {
        fire.sources.clear();
        bugs.conditions(
            &w,
            &physics,
            &weather,
            &mut fire,
            [0.0; 2],
            0.0,
            tick,
            1.0 / 60.0,
        );
    }
    assert!(bugs.entities[0].burning > 0.0);
    assert!(bugs.entities[0].appearance().intensity > 0.0);
    assert!(!fire.sources.is_empty());
    let mut ash = 0;
    for tick in 5..100 {
        fire.sources.clear();
        bugs.conditions(
            &w,
            &physics,
            &weather,
            &mut fire,
            [0.0; 2],
            0.0,
            tick,
            1.0 / 60.0,
        );
        ash += bugs.ashes.len();
    }
    assert!(bugs.entities.is_empty());
    assert_eq!(ash, 1);
}
#[test]
fn rain_is_not_fire_immunity_but_extinguishes_after_direct_flame() {
    let w = rainy_world();
    let physics = strata_native::physics::Physics::new(20.0, 20.0);
    let weather = strata_native::weather::Weather::default();
    let mut bugs = Insects::default();
    bugs.spawn(Kind::Firefly, [100.0, 80.0]);
    let mut fire = strata_native::fire::FireSystem::default();
    for tick in 1..=4 {
        fire.sources.clear();
        fire.sources.push(strata_native::fire::FireSource {
            position: [100.0, 80.0, 4.0, 1.2],
            flow: [0.0; 4],
        });
        bugs.conditions(
            &w,
            &physics,
            &weather,
            &mut fire,
            [0.0; 2],
            0.0,
            tick,
            1.0 / 60.0,
        );
    }
    assert!(bugs.entities[0].raining && bugs.entities[0].burning > 0.0);
    fire.sources.clear();
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        5,
        1.0 / 60.0,
    );
    assert_eq!(bugs.entities[0].burning, 0.0);
    assert!(bugs.ashes.is_empty());
}
#[test]
fn gpu_water_extinguishes_and_offscreen_fire_cools() {
    let w = world();
    let physics = strata_native::physics::Physics::new(20.0, 20.0);
    let weather = strata_native::weather::Weather {
        enabled: false,
        ..Default::default()
    };
    let mut fire = strata_native::fire::FireSystem::default();
    let mut bugs = Insects::default();
    let id = bugs.spawn(Kind::Fly, [100.0, 80.0]).unwrap();
    bugs.entities[0].burning = 0.8;
    bugs.feedback(id, [100.0, 80.0], 1.0, 0.8, 1);
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        1,
        1.0 / 60.0,
    );
    assert_eq!(bugs.entities[0].burning, 0.0);
    assert_eq!(bugs.entities.len(), 1);
    bugs.entities[0].burning = 0.8;
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [2048.0, 0.0],
        0.0,
        2,
        1.0 / 60.0,
    );
    assert_eq!(bugs.entities[0].burning, 0.0);
}
#[test]
fn insect_probe_budget_rotates_without_aliasing() {
    let w = world();
    let physics = strata_native::physics::Physics::new(20.0, 20.0);
    let weather = strata_native::weather::Weather {
        enabled: false,
        ..Default::default()
    };
    let mut fire = strata_native::fire::FireSystem::default();
    let mut bugs = Insects::default();
    for _ in 0..256 {
        bugs.spawn(Kind::Fly, [100.0, 80.0]);
    }
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        1,
        1.0 / 60.0,
    );
    let first = bugs.probes.clone();
    assert_eq!(first.len(), 128);
    bugs.conditions(
        &w,
        &physics,
        &weather,
        &mut fire,
        [0.0; 2],
        0.0,
        2,
        1.0 / 60.0,
    );
    assert_eq!(bugs.probes.len(), 128);
    assert!(
        bugs.probes
            .iter()
            .all(|p| p[3] == 5 && !first.iter().any(|q| q[2] == p[2]))
    );
}
