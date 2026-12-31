mod common;
use strata_native::{
    fire::FireSource,
    physics::{BodyKind, PX, Physics},
    snow::{Flake, SNOW, Snow},
    world::World,
};
fn arena() -> (World, Physics) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 180, 2);
    }
    (w, Physics::new(20.0, 161.0))
}
fn flake(x: f32, y: f32) -> Flake {
    Flake {
        x,
        y,
        vx: 0.0,
        vy: 30.0,
        seed: 1,
        life: 12.0,
        heat_grace: 0.0,
    }
}
#[test]
fn material_and_legacy_catalog_are_compatible() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut m: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    m["materials"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v["id"] != 21);
    m["editor_palette"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != 21);
    let c = Catalog::parse(&m.to_string(), OBJECTS_JSON).unwrap();
    assert_eq!(c.definition(SNOW).key, "snow");
    assert!(c.material(SNOW).loose);
    assert!(c.shader_constants().contains("array<vec4<f32>,22>"));
}
#[test]
fn snowfall_deposits_real_material_and_follows_wind() {
    let (mut w, p) = arena();
    let mut s = Snow::default();
    s.enabled = false;
    s.flakes.push(flake(120.0, 177.0));
    let mut pours = Vec::new();
    for tick in 1..=30 {
        s.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut pours);
    }
    assert!((0..180).any(|y| w.get(120, y) == Some(SNOW)));
    s.flakes.push(flake(240.0, 100.0));
    for tick in 31..=90 {
        s.step(&mut w, &p, [0.0; 2], tick, 50.0, &[], &mut pours);
    }
    assert!(s.flakes[0].x > 250.0);
}
#[test]
fn snow_sticks_to_moving_crate_and_melts_to_water() {
    let (mut w, mut p) = arena();
    let id = p.spawn(BodyKind::Crate, 150.0, 160.0).unwrap();
    let prop = p.props.iter().find(|p| p.id == id).unwrap();
    let y = p.scene.bodies[prop.handle].translation().y * PX - prop.size[1] * 0.5;
    let mut s = Snow::default();
    s.enabled = false;
    s.flakes.push(flake(150.0, y - 1.0));
    let mut pours = Vec::new();
    for tick in 1..=10 {
        s.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut pours);
    }
    assert_eq!(s.caps.len(), 1);
    assert_eq!(s.caps[0].id, id);
    let first = s.caps[0].point(&p).unwrap();
    let handle = p.props.iter().find(|p| p.id == id).unwrap().handle;
    let q = p.scene.bodies[handle].translation();
    p.scene.bodies[handle].set_translation(q + rapier2d::prelude::Vector::new(1.0, 0.0), true);
    let after = s.caps[0].point(&p).unwrap();
    assert!((after[0] - first[0] - PX).abs() < 0.01);
    let source = FireSource {
        position: [after[0], after[1], 4.0, 1.0],
        flow: [0.0; 4],
    };
    s.step(&mut w, &p, [0.0; 2], 12, 0.0, &[source], &mut pours);
    assert!(s.caps.is_empty());
    assert_eq!(pours.len(), 1);
    assert_eq!(pours[0][3], 256);
}
#[test]
fn canopy_snow_tracks_bones_and_falls_when_foliage_is_destroyed() {
    use strata_native::{fracture::Raster, particle_contacts::ParticleIndex};
    let (mut w, mut p) = arena();
    let mut r = Raster {
        width: 40,
        height: 80,
        origin: [160, 100],
        cells: vec![0; 3200],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    for y in 20..35 {
        for x in 3..37 {
            r.cells[y * 40 + x] = 14;
        }
    }
    for y in 0..80 {
        for x in 18..22 {
            r.cells[y * 40 + x] = 8;
        }
    }
    let id = p.make_tree(r, [180.0, 179.0], false).unwrap();
    let mut index = ParticleIndex::default();
    index.rebuild_chemical(&p);
    let (pid, local) = index.contacts(&p).snow_at(170.0, 125.0).unwrap();
    assert_eq!(pid, id);
    let mut s = Snow::default();
    s.enabled = false;
    s.stick(id, local, [170.0, 125.0]);
    let old = s.caps[0].point(&p).unwrap();
    let prop = p.props.iter_mut().find(|p| p.id == id).unwrap();
    let rig = prop.skeleton.as_mut().unwrap();
    rig.bones[0].angle = 0.1;
    rig.pose();
    let moved = s.caps[0].point(&p).unwrap();
    assert!((moved[0] - old[0]).abs() > 1.0);
    p.props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_mut()
        .unwrap()
        .cells
        .iter_mut()
        .filter(|m| **m == 14)
        .for_each(|m| *m = 0);
    s.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut Vec::new());
    assert!(s.caps.is_empty());
    assert!(!s.flakes.is_empty());
}
#[test]
fn melting_is_local_conservative_and_does_not_drop_water_on_full_queue() {
    let (mut w, p) = arena();
    let mut s = Snow::default();
    s.enabled = false;
    w.set(100, 179, SNOW);
    w.set(300, 179, SNOW);
    s.prepare_heat(&[FireSource {
        position: [100.0, 179.0, 4.0, 1.0],
        flow: [0.0; 4],
    }]);
    let mut pours = vec![[0; 4]; 64];
    assert!(!s.melt_cell(&mut w, 100, 179, 6, &mut pours));
    assert_eq!(w.get(100, 179), Some(SNOW));
    pours.clear();
    for tick in (6..600).step_by(6) {
        if s.melt_cell(&mut w, 100, 179, tick, &mut pours) {
            break;
        }
    }
    assert_eq!(w.get(100, 179), Some(0));
    assert_eq!(w.get(300, 179), Some(SNOW));
    assert_eq!(pours.len(), 1);
    let _ = p;
}
#[test]
fn test_region_is_seeded_once_and_snow_state_survives_saving() {
    use strata_native::save::Snapshot;
    let mut sim = common::legacy_scene();
    let x = strata_native::game_data::initial().world.snow_region[0] + 192;
    let y = sim.world.terrain.surface(x);
    sim.world.bootstrap(x, y - 20);
    sim.teleport(x as f32, (y - 19) as f32);
    sim.camera = [(x - 160) as f32, y as f32 - 170.0];
    for cy in ((y - 190) / 128)..=((y + 150) / 128) {
        for cx in (x - 192) / 128..=(x + 320) / 128 {
            sim.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| sim.world.terrain.generate(cx, cy));
        }
    }
    sim.snow.step(
        &mut sim.world,
        &sim.physics,
        sim.camera,
        1,
        0.0,
        &[],
        &mut sim.water_pours,
    );
    assert_eq!(sim.world.get(x, y - 1), Some(SNOW));
    sim.world.set(x, y - 1, 0);
    sim.snow.step(
        &mut sim.world,
        &sim.physics,
        sim.camera,
        2,
        0.0,
        &[],
        &mut sim.water_pours,
    );
    assert_eq!(sim.world.get(x, y - 1), Some(0));
    let saved = Snapshot::capture(&sim).unwrap();
    let mut loaded = saved.restore().unwrap();
    assert!(loaded.snow.valid());
    assert!(!loaded.snow.flakes.is_empty());
    loaded.snow.step(
        &mut loaded.world,
        &loaded.physics,
        sim.camera,
        3,
        0.0,
        &[],
        &mut loaded.water_pours,
    );
    assert_eq!(loaded.world.get(x, y - 1), Some(0));
    assert!(
        !loaded
            .weather
            .raining_at(&loaded.world, [960.0, y as f32 - 100.0])
    );
}

#[test]
fn flamethrower_contact_heats_and_thaws_a_snow_bank() {
    use strata_native::fire::FireSystem;
    let (mut w, mut p) = arena();
    for y in 145..180 {
        w.set(120, y, SNOW);
    }
    let mut fire = FireSystem::default();
    let mut snow = Snow::default();
    snow.enabled = false;
    let mut grains = Vec::new();
    let mut pours = Vec::new();
    for tick in 1..=90 {
        fire.jet(100.0, 160.0, 1.0, 0.0, None);
        fire.step(
            &mut w,
            &mut p,
            &mut grains,
            [0.0; 2],
            [20.0, 100.0],
            1.0 / 60.0,
        );
        snow.prepare_heat(&fire.sources);
        for y in 145..180 {
            snow.melt_cell(&mut w, 120, y, tick, &mut pours);
        }
    }
    assert!(
        !pours.is_empty(),
        "flame hitting snow must produce meltwater"
    );
    assert!((145..180).any(|y| w.get(120, y) == Some(0)));
}

#[test]
fn flamethrower_melts_collidable_snow_on_an_object() {
    use strata_native::{fire::FireSystem, fracture::Raster, outcrops::RockPlane};
    let (mut w, mut p) = arena();
    let id = p
        .make_outcrop(
            Raster {
                width: 32,
                height: 10,
                origin: [160, 160],
                cells: vec![2; 320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Actor,
            true,
        )
        .unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    for x in 0..32 {
        for _ in 0..3 {
            snow.stick(id, [x as f32 + 0.5 - 16.0, -4.5], [160.5 + x as f32, 160.5]);
        }
    }
    snow.sync_physics(&mut p);
    let before = snow.caps.iter().map(|c| c.units as usize).sum::<usize>();
    let mut fire = FireSystem::default();
    let mut grains = Vec::new();
    let mut pours = Vec::new();
    for tick in 1..=90 {
        fire.jet(145.0, 158.5, 1.0, 0.0, None);
        fire.step(
            &mut w,
            &mut p,
            &mut grains,
            [0.0; 2],
            [20.0, 100.0],
            1.0 / 60.0,
        );
        snow.step(&mut w, &p, [0.0; 2], tick, 0.0, &fire.sources, &mut pours);
        snow.sync_physics(&mut p);
    }
    assert!(snow.caps.iter().map(|c| c.units as usize).sum::<usize>() < before);
    assert!(!pours.is_empty());
}

#[test]
fn snow_rolls_sideways_on_terrain_and_rock_without_one_column_towers() {
    use strata_native::{fracture::Raster, outcrops::RockPlane};
    let (mut w, mut p) = arena();
    let id = p
        .make_outcrop(
            Raster {
                width: 32,
                height: 10,
                origin: [160, 160],
                cells: vec![2; 320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Actor,
            true,
        )
        .unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    snow.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut Vec::new());
    for _ in 0..30 {
        assert!(snow.deposit_ground(&mut w, &p, [100.5, 179.5]));
        assert!(snow.deposit_body(&p, id, [176.5, 160.5]));
    }
    let columns: Vec<_> = (94..=106)
        .map(|x| (160..180).filter(|&y| w.get(x, y) == Some(SNOW)).count())
        .collect();
    assert_eq!(columns.iter().sum::<usize>(), 30);
    assert!(columns.iter().filter(|&&n| n > 0).count() >= 10);
    assert!(columns.iter().max().unwrap() - columns.iter().min().unwrap() <= 1);
    assert_eq!(
        snow.caps.iter().map(|c| c.units as usize).sum::<usize>(),
        30
    );
    assert!(snow.caps.len() >= 10);
    assert!(snow.caps.iter().map(|c| c.units).max().unwrap() <= 3);
}
#[test]
fn character_stands_on_snow_cover_on_rock_and_cover_collisions_follow_body() {
    use strata_native::{
        fracture::Raster, outcrops::RockPlane, physics::PhysicsStep, simulation::Player,
    };
    let (w, mut p) = arena();
    let id = p
        .make_outcrop(
            Raster {
                width: 32,
                height: 10,
                origin: [160, 160],
                cells: vec![2; 320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Actor,
            true,
        )
        .unwrap();
    let prop = p.props.iter().find(|p| p.id == id).unwrap();
    let handle = prop.handle;
    let centre = p.scene.bodies[handle].translation() * PX;
    let mut snow = Snow::default();
    snow.enabled = false;
    for x in 0..32 {
        for _ in 0..4 {
            snow.stick(
                id,
                [x as f32 + 0.5 - 16.0, -4.5],
                [centre.x + x as f32 + 0.5 - 16.0, 160.5],
            );
        }
    }
    snow.sync_physics(&mut p);
    assert!(p.point_actor_solid(176.5, 157.5));
    let mut player = Player {
        x: 176.5,
        y: 110.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    p.teleport_player(player.x, player.y);
    for tick in 1..=120 {
        p.step(
            &w,
            &mut player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: false,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    assert!(
        (player.y + 19.0 - 156.0).abs() < 1.0,
        "feet {:?}",
        player.y + 19.0
    );
    assert!(player.grounded);
    let old = p.scene.bodies[handle].translation();
    p.scene.bodies[handle].set_translation(old + rapier2d::prelude::Vector::new(2.0, 0.0), true);
    assert!(p.point_actor_solid(208.5, 157.5));
    assert!(!p.point_actor_solid(176.5, 157.5));
    snow.caps.clear();
    snow.sync_physics(&mut p);
    assert!(!p.point_actor_solid(208.5, 157.5));
}
#[test]
fn powder_reaches_interior_of_porose_crown_instead_of_only_edge_branches() {
    use strata_native::fracture::Raster;
    let (mut w, mut p) = arena();
    let mut r = Raster {
        width: 50,
        height: 70,
        origin: [150, 110],
        cells: vec![0; 3500],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    for y in 6..46 {
        for x in 5..45 {
            r.cells[y * 50 + x] = 14;
        }
    }
    for y in 0..70 {
        r.cells[y * 50 + 24] = 8;
    }
    let id = p.make_tree(r, [174.0, 179.0], false).unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    for seed in 0..100 {
        snow.flakes.push(Flake {
            x: 170.5 + (seed % 9) as f32,
            y: 112.0,
            vx: 0.0,
            vy: 30.0,
            seed,
            life: 12.0,
            heat_grace: 0.0,
        });
    }
    for tick in 1..=120 {
        snow.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut Vec::new());
    }
    assert!(
        snow.caps
            .iter()
            .any(|c| c.id == id && c.last[0] > 162.0 && c.last[0] < 190.0 && c.last[1] > 122.0),
        "no snow reached inner crown: caps={:?}, flakes={}",
        snow.caps.iter().map(|c| c.last).collect::<Vec<_>>(),
        snow.flakes.len()
    );
}

#[test]
fn stationary_player_collects_snow_on_silhouette_and_movement_sheds_it() {
    use strata_native::simulation::Player;
    let (mut w, p) = arena();
    let mut snow = Snow::default();
    snow.enabled = false;
    let mut player = Player {
        x: 100.0,
        y: 161.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    for _ in 0..40 {
        snow.set_player(Some(&player), true);
    }
    for tick in 1..=80 {
        if tick % 10 == 0 {
            snow.flakes.push(flake(99.5 + (tick % 5) as f32, 151.0));
        }
        snow.set_player(Some(&player), true);
        snow.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut Vec::new());
    }
    assert!(!snow.player_coat.is_empty());
    let saved = serde_json::to_value(&snow).unwrap();
    let restored: Snow = serde_json::from_value(saved).unwrap();
    assert!(restored.valid());
    assert_eq!(restored.player_coat, snow.player_coat);
    let n = snow.player_coat.len();
    let before = snow.flakes.len();
    player.x += 2.0;
    player.vx = 76.0;
    snow.set_player(Some(&player), true);
    assert!(snow.player_coat.is_empty());
    assert_eq!(snow.flakes.len(), before + n);
    assert!(snow.flakes.iter().any(|f| f.vx > 30.0 && f.vy < 0.0));
}
#[test]
fn canopy_cover_breaks_old_flat_strips_into_small_nonuniform_patches() {
    use strata_native::fracture::Raster;
    let (mut w, mut p) = arena();
    let mut r = Raster {
        width: 96,
        height: 70,
        origin: [130, 110],
        cells: vec![14; 6720],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    for y in 0..70 {
        r.cells[y * 96 + 48] = 8;
    }
    let id = p.make_tree(r, [178.0, 179.0], false).unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    for x in 8..88 {
        for _ in 0..3 {
            snow.stick(
                id,
                [x as f32 + 0.5 - 48.0, -20.5],
                [130.5 + x as f32, 124.5],
            );
        }
    }
    let before = snow.caps.iter().map(|c| c.units as usize).sum::<usize>();
    snow.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut Vec::new());
    assert!(snow.caps.iter().any(|c| c.units == 1));
    assert!(snow.caps.iter().map(|c| c.units as usize).sum::<usize>() < before);
    assert!(!snow.flakes.is_empty());
    let mut run = 0;
    let mut longest = 0;
    for x in 8..88 {
        if snow.caps.iter().any(|c| {
            (c.local[0] - (x as f32 + 0.5 - 48.0)).abs() < 0.1 && (c.local[1] + 20.5).abs() < 0.1
        }) {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    assert!(longest < 24, "continuous snow stripe: {longest}");
}
#[test]
fn explosion_ejects_tree_snow_before_destroying_its_support() {
    use strata_native::fracture::Raster;
    let (w, mut p) = arena();
    let r = Raster {
        width: 24,
        height: 40,
        origin: [160, 140],
        cells: vec![8; 960],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    let id = p.make_tree(r, [172.0, 179.0], false).unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    for x in 0..12 {
        for _ in 0..2 {
            snow.stick(id, [x as f32 - 6.0, -15.0], [166.0 + x as f32, 145.0]);
        }
    }
    let before = snow.caps.iter().map(|c| c.units as usize).sum::<usize>();
    let mut grains = Vec::new();
    snow.blast(&p, [172.0, 157.0], 25.0, &mut grains);
    assert!(snow.caps.is_empty());
    assert_eq!(snow.flakes.len() + grains.len(), before);
    assert!(snow.flakes.iter().all(|f| f.heat_grace > 0.3));
    assert!(
        snow.flakes
            .iter()
            .any(|f| f.vx.abs() > 15.0 || f.vy < -40.0)
    );
    let mut world = w;
    let heat = FireSource {
        position: [172.0, 145.0, 12.0, 1.0],
        flow: [0.0; 4],
    };
    snow.step(&mut world, &p, [0.0; 2], 1, 0.0, &[heat], &mut Vec::new());
    assert!(
        !snow.flakes.is_empty(),
        "blast powder evaporated before it could leave the tree"
    );
}
#[test]
fn explosion_uses_common_snow_grains_when_airborne_budget_is_full() {
    use strata_native::{fracture::Raster, snow::MAX_FLAKES};
    let (_, mut p) = arena();
    let r = Raster {
        width: 10,
        height: 20,
        origin: [160, 160],
        cells: vec![8; 200],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    let id = p.make_tree(r, [165.0, 179.0], false).unwrap();
    let mut snow = Snow::default();
    snow.enabled = false;
    snow.flakes = vec![flake(100.0, 100.0); MAX_FLAKES];
    snow.stick(id, [0.0, -9.0], [165.0, 161.0]);
    let mut grains = Vec::new();
    snow.blast(&p, [165.0, 170.0], 20.0, &mut grains);
    assert!(snow.caps.is_empty());
    assert_eq!(snow.flakes.len(), MAX_FLAKES);
    assert_eq!(grains.len(), 1);
    assert_eq!(grains[0].mat, SNOW);
}
