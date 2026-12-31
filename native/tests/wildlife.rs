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

fn quiet_tick(k: &mut Kikimoras, w: &World, physics: &mut Physics, p: &mut Player, n: u64) {
    k.before_physics(w, physics, None, [0.0; 2], n, 1.0 / 60.0);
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
    k.after_physics(w, physics, None, [0.0; 2], n);
}
#[test]
fn wildlife_atlases_preserve_source_frames() {
    for (atlas, w, h) in [
        (strata_native::hare::atlas(), 16, 16),
        (strata_native::wolf::atlas(), 32, 20),
        (strata_native::raven::atlas(), 18, 18),
        (strata_native::magpie::atlas(), 24, 18),
    ] {
        assert_eq!(atlas.len(), 28 * w * h);
        for frame in atlas.chunks(w * h) {
            assert!(frame.iter().any(|p| p >> 24 != 0));
        }
    }
}
#[test]
fn hare_escapes_by_jumping_and_cannot_attack() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Hare, [145.0, 171.0]);
    let mut hops = 0;
    let mut old = 0.0;
    let mut damage = 0.0;
    for n in 1..=180 {
        damage += tick(&mut k, &w, &mut physics, &mut p, n);
        let e = &k.entities[0];
        if old >= 0.0 && e.velocity[1] < -100.0 {
            hops += 1;
        }
        old = e.velocity[1];
        assert_ne!(e.mode, Mode::Attack);
        if e.grounded && e.velocity[1].abs() < 1.0 {
            assert!(e.velocity[0].abs() < 1.0);
        }
    }
    assert!(hops >= 3, "hops={hops}");
    assert!(k.entities[0].position[0] > 180.0);
    assert_eq!(damage, 0.0);
}
#[test]
fn wolves_share_detection_only_with_their_pack_and_forget() {
    let (w, mut physics, mut p) = arena();
    let mut k = Kikimoras::default();
    for (x, pack) in [(145.0, 1), (310.0, 1), (350.0, 2)] {
        k.spawn_kind(Kind::Wolf, [x, 168.0]);
        k.entities.last_mut().unwrap().pack = pack;
    }
    for n in 1..=5 {
        tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(k.entities[1].alert > 0.0);
    assert_eq!(k.entities[1].last_seen[0], p.x);
    assert!(k.entities[1].position[0] < 310.0);
    assert_eq!(k.entities[2].alert, 0.0);
    for n in 6..=190 {
        quiet_tick(&mut k, &w, &mut physics, &mut p, n);
    }
    assert!(
        k.entities.iter().all(|e| e.alert == 0.0),
        "pack must not refresh its own alert forever"
    );
}
#[test]
fn wolves_bite_during_a_leap_once_per_attack() {
    for x in [150.0, 50.0] {
        let (w, mut physics, mut p) = arena();
        let mut k = Kikimoras::default();
        k.spawn_kind(Kind::Wolf, [x, 168.0]);
        let mut min_y = 168.0f32;
        let mut max_v = 0.0f32;
        let mut damage = 0.0;
        for n in 1..=65 {
            damage += tick(&mut k, &w, &mut physics, &mut p, n);
            min_y = min_y.min(k.entities[0].position[1]);
            max_v = max_v.max(k.entities[0].velocity[0].abs());
        }
        assert!(min_y < 158.0, "wolf did not leap");
        assert!(max_v > 130.0);
        assert_eq!(damage, 10.0, "bite damage from {x}");
    }
}
#[test]
fn raven_flies_then_perches_on_a_rock_and_flees_from_player() {
    for kind in [Kind::Raven, Kind::Magpie] {
        use strata_native::{fracture::Raster, outcrops::RockPlane};
        let (w, mut physics, mut p) = arena();
        let id = physics
            .make_outcrop(
                Raster {
                    width: 24,
                    height: 8,
                    origin: [170, 172],
                    cells: vec![2; 192],
                    colors: Vec::new(),
                    trunk: Vec::new(),
                },
                RockPlane::Actor,
                true,
            )
            .unwrap();
        let mut k = Kikimoras::default();
        k.spawn_kind(kind, [182.0, 145.0]);
        for n in 1..=210 {
            quiet_tick(&mut k, &w, &mut physics, &mut p, n);
        }
        let e = &k.entities[0];
        assert!(
            e.flight.as_ref().unwrap().landed,
            "raven never landed: {:?}",
            e.position
        );
        assert!(
            matches!(e.flight.as_ref().unwrap().perch,Some(strata_native::raven::Perch::Body{id:pid,..}) if pid==id)
        );
        assert!((e.position[1] + 6.0 - 172.0).abs() < 1.0);
        assert_eq!(e.mode, Mode::Rest);
        p.x = e.position[0] - 12.0;
        k.before_physics(&w, &mut physics, Some(&p), [0.0; 2], 211, 1.0 / 60.0);
        assert!(!k.entities[0].flight.as_ref().unwrap().landed);
        assert_eq!(k.entities[0].mode, Mode::Walk);
    }
}
#[test]
fn raven_attaches_to_tree_skeleton_and_takes_off_when_branch_breaks() {
    for kind in [Kind::Raven, Kind::Magpie] {
        use strata_native::fracture::Raster;
        let (w, mut physics, mut p) = arena();
        let mut r = Raster {
            width: 50,
            height: 80,
            origin: [170, 100],
            cells: vec![0; 4000],
            colors: Vec::new(),
            trunk: Vec::new(),
        };
        for y in 0..80 {
            for x in 24..28 {
                r.cells[y * 50 + x] = 8;
            }
        }
        for y in 30..33 {
            for x in 3..47 {
                r.cells[y * 50 + x] = 8;
            }
        }
        let id = physics.make_tree(r, [195.0, 179.0], false).unwrap();
        let low = strata_native::raven::choose_perch(&w, &physics, [150.0, 175.0], None).unwrap();
        if let strata_native::raven::Perch::Body { local, .. } = low {
            let prop = physics.props.iter().find(|p| p.id == id).unwrap();
            let r = prop.raster.as_ref().unwrap();
            let x = (local[0] + prop.size[0] * 0.5).floor() as usize;
            let y = (local[1] + prop.size[1] * 0.5).floor() as usize;
            assert!(
                y == 0 || matches!(r.cells[(y - 1) * r.width + x], 0 | 14),
                "raven selected an interior trunk pixel"
            );
        }

        let perch = strata_native::raven::choose_perch(&w, &physics, [150.0, 80.0], None).unwrap();
        assert!(matches!(perch,strata_native::raven::Perch::Body{id:pid,..} if pid==id));
        let point = perch.point(&w, &physics).unwrap();
        let mut k = Kikimoras::default();
        k.spawn_kind(kind, [point[0], point[1] - 6.2]);
        let f = k.entities[0].flight.as_mut().unwrap();
        f.perch = Some(perch.clone());
        f.landed = true;
        f.rest = 5.0;
        quiet_tick(&mut k, &w, &mut physics, &mut p, 1);
        let prop = physics.props.iter_mut().find(|p| p.id == id).unwrap();
        let rig = prop.skeleton.as_mut().unwrap();
        rig.bones[0].angle = 0.12;
        rig.pose();
        let moved = perch.point(&w, &physics).unwrap();
        quiet_tick(&mut k, &w, &mut physics, &mut p, 2);
        assert!((k.entities[0].position[0] - moved[0]).abs() < 1.0);
        if let strata_native::raven::Perch::Body { local, .. } = perch {
            let prop = physics.props.iter_mut().find(|p| p.id == id).unwrap();
            let r = prop.raster.as_mut().unwrap();
            let x = (local[0] + prop.size[0] * 0.5).floor() as usize;
            let y = (local[1] + prop.size[1] * 0.5).floor() as usize;
            r.cells[y * r.width + x] = 0;
        }
        quiet_tick(&mut k, &w, &mut physics, &mut p, 3);
        assert!(!k.entities[0].flight.as_ref().unwrap().landed);
    }
}
#[test]
fn mixed_wildlife_save_restores_pack_and_perch_state_and_legacy_defaults() {
    let (w, physics, p) = arena();
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = physics;
    s.player = p;
    s.camera = [0.0; 2];
    for (i, kind) in [Kind::Hare, Kind::Wolf, Kind::Raven]
        .into_iter()
        .enumerate()
    {
        s.enemies.spawn_kind(kind, [160.0 + i as f32 * 40.0, 140.0]);
    }
    s.enemies.entities[1].pack = 17;
    let rock = s
        .physics
        .make_outcrop(
            strata_native::fracture::Raster {
                width: 24,
                height: 8,
                origin: [230, 172],
                cells: vec![2; 192],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            strata_native::outcrops::RockPlane::Actor,
            true,
        )
        .unwrap();
    let flight = s.enemies.entities[2].flight.as_mut().unwrap();
    flight.landed = true;
    flight.rest = 3.0;
    flight.target = [242.0, 165.8];
    flight.perch = Some(strata_native::raven::Perch::Body {
        id: rock,
        local: [0.0, -4.0],
    });

    let loaded = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(loaded.enemies.entities[1].pack, 17);
    let flight = loaded.enemies.entities[2].flight.as_ref().unwrap();
    assert!(flight.landed);
    assert_eq!(flight.rest, 3.0);
    assert!(
        flight
            .perch
            .as_ref()
            .unwrap()
            .point(&loaded.world, &loaded.physics)
            .is_some()
    );
    assert!(loaded.enemies.valid());
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    for key in ["hare", "wolf", "raven"] {
        cfg.as_object_mut().unwrap().remove(key);
    }
    let catalog = Catalog::parse(MATERIALS_JSON, &cfg.to_string()).unwrap();
    assert_eq!(catalog.hare.damage, 0.0);
    assert_eq!(catalog.raven.damage, 0.0);
    assert!(catalog.wolf.lunge_speed > 0.0);
}
#[test]
fn automatic_wolves_form_one_pack_in_an_old_region() {
    let mut w = World::new(137);
    let y = w.terrain.surface(2048 + 250);
    for x in [215, 250, 285] {
        w.bootstrap(2048 + x, w.terrain.surface(2048 + x) - 10);
    }
    let mut k = Kikimoras::default();
    for set in [
        &mut k.generated,
        &mut k.leshy_generated,
        &mut k.fox_generated,
        &mut k.poludnitsa_generated,
        &mut k.hare_generated,
        &mut k.raven_generated,
        &mut k.magpie_generated,
    ] {
        set.insert(4);
    }
    let physics = Physics::new(20.0, y as f32 - 19.0);
    k.populate(&w, &physics, [2048.0, y as f32 - 170.0]);
    assert!(k.entities.len() >= 2);
    assert!(
        k.entities
            .iter()
            .all(|e| e.kind == Kind::Wolf && e.pack == 5)
    );
    let n = k.entities.len();
    k.populate(&w, &physics, [2048.0, y as f32 - 170.0]);
    assert_eq!(k.entities.len(), n);
}

#[test]
fn starting_region_has_one_hostile_and_keeps_peaceful_wildlife() {
    for seed in [1, 42, 137, 4096] {
        let mut w =
            World::with_terrain(strata_native::terrain::Terrain::with_version(seed, 6).unwrap());
        for x in (0..512).step_by(32) {
            w.bootstrap(x, w.terrain.surface(x) - 10);
        }
        let y = w.terrain.surface(200);
        let physics = Physics::new(42.0, y as f32 - 19.0);
        let mut k = Kikimoras::default();
        let camera = [0.0, y as f32 - 170.0];
        k.populate(&w, &physics, camera);
        let hostile: Vec<_> = k.entities.iter().filter(|e| !e.kind.peaceful()).collect();
        assert_eq!(hostile.len(), 1, "seed={seed}");
        assert_eq!(hostile[0].kind, Kind::Kikimora);
        assert!(k.entities.iter().any(|e| e.kind == Kind::Raven));
        assert!(k.entities.iter().any(|e| e.kind == Kind::Fox));
        let count = k.entities.len();
        k.populate(&w, &physics, camera);
        assert_eq!(k.entities.len(), count);
    }
}

#[test]
fn raven_hides_in_canopy_then_bursts_out_with_spring_and_leaf_impulses() {
    for kind in [Kind::Raven, Kind::Magpie] {
        use strata_native::{fracture::Raster, raven::Perch};
        let (w, mut physics, mut player) = arena();
        let mut r = Raster {
            width: 50,
            height: 80,
            origin: [170, 100],
            cells: vec![0; 4000],
            colors: Vec::new(),
            trunk: Vec::new(),
        };
        for y in 4..35 {
            for x in 4..46 {
                r.cells[y * 50 + x] = 14;
            }
        }
        for y in 0..80 {
            for x in 24..28 {
                r.cells[y * 50 + x] = 8;
            }
        }
        for y in 30..33 {
            for x in 3..47 {
                r.cells[y * 50 + x] = 8;
            }
        }
        let id = physics.make_tree(r, [195.0, 179.0], false).unwrap();
        let perch = strata_native::raven::choose_perch(&w, &physics, [150.0, 110.0], None).unwrap();
        assert!(matches!(perch, Perch::Canopy { id: pid, .. } if pid == id));
        let point = perch.point(&w, &physics).unwrap();
        let mut k = Kikimoras::default();
        k.spawn_kind(kind, [point[0], point[1] - 6.2]);
        k.entities[0].flight.as_mut().unwrap().perch = Some(perch);
        quiet_tick(&mut k, &w, &mut physics, &mut player, 1);
        assert!(k.entities[0].flight.as_ref().unwrap().landed);
        assert_eq!(k.entities[0].opacity(), 0.0);
        assert!(!physics.released_pixels.is_empty());
        assert!(physics.released_pixels.len() <= 9);
        let rig = physics
            .props
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .skeleton
            .as_ref()
            .unwrap();
        assert!(rig.bones.iter().any(|b| b.velocity.abs() > 0.1));
        let snapshot = serde_json::to_string(&k).unwrap();
        let restored: Kikimoras = serde_json::from_str(&snapshot).unwrap();
        assert!(restored.valid());
        assert!(matches!(
            restored.entities[0].flight.as_ref().unwrap().perch,
            Some(Perch::Canopy { .. })
        ));
        physics.released_pixels.clear();
        quiet_tick(&mut k, &w, &mut physics, &mut player, 2);
        assert!(
            physics.released_pixels.is_empty(),
            "rest must not shed continuously"
        );
        player.x = k.entities[0].position[0] - 10.0;
        k.before_physics(&w, &mut physics, Some(&player), [0.0; 2], 3, 1.0 / 60.0);
        let bird = &k.entities[0];
        assert!(!bird.flight.as_ref().unwrap().landed);
        assert!(bird.flight.as_ref().unwrap().burst > 0.4);
        assert_eq!(bird.opacity(), 1.0);
        assert!(!physics.released_pixels.is_empty());
        assert!(physics.released_pixels.len() <= 14);
        let count = physics.released_pixels.len();
        for n in 4..8 {
            quiet_tick(&mut k, &w, &mut physics, &mut player, n);
        }
        assert_eq!(
            physics.released_pixels.len(),
            count,
            "departure impulse fires once"
        );
        assert!(k.entities[0].velocity[0].abs() > 65.0);
        let mut timed: Kikimoras = serde_json::from_str(&snapshot).unwrap();
        timed.entities[0].flight.as_mut().unwrap().rest = 0.001;
        quiet_tick(&mut timed, &w, &mut physics, &mut player, 8);
        assert!(!timed.entities[0].flight.as_ref().unwrap().landed);
        assert!(timed.entities[0].flight.as_ref().unwrap().burst > 0.4);
        let mut legacy: serde_json::Value = serde_json::from_str(&snapshot).unwrap();
        legacy["entities"][0]["flight"]
            .as_object_mut()
            .unwrap()
            .remove("burst");
        assert!(serde_json::from_value::<Kikimoras>(legacy).unwrap().valid());
        // An absent crown must never retain an invisible bird.
        let prop = physics.props.iter_mut().find(|p| p.id == id).unwrap();
        prop.raster
            .as_mut()
            .unwrap()
            .cells
            .iter_mut()
            .filter(|c| **c == 14)
            .for_each(|c| *c = 0);
        let perch: Kikimoras = serde_json::from_str(&snapshot).unwrap();
        assert!(
            perch.entities[0]
                .flight
                .as_ref()
                .unwrap()
                .perch
                .as_ref()
                .unwrap()
                .point(&w, &physics)
                .is_none()
        );
    }
}

#[test]
fn birds_have_fast_level_flight_and_magpies_populate_old_maps_once() {
    for kind in [Kind::Raven, Kind::Magpie] {
        let (w, mut physics, mut player) = arena();
        let mut k = Kikimoras::default();
        k.spawn_kind(kind, [170.0, 100.0]);
        let f = k.entities[0].flight.as_mut().unwrap();
        f.target = [350.0, 100.0];
        f.search_in = 9.0;
        for n in 1..=30 {
            quiet_tick(&mut k, &w, &mut physics, &mut player, n);
        }
        assert!(k.entities[0].velocity[0] > 75.0, "slow bird: {:?}", kind);
        assert!(k.entities[0].position[0] > 195.0);
        assert_eq!(kind.settings().damage, 0.0);
    }
    let mut w = World::with_terrain(strata_native::terrain::Terrain::with_version(137, 6).unwrap());
    for x in (0..512).step_by(32) {
        w.bootstrap(x, w.terrain.surface(x) - 10);
    }
    let y = w.terrain.surface(400);
    let physics = Physics::new(20.0, y as f32 - 19.0);
    let mut k = Kikimoras::default();
    for set in [
        &mut k.generated,
        &mut k.leshy_generated,
        &mut k.fox_generated,
        &mut k.poludnitsa_generated,
        &mut k.hare_generated,
        &mut k.wolf_generated,
        &mut k.raven_generated,
    ] {
        set.insert(0);
    }
    k.populate(&w, &physics, [0.0, y as f32 - 170.0]);
    assert_eq!(k.entities.len(), 1);
    assert_eq!(k.entities[0].kind, Kind::Magpie);
    let saved = serde_json::to_string(&k).unwrap();
    let mut loaded: Kikimoras = serde_json::from_str(&saved).unwrap();
    assert!(loaded.valid());
    loaded.populate(&w, &physics, [0.0, y as f32 - 170.0]);
    assert_eq!(loaded.entities.len(), 1);
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut cfg: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    cfg.as_object_mut().unwrap().remove("magpie");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &cfg.to_string())
            .unwrap()
            .magpie
            .speed,
        96.0
    );
    cfg["magpie"] = serde_json::to_value(strata_native::magpie::settings()).unwrap();
    cfg["magpie"]["damage"] = 1.0.into();
    assert!(Catalog::parse(MATERIALS_JSON, &cfg.to_string()).is_err());
}
