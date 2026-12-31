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
fn atlas_uses_full_28_by_40_frames() {
    assert_eq!(strata_native::poludnitsa::atlas().len(), 28 * 28 * 40);
    for f in strata_native::poludnitsa::atlas().chunks(1120) {
        assert!(f.iter().any(|p| p >> 24 != 0));
    }
    assert_eq!(Kind::Poludnitsa.frame_size(), [28, 40]);
}
#[test]
fn sickle_attack_leaps_toward_player_and_hits_only_once() {
    for start in [150.0, 50.0] {
        let (w, mut physics, mut p) = arena();
        let mut k = Kikimoras::default();
        k.spawn_kind(Kind::Poludnitsa, [start, 150.0]);
        let mut damage = 0.0;
        let mut min_y = 150.0f32;
        let mut max_speed = 0.0f32;
        let mut launches = 0;
        let mut launched = false;
        for n in 1..=65 {
            damage += tick(&mut k, &w, &mut physics, &mut p, n);
            let e = &k.entities[0];
            min_y = min_y.min(e.position[1]);
            max_speed = max_speed.max(e.velocity[0].abs());
            if e.lunge_launched && !launched {
                launches += 1;
                assert_eq!(e.velocity[0] > 0.0, start < 100.0);
                assert!(e.velocity[1] < -100.0);
            }
            launched = e.lunge_launched;
        }
        assert_eq!(launches, 1);
        assert!(min_y < 140.0, "no visible leap: {min_y}");
        assert!(max_speed > 150.0);
        assert_eq!(damage, 16.0, "one sickle hit expected, start={start}");
        assert!(k.entities[0].thread.is_none());
    }
}
#[test]
fn wall_prevents_detection_and_sickle_damage() {
    let (mut w, mut physics, mut p) = arena();
    for y in 100..180 {
        w.set(130, y, 2);
    }
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Poludnitsa, [170.0, 150.0]);
    for n in 1..=180 {
        assert_eq!(tick(&mut k, &w, &mut physics, &mut p, n), 0.0);
        assert!(!k.entities[0].lunge_launched);
    }
    assert_eq!(k.entities[0].alert, 0.0);
}
#[test]
fn hit_interrupts_the_lunge_and_blade() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    let id = k.spawn_kind(Kind::Poludnitsa, [150.0, 150.0]).unwrap();
    for n in 1..=15 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(k.entities[0].lunge_launched);
    k.damage(id, 1.0, [80.0, -20.0]);
    assert!(!k.entities[0].lunge_launched);
    assert!(k.entities[0].last_sickle.is_none());
    assert_ne!(k.entities[0].mode, Mode::Attack);
}
#[test]
fn explosions_ignite_survivors_and_every_physical_piece() {
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Poludnitsa, [170.0, 150.0]);
    k.blast([170.0, 170.0], 10.0);
    assert!(k.entities[0].health > 0.0 && k.entities[0].burning > 0.0);
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.enemies.spawn_kind(Kind::Poludnitsa, [170.0, 150.0]);
    s.blast(170.0, 170.0, 32.0);
    assert!(s.enemies.entities[0].shattered);
    assert!(s.blood_trails.len() >= 4);
    let burning = s.fire.saved_sites();
    for p in &s.physics.props {
        assert!(
            burning
                .iter()
                .any(|(f, _)| matches!(f,strata_native::fire::Fuel::Body(id,_,_) if *id==p.id))
        );
    }
    s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
    assert!(s.fire.sources.iter().any(|f| f.position[3] > 0.0));
}
#[test]
fn saved_mid_lunge_does_not_jump_again_and_old_catalog_has_defaults() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.camera = [0.0; 2];
    s.weather.enabled = false;
    s.enemies.spawn_kind(Kind::Poludnitsa, [150.0, 150.0]);
    for _ in 0..15 {
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
    }
    assert!(s.enemies.entities[0].lunge_launched);
    let previous = s.enemies.entities[0].velocity[1];
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.enemies.entities[0].kind, Kind::Poludnitsa);
    restored.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
    assert!(restored.enemies.entities[0].velocity[1] > previous);
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    cfg["poludnitsa"]["lunge_speed"] = 0.into();
    assert!(Catalog::parse(MATERIALS_JSON, &cfg.to_string()).is_err());
    cfg.as_object_mut().unwrap().remove("poludnitsa");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &cfg.to_string())
            .unwrap()
            .poludnitsa
            .health,
        70.0
    );
}
#[test]
fn sprite_fragments_preserve_the_raised_sickle_and_clothes() {
    use strata_native::enemy_debris::Burst;
    let b = Burst {
        kind: Kind::Poludnitsa,
        position: [170.0, 150.0],
        frame: 9,
        right: true,
        source: [170.0, 170.0],
        radius: 32.0,
    };
    let parts = b.pieces();
    assert!(parts.len() >= 4);
    let mut pixels = vec![0u32; 1120];
    for r in parts {
        for y in 0..r.height {
            for x in 0..r.width {
                let i = y * r.width + x;
                if r.cells[i] == 0 {
                    continue;
                }
                let sx = r.origin[0] + x as i32 - 156;
                let sy = r.origin[1] + y as i32 - 140;
                let dst = sy as usize * 28 + sx as usize;
                assert_eq!(pixels[dst], 0);
                pixels[dst] = r.colors[i] | 0xff000000;
            }
        }
    }
    let atlas = strata_native::poludnitsa::atlas();
    for y in 0..40 {
        for x in 0..28 {
            assert_eq!(pixels[y * 28 + x], atlas[9 * 1120 + y * 28 + 27 - x]);
        }
    }
}

#[test]
fn a_wall_added_mid_lunge_blocks_the_blade() {
    let (mut w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Poludnitsa, [150.0, 150.0]);
    for n in 1..=15 {
        assert_eq!(tick(&mut k, &w, &mut physics, &mut p, n), 0.0);
    }
    for y in 90..180 {
        w.set(110, y, 2);
    }
    for n in 16..=60 {
        assert_eq!(tick(&mut k, &w, &mut physics, &mut p, n), 0.0);
    }
}
#[test]
fn existing_region_gets_poludnitsa_only_once() {
    let mut w = World::with_terrain(strata_native::terrain::Terrain::with_version(137, 6).unwrap());
    let noise = strata_native::noise::Noise(137 ^ 0x6b696b69);
    let section = (1..32)
        .find(|&s| !noise.hash(s, 41).is_multiple_of(3))
        .unwrap();
    let offset = section * 512;
    let y = w.terrain.surface(offset + 460);
    w.bootstrap(offset + 460, y - 10);
    let mut k = Kikimoras::default();
    k.generated.insert(section);
    k.leshy_generated.insert(section);
    k.fox_generated.insert(section);
    let physics = Physics::new(20.0, y as f32 - 19.0);
    let camera = [offset as f32, y as f32 - 170.0];
    k.populate(&w, &physics, camera);
    assert_eq!(
        k.entities
            .iter()
            .filter(|e| e.kind == Kind::Poludnitsa)
            .count(),
        1
    );
    let count = k.entities.len();
    k.populate(&w, &physics, camera);
    assert_eq!(k.entities.len(), count);
}
