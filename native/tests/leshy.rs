use strata_native::{
    kikimora::{Kikimoras, Kind, Mode},
    physics::{Physics, PhysicsStep},
    save::Snapshot,
    simulation::{Player, Simulation},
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
fn source_atlas_is_28_by_40_and_all_animations_are_present() {
    let atlas = strata_native::leshy::atlas();
    assert_eq!(atlas.len(), 28 * 28 * 40);
    for frame in atlas.chunks(1120) {
        assert!(frame.iter().any(|p| p >> 24 != 0));
    }
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Leshy, [200.0, 148.0]);
    for (mode, age, frame) in [
        (Mode::Walk, 1.75, 7),
        (Mode::Attack, 0.2, 10),
        (Mode::Idle, 0.75, 15),
        (Mode::Rest, 1.5, 19),
        (Mode::Dead, 9.0, 27),
    ] {
        let e = &mut k.entities[0];
        e.mode = mode;
        e.mode_age = age;
        assert_eq!(e.frame(), frame);
    }
    assert_eq!(Kind::Leshy.frame_size(), [28, 40]);
}
#[test]
fn leshy_chases_and_melee_attacks_without_red_thread() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Leshy, [210.0, 148.0]);
    let mut damage = 0.0;
    for n in 1..=440 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
        assert!(k.entities[0].thread.is_none());
    }
    assert!((14.0..=56.0).contains(&damage), "damage={damage}");
    assert!(k.entities[0].position[0] < 140.0);
    assert!((k.entities[0].position[1] + 32.0 - 180.0).abs() < 1.0);
}
#[test]
fn hit_recoils_and_emits_physical_leaves_only_once() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn_kind(Kind::Leshy, [160.0, 148.0]).unwrap();
    tick(&mut k, &w, &mut physics, &mut p, 1);
    k.damage(id, 18.0, [100.0, -40.0]);
    tick(&mut k, &w, &mut physics, &mut p, 2);
    assert_eq!(k.entities[0].health, 92.0);
    assert!(k.entities[0].velocity[0] > 80.0 && k.entities[0].velocity[1] < 0.0);
    let mut sparks = Vec::new();
    let mut sources = Vec::new();
    let mut leaves = Vec::new();
    k.emit_effects(&mut sparks, &mut sources, &mut leaves, [0.0; 2], 2);
    assert_eq!(leaves.len(), 12);
    assert!(leaves.iter().all(|g| g.mat == 14 && g.vy < 0.0));
    assert!(leaves.iter().any(|g| g.vx < 0.0) && leaves.iter().any(|g| g.vx > 0.0));
    k.emit_effects(&mut sparks, &mut sources, &mut leaves, [0.0; 2], 3);
    assert_eq!(leaves.len(), 12);
    assert!(sparks.is_empty());
    for _ in 0..300 {
        k.damage(id, 0.01, [5.0, 0.0]);
    }
    leaves.resize_with(24000, || strata_native::simulation::Grain {
        x: 0.0,
        y: 0.0,
        vx: 0.0,
        vy: 0.0,
        mat: 14,
        color: 0,
        seed: 1,
        ember: 0.0,
        burning: 0.0,
    });
    k.emit_effects(&mut sparks, &mut sources, &mut leaves, [0.0; 2], 4);
    assert_eq!(leaves.len(), 24000);
}
#[test]
fn save_restores_mixed_species_and_legacy_maps() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.enemies.spawn([150.0, 159.0]);
    s.enemies.spawn_kind(Kind::Leshy, [210.0, 148.0]);
    let mut json = serde_json::to_value(Snapshot::capture(&s).unwrap()).unwrap();
    let restored: Snapshot = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        restored.restore().unwrap().enemies.entities[1].kind,
        Kind::Leshy
    );
    json["enemies"]["entities"][0]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    let legacy: Snapshot = serde_json::from_value(json).unwrap();
    assert_eq!(
        legacy.restore().unwrap().enemies.entities[0].kind,
        Kind::Kikimora
    );
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    cfg.as_object_mut().unwrap().remove("leshy");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &cfg.to_string())
            .unwrap()
            .leshy
            .health,
        110.0
    );
}
#[test]
fn population_adds_leshy_to_visited_regions_once() {
    let mut w = World::with_terrain(strata_native::terrain::Terrain::with_version(137, 6).unwrap());
    let noise = strata_native::noise::Noise(137 ^ 0x6b696b69);
    let section = (1..32)
        .find(|&s| !noise.hash(s, 31).is_multiple_of(3))
        .unwrap();
    let offset = section * 512;
    let y = w.terrain.surface(offset + 200);
    w.bootstrap(offset + 200, y - 25);
    let ly = w.terrain.surface(offset + 360);
    w.bootstrap(offset + 360, ly - 10);
    let physics = Physics::new(20.0, y as f32 - 19.0);
    let mut k = Kikimoras::default();
    k.generated.insert(section);
    k.populate(&w, &physics, [offset as f32, y as f32 - 170.0]);
    assert_eq!(
        k.entities.iter().filter(|e| e.kind == Kind::Leshy).count(),
        1
    );
    let count = k.entities.len();
    k.populate(&w, &physics, [offset as f32, y as f32 - 170.0]);
    assert_eq!(k.entities.len(), count);
}

#[test]
fn impact_leaves_fall_and_rest_on_terrain() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.weather.enabled = false;
    let id = s.enemies.spawn_kind(Kind::Leshy, [200.0, 148.0]).unwrap();
    s.enemies.damage(id, 18.0, [50.0, -20.0]);
    s.enemies.emit_effects(
        &mut s.sparks,
        &mut s.fire.sources,
        &mut s.grains,
        s.camera,
        1,
    );
    let first = s.grains.iter().map(|g| g.y).sum::<f32>() / 12.0;
    for _ in 0..360 {
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
    }
    let leaves: Vec<_> = s.grains.iter().filter(|g| g.mat == 14).collect();
    assert!(!leaves.is_empty());
    assert!(leaves.iter().any(|g| g.y > first + 15.0));
    assert!(leaves.iter().all(|g| g.y < 181.0));
}
