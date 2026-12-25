use strata_native::{
    catalog,
    editor::Editor,
    fire::FireSystem,
    physics::{BodyKind, Physics},
    reactive_liquids::{ACID, LAVA, METAL, ReactiveLiquids, WaterContact},
    save::Snapshot,
    simulation::Simulation,
    world::World,
};
fn arena() -> (World, Physics, FireSystem, ReactiveLiquids) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((cx, cy), c);
        }
    }
    (
        w,
        Physics::new(12.0, 12.0),
        FireSystem::default(),
        ReactiveLiquids::default(),
    )
}
fn count(w: &World, m: u8) -> usize {
    w.chunks
        .values()
        .flat_map(|c| c.cells.iter())
        .filter(|&&v| v == m)
        .count()
}
#[test]
fn acid_falls_and_levels_faster_than_lava_without_losing_cells() {
    let (mut w, mut p, mut f, mut l) = arena();
    w.set(80, 50, ACID);
    w.set(280, 50, LAVA);
    let mut pours = vec![];
    for tick in 1..=10 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], tick);
    }
    assert_eq!(w.get(80, 90), Some(ACID));
    assert_eq!(w.get(280, 60), Some(LAVA));
    assert_eq!(count(&w, ACID), 1);
    assert_eq!(count(&w, LAVA), 1);
    for x in 30..180 {
        w.set(x, 130, 2);
    }
    for y in 90..130 {
        w.set(30, y, 2);
        w.set(179, y, 2);
    }
    for x in 75..85 {
        for y in 95..115 {
            w.set(x, y, ACID);
        }
    }
    let before = count(&w, ACID);
    for tick in 11..=210 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], tick);
    }
    assert_eq!(count(&w, ACID), before);
    let mut heights = vec![];
    for x in 31..179 {
        let h = (90..130).filter(|&y| w.get(x, y) == Some(ACID)).count();
        heights.push(h);
    }
    assert!(
        *heights.iter().max().unwrap() <= 3,
        "liquid formed a sand pile: {heights:?}"
    );
}
#[test]
fn lava_ignites_wood_and_melts_metal_but_not_stone() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    w.set(80, 80, LAVA);
    w.set(80, 81, 8);
    w.set(79, 80, METAL);
    w.set(81, 80, 2);
    w.set(80, 79, 2);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 12);
    assert!(f.burning_count() > 0);
    assert_eq!(w.get(79, 80), Some(LAVA));
    assert_eq!(w.get(81, 80), Some(2));
    assert_eq!(l.dissolved, 1);
}
#[test]
fn acid_consumes_itself_dissolving_wood_and_metal_not_rock() {
    for target in [8, METAL] {
        let (mut w, mut p, mut f, mut l) = arena();
        let mut pours = vec![];
        w.set(80, 80, ACID);
        w.set(80, 81, target);
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 8);
        assert_eq!(w.get(80, 81), Some(0));
        assert_eq!(count(&w, ACID), 0);
        assert_eq!(l.dissolved, 1);
        assert_eq!(f.burning_count(), 0);
    }
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    w.set(80, 80, ACID);
    w.set(80, 81, 2);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 8);
    assert_eq!(w.get(80, 81), Some(2));
    assert_eq!(count(&w, ACID), 1);
}
#[test]
fn water_neutralizes_acid_and_lava_evaporates_water_to_steam() {
    for m in [LAVA, ACID] {
        let (mut w, mut p, mut f, mut l) = arena();
        let mut pours = vec![];
        w.set(80, 80, m);
        let (k, i) = World::location(80, 79);
        w.chunks.get_mut(&k).unwrap().water[i] = 1.0;
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 1);
        if m == LAVA {
            assert_eq!(w.get(80, 80), Some(2));
            assert_eq!(w.chunks[&k].water[i], 0.0);
            assert_eq!(l.evaporated, 1);
            assert!(!l.sources.is_empty());
        } else {
            assert_eq!(w.get(80, 80), Some(0));
            let (k, i) = World::location(80, 80);
            assert_eq!(w.chunks[&k].water[i], 1.0);
            assert_eq!(l.neutralized, 1);
        }
    }
}
#[test]
fn reactions_use_fresh_gpu_water_and_bounded_commands_not_stale_mirrors() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    w.set(80, 80, LAVA);
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
        c.water.fill(1.0);
    }
    // A wet stale checkpoint must not cool the lava.
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 1);
    assert_eq!(l.evaporated, 0);
    let pos = w
        .chunks
        .iter()
        .flat_map(|(&(cx, cy), c)| {
            c.cells.iter().enumerate().filter_map(move |(i, &m)| {
                (m == LAVA).then_some([cx * 128 + (i % 128) as i32, cy * 128 + (i / 128) as i32])
            })
        })
        .next()
        .unwrap();
    l.accept(WaterContact {
        position: pos,
        water_position: [pos[0] - 1, pos[1]],
        amount: 1.0,
        tick: 2,
    });
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 3);
    assert_eq!(l.evaporated, 1);
    assert_eq!(pours.len(), 1);
    assert_eq!(pours[0][3], -4096);
}
#[test]
fn new_liquids_are_non_solid_glowing_and_survive_editor_undo_and_save() {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(10.0, 10.0);
    s.camera = [0.0; 2];
    let mut c = s.world.terrain.generate(0, 0);
    c.cells.fill(0);
    c.water.fill(0.0);
    s.world.chunks.insert((0, 0), c);
    let mut e = Editor::default();
    e.radius = 2;
    for m in [LAVA, ACID, METAL] {
        e.material = m;
        e.begin(&mut s, [30.0 + m as f32 * 3.0, 60.0]);
        e.end(&mut s);
    }
    let acid = count(&s.world, ACID);
    assert!(acid > 0);
    e.undo(&mut s);
    assert_eq!(count(&s.world, METAL), 0);
    e.redo(&mut s);
    assert!(count(&s.world, METAL) > 0);
    assert!(!s.world.solid(84, 60));
    assert!(!s.world.solid(87, 60));
    assert!(s.world.solid(90, 60));
    let saved = Snapshot::capture(&s).unwrap();
    let restored = saved.restore().unwrap();
    assert_eq!(count(&restored.world, ACID), acid);
    assert_eq!(count(&restored.world, LAVA), count(&s.world, LAVA));
    for m in [LAVA, ACID] {
        assert!(catalog::get().definition(m).glow.intensity > 0.0);
        assert!(catalog::get().material(m).liquid.unwrap().valid());
    }
}
#[test]
fn chemistry_reaches_standing_trees_and_corrodible_physical_objects() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    let id = p.spawn(BodyKind::Crate, 80.0, 80.0).unwrap();
    let pos = p.chemical_at(80.5, 80.5).unwrap();
    assert_eq!(pos.0, id);
    w.set(80, 80, LAVA);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 12);
    assert!(f.burning_count() > 0);
    w.set(80, 80, ACID);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 16);
    assert!(l.dissolved > 0);
}
#[test]
fn offscreen_liquids_freeze_and_are_discovered_again_when_camera_returns() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    w.set(80, 80, LAVA);
    for tick in 1..=10 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [2000.0, 1000.0], tick);
    }
    assert_eq!(w.get(80, 80), Some(LAVA));
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 12);
    assert_eq!(w.get(80, 81), Some(LAVA));
}
#[test]
fn acid_remains_non_solid_and_does_not_create_ground_colliders() {
    use strata_native::{
        physics::{PX, PhysicsStep},
        simulation::Player,
    };
    for m in [ACID] {
        let (mut w, mut p, _, _) = arena();
        for y in 80..160 {
            for x in 40..160 {
                w.set(x, y, m);
            }
        }
        for x in 0..300 {
            w.set(x, 170, 2);
        }
        let id = p.spawn(BodyKind::Crate, 100.0, 50.0).unwrap();
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        let mut player = Player {
            x: 60.0,
            y: 30.0,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        };
        for tick in 1..180 {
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
        assert!(player.y > 145.0, "player stood on liquid {m}: {}", player.y);
        assert!(
            p.scene.bodies[h].translation().y * PX > 150.0,
            "crate stood on liquid"
        );
    }
}
#[test]
fn standing_tree_and_metal_rasters_are_affected_by_chemistry() {
    use strata_native::fracture::Raster;
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    let r = Raster {
        width: 6,
        height: 30,
        origin: [140, 100],
        cells: vec![8; 180],
        trunk: vec![1; 180],
        colors: vec![],
    };
    let tree = p.make_tree(r, [143.0, 130.0], false).unwrap();
    assert!(p.props.iter().find(|p| p.id == tree).unwrap().passable);
    w.set(142, 120, LAVA);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 12);
    assert!(f.burning_count() > 0);
    let r = Raster {
        width: 8,
        height: 8,
        origin: [220, 100],
        cells: vec![METAL; 64],
        trunk: vec![],
        colors: vec![],
    };
    p.spawn_raster(r).unwrap();
    w.set(222, 102, ACID);
    let before = p
        .props
        .iter()
        .filter_map(|p| p.raster.as_ref())
        .map(|r| r.cells.iter().filter(|&&m| m == METAL).count())
        .sum::<usize>();
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 16);
    let after = p
        .props
        .iter()
        .filter_map(|p| p.raster.as_ref())
        .map(|r| r.cells.iter().filter(|&&m| m == METAL).count())
        .sum::<usize>();
    assert!(after < before, "metal raster did not dissolve");
}
#[test]
fn cold_chunk_archive_preserves_liquids_and_metal() {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.camera = [0.0; 2];
    s.world.bootstrap(2400, 1100);
    for (x, m) in [(2400, LAVA), (2401, ACID), (2402, METAL)] {
        s.world.set(x, 1100, m);
    }
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert!(restored.world.get(2400, 1100).is_none());
    restored.world.bootstrap(2400, 1100);
    assert_eq!(restored.world.get(2400, 1100), Some(LAVA));
    assert_eq!(restored.world.get(2401, 1100), Some(ACID));
    assert_eq!(restored.world.get(2402, 1100), Some(METAL));
}

#[test]
fn lava_forms_a_pool_instead_of_retaining_a_steep_heap() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    for x in 30..230 {
        w.set(x, 180, 2);
    }
    for y in 100..180 {
        w.set(30, y, 2);
        w.set(229, y, 2);
    }
    for y in 140..180 {
        for x in 100..124 {
            w.set(x, y, LAVA);
        }
    }
    let original = count(&w, LAVA);
    for tick in 1..=240 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], tick);
    }
    let heights: Vec<_> = (31..229)
        .map(|x| (100..180).filter(|&y| w.get(x, y) == Some(LAVA)).count())
        .collect();
    let max = *heights.iter().max().unwrap();
    let min = *heights.iter().min().unwrap();
    assert_eq!(count(&w, LAVA), original);
    assert!(
        max <= 6 && max - min <= 1,
        "lava remained a heap: min={min}, max={max}, width={}",
        heights.iter().filter(|&&h| h > 0).count()
    );
}
#[test]
fn lava_drains_through_a_submerged_side_outlet_under_a_roof() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    for x in 40..150 {
        w.set(x, 100, 2);
        w.set(x, 160, 2);
    }
    for y in 100..161 {
        w.set(40, y, 2);
        w.set(149, y, 2);
    }
    for y in 101..160 {
        for x in 41..149 {
            w.set(x, y, LAVA);
        }
    }
    let original = count(&w, LAVA);
    w.set(149, 150, 0);
    w.set(149, 151, 0);
    for tick in 1..=90 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], tick);
    }
    let escaped = (150..300)
        .map(|x| (100..300).filter(|&y| w.get(x, y) == Some(LAVA)).count())
        .sum::<usize>();
    assert_eq!(count(&w, LAVA), original);
    assert!(
        escaped >= 20,
        "submerged outlet stayed blocked: {escaped} cells escaped"
    );
}

#[test]
fn submerged_wooden_crate_ignites_inside_a_filled_lava_region() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    for y in 50..200 {
        for x in 40..250 {
            w.set(x, y, LAVA);
        }
    }
    p.spawn(BodyKind::Crate, 130.0, 130.0).unwrap();
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 6);
    assert!(
        f.burning_count() > 0,
        "fully immersed wooden crate never ignited"
    );
    let mut grains = vec![];
    for _ in 0..360 {
        f.step(
            &mut w,
            &mut p,
            &mut grains,
            [0.0; 2],
            [12.0, 12.0],
            1.0 / 60.0,
        );
    }
    assert!(
        f.burned_units > 0,
        "lava ignition never consumed actual wood fuel"
    );
}
#[test]
fn lava_slows_player_translation_and_body_sinking() {
    use strata_native::{
        physics::{PX, PhysicsStep},
        simulation::Player,
    };
    fn run(lava: bool) -> (f32, f32, f32) {
        let (mut w, mut p, _, _) = arena();
        if lava {
            for y in 40..300 {
                for x in 20..400 {
                    w.set(x, y, LAVA);
                }
            }
        }
        let id = p.spawn(BodyKind::Crate, 220.0, 100.0).unwrap();
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        let mut player = Player {
            x: 100.0,
            y: 100.0,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        };
        p.teleport_player(100.0, 100.0);
        for tick in 1..=60 {
            p.swim(0.0, false, false);
            p.step(
                &w,
                &mut player,
                PhysicsStep {
                    camera: [0.0; 2],
                    direction: 1.0,
                    jump: false,
                    free_camera: false,
                    tick,
                    dt: 1.0 / 60.0,
                },
            );
        }
        (
            player.x - 100.0,
            p.scene.bodies[h].translation().y * PX - 100.0,
            p.scene.bodies[h].linvel().y * PX,
        )
    }
    let dry = run(false);
    let wet = run(true);
    assert!(
        wet.0 > 5.0 && wet.0 < dry.0 * 0.4,
        "actor movement: dry={dry:?}, lava={wet:?}"
    );
    assert!(
        wet.1 > 3.0 && wet.1 < 20.0 && wet.2 > 1.0 && wet.2 < 20.0,
        "crate did not sink slowly: {wet:?}"
    );
}
#[test]
fn lava_acid_contact_consumes_acid_cools_lava_and_emits_finite_reaction_effects() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    for y in 78..83 {
        for x in 78..83 {
            w.set(x, y, 2);
        }
    }
    w.set(80, 80, ACID);
    w.set(80, 81, LAVA);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 8);
    assert_eq!(l.mixed, 1);
    assert_eq!(w.get(80, 80), Some(0));
    assert_eq!(w.get(80, 81), Some(2));
    assert!(!l.sources.is_empty());
    for tick in 9..=45 {
        l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], tick);
    }
    assert!(
        l.sources.is_empty() && l.bubbling.is_empty(),
        "spent reaction kept boiling"
    );
}
#[test]
fn brief_lava_contact_ignites_terrain_before_the_flow_moves_away() {
    let (mut w, mut p, mut f, mut l) = arena();
    let mut pours = vec![];
    w.set(80, 80, LAVA);
    w.set(80, 79, 8);
    l.step(&mut w, &mut p, &mut f, &mut pours, [0.0; 2], 1);
    assert!(
        f.burning_count() > 0,
        "one-tick contact failed to ignite wood"
    );
}
