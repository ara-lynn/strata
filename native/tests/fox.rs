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
fn fox_atlas_and_horizontal_collider_have_source_dimensions() {
    assert_eq!(strata_native::fox::atlas().len(), 28 * 22 * 14);
    for f in strata_native::fox::atlas().chunks(308) {
        assert!(f.iter().any(|p| p >> 24 != 0));
    }
    assert_eq!(Kind::Fox.frame_size(), [22, 14]);
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Fox, [250.0, 172.0]);
    for n in 1..=90 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!((k.entities[0].position[1] + 8.0 - 180.0).abs() < 1.0);
}
#[test]
fn fox_flees_in_both_directions_and_never_attacks() {
    for (x, right) in [(145.0, true), (55.0, false)] {
        let (w, mut physics, mut p) = arena();
        let mut k = Kikimoras::default();
        k.spawn_kind(Kind::Fox, [x, 172.0]);
        let mut damage = 0.0;
        for n in 1..=20 {
            damage += tick(&mut k, &w, &mut physics, &mut p, n);
            assert_ne!(k.entities[0].mode, Mode::Attack);
            assert!(k.entities[0].thread.is_none());
        }
        let e = &k.entities[0];
        assert_eq!(e.velocity[0] > 0.0, right);
        assert_eq!(e.facing_right, right);
        assert_eq!(damage, 0.0);
        assert!((e.position[0] - p.x).abs() > (x - p.x).abs() + 10.0);
    }
}
#[test]
fn walls_hide_player_and_fox_roams_without_pursuit() {
    let (mut w, mut physics, mut p) = arena();
    for y in 120..180 {
        w.set(130, y, 2);
    }
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Fox, [170.0, 172.0]);
    for n in 1..=80 {
        assert_eq!(tick(&mut k, &w, &mut physics, &mut p, n), 0.0);
    }
    assert_eq!(k.entities[0].alert, 0.0);
}
#[test]
fn wounded_fox_escapes_instead_of_retaliating() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn_kind(Kind::Fox, [145.0, 172.0]).unwrap();
    k.damage(id, 2.0, [65.0, -20.0]);
    for n in 1..=40 {
        assert_eq!(tick(&mut k, &w, &mut physics, &mut p, n), 0.0);
        assert_ne!(k.entities[0].mode, Mode::Attack);
    }
    assert!(k.entities[0].position[0] > 170.0);
}
#[test]
fn explosion_splits_fox_and_preserves_its_oriented_pixels() {
    use strata_native::enemy_debris::Burst;
    let burst = Burst {
        kind: Kind::Fox,
        position: [170.0, 172.0],
        frame: 12,
        right: true,
        source: [170.0, 180.0],
        radius: 32.0,
    };
    let parts = burst.pieces();
    assert!(parts.len() >= 4);
    let mut result = vec![0u32; 308];
    let atlas = strata_native::fox::atlas();
    let foot = strata_native::fox::FOOT_ADJUST[12] as i32;
    for r in parts {
        for y in 0..r.height {
            for x in 0..r.width {
                let i = y * r.width + x;
                if r.cells[i] == 0 {
                    continue;
                }
                let sx = r.origin[0] + x as i32 - 159;
                let sy = r.origin[1] + y as i32 - 166 - foot;
                let dst = sy as usize * 22 + sx as usize;
                assert_eq!(result[dst], 0);
                result[dst] = 0xff000000 | r.colors[i];
            }
        }
    }
    for y in 0..14 {
        for x in 0..22 {
            assert_eq!(result[y * 22 + x], atlas[12 * 308 + y * 22 + 21 - x]);
        }
    }
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.enemies.spawn_kind(Kind::Fox, [170.0, 172.0]);
    s.blast(170.0, 180.0, 32.0);
    assert!(s.enemies.entities[0].shattered);
    assert!(s.blood_trails.len() >= 4);
    assert_eq!(s.enemies.entities[0].opacity(), 0.0);
}
#[test]
fn fox_save_catalog_and_old_region_population_are_compatible() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.enemies.spawn_kind(Kind::Fox, [200.0, 172.0]);
    let saved = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(saved.enemies.entities[0].kind, Kind::Fox);
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    cfg["fox"]["damage"] = 1.into();
    assert!(Catalog::parse(MATERIALS_JSON, &cfg.to_string()).is_err());
    cfg.as_object_mut().unwrap().remove("fox");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &cfg.to_string())
            .unwrap()
            .fox
            .damage,
        0.0
    );
    let mut w = World::with_terrain(strata_native::terrain::Terrain::with_version(137, 6).unwrap());
    let y = w.terrain.surface(80);
    w.bootstrap(80, y - 10);
    let mut k = Kikimoras::default();
    k.generated.insert(0);
    k.leshy_generated.insert(0);
    k.populate(
        &w,
        &Physics::new(20.0, y as f32 - 19.0),
        [0.0, y as f32 - 170.0],
    );
    assert_eq!(k.entities.iter().filter(|e| e.kind == Kind::Fox).count(), 1);
    let n = k.entities.len();
    k.populate(
        &w,
        &Physics::new(20.0, y as f32 - 19.0),
        [0.0, y as f32 - 170.0],
    );
    assert_eq!(k.entities.len(), n);
}
