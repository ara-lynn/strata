use strata_native::{
    fire::{FireSystem, Fuel},
    physics::{BodyKind, Physics},
    world::World,
};
#[test]
fn distant_fires_cannot_disable_later_flamethrower_ignition() {
    let mut world = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            world
                .chunks
                .insert((cx, cy), world.terrain.generate(cx, cy));
        }
    }
    // Fill the former 192-site global limit with valid suspended fuel.
    for x in 1000..1192 {
        let (key, _) = World::location(x, 130);
        if !world.chunks.contains_key(&key) {
            world
                .chunks
                .insert(key, world.terrain.generate(key.0, key.1));
        }
        world.set(x, 130, 8);
    }
    let mut fire = FireSystem::default();
    for x in 1000..1192 {
        fire.ignite(Fuel::Terrain(x, 130));
    }
    let mut physics = Physics::new(20.0, 20.0);
    let wood = physics.spawn(BodyKind::Crate, 110.0, 130.0).unwrap();
    for _ in 0..50 {
        fire.jet(65.0, 130.0, 1.0, 0.0, None);
        fire.step(
            &mut world,
            &mut physics,
            &mut Vec::new(),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(
        fire.saved_sites()
            .iter()
            .any(|(f, _)| matches!(f,Fuel::Body(id,_,_)if *id==wood)),
        "distant paused fires blocked ignition of fresh nearby wood"
    );
}

#[test]
fn aimed_flames_hit_the_selected_tree_even_if_another_background_trunk_overlaps() {
    use strata_native::vegetation::tree_raster;
    let mut physics = Physics::new(20.0, 20.0);
    let r = tree_raster(110, 270, 160, 137);
    let a = physics.make_tree(r.clone(), [110.0, 270.0], false).unwrap();
    let b = physics.make_tree(r, [110.0, 270.0], true).unwrap();
    let point = physics
        .props
        .iter()
        .find(|p| p.id == b)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .voxels()
        .into_iter()
        .find(|v| v.mat == 8 && v.y > 220)
        .unwrap();
    assert_eq!(
        physics
            .flammable_at(point.x as f32 + 0.5, point.y as f32 + 0.5, Some(b))
            .unwrap()
            .0,
        b
    );
    assert_eq!(
        physics
            .flammable_at(point.x as f32 + 0.5, point.y as f32 + 0.5, Some(a))
            .unwrap()
            .0,
        a
    );
    assert!(
        physics
            .flammable_at(point.x as f32 + 0.5, point.y as f32 + 0.5, None)
            .is_none()
    );
    // Sampling combustion positions must follow the deformed wood exactly.
    for tick in 0..80 {
        physics.step_skeletons([0.0; 2], tick, 40.0, &[(b, 0.08)]);
    }
    let prop = physics.props.iter().find(|p| p.id == b).unwrap();
    let leafless_wood = prop
        .raster
        .as_ref()
        .unwrap()
        .voxels()
        .into_iter()
        .filter(|v| matches!(v.mat, 8 | 15));
    for v in leafless_wood.step_by(11) {
        let x = v.x - prop.raster.as_ref().unwrap().origin[0];
        let y = v.y - prop.raster.as_ref().unwrap().origin[1];
        let q = physics.wood_position(b, x, y).unwrap();
        assert_eq!(
            physics.flammable_at(q[0], q[1], Some(b)).unwrap(),
            (b, x, y)
        );
    }
}

#[test]
fn old_or_distant_fires_are_extinguished_without_destroying_fuel() {
    let mut world = World::new(137);
    for cy in 0..3 {
        for cx in 0..7 {
            world
                .chunks
                .insert((cx, cy), world.terrain.generate(cx, cy));
        }
    }
    let mut physics = Physics::new(20.0, 20.0);
    let mut fire = FireSystem::default();
    world.set(80, 130, 8);
    world.set(610, 130, 8);
    world.set(460, 130, 8);
    fire.ignite(Fuel::Terrain(80, 130));
    fire.ignite(Fuel::Terrain(610, 130));
    fire.ignite(Fuel::Terrain(460, 130));
    fire.step(
        &mut world,
        &mut physics,
        &mut Vec::new(),
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    let sites = fire.saved_sites();
    assert!(sites.iter().any(|(f, _)| *f == Fuel::Terrain(80, 130)));
    assert!(
        sites.iter().any(|(f, _)| *f == Fuel::Terrain(460, 130)),
        "a small camera crossing must not extinguish immediately"
    );
    assert!(!sites.iter().any(|(f, _)| *f == Fuel::Terrain(610, 130)));
    assert_eq!(world.get(610, 130), Some(8));
    // This fuel is just outside active simulation but within the culling margin.
    for _ in 0..490 {
        fire.step(
            &mut world,
            &mut physics,
            &mut Vec::new(),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(
        !fire
            .saved_sites()
            .iter()
            .any(|(f, _)| *f == Fuel::Terrain(460, 130))
    );
    assert_eq!(world.get(460, 130), Some(8));
    fire.ignite(Fuel::Terrain(80, 130));
    // Moving the camera away also clears a previously visible fire immediately.
    fire.step(
        &mut world,
        &mut physics,
        &mut Vec::new(),
        [800.0, 0.0],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert_eq!(fire.burning_count(), 0);
}
#[test]
fn leaf_canopy_ignites_burns_without_cutting_wood_and_produces_little_ash() {
    use strata_native::fracture::{Raster, Voxel};
    let mut world = World::new(137);
    let mut c = world.terrain.generate(0, 0);
    c.cells.fill(0);
    world.chunks.insert((0, 0), c);
    let mut physics = Physics::new(20.0, 20.0);
    let v: Vec<_> = (80..88)
        .flat_map(|y| (90..96).map(move |x| Voxel { x, y, mat: 14 }))
        .chain((88..110).map(|y| Voxel { x: 93, y, mat: 8 }))
        .collect();
    let id = physics
        .make_tree(Raster::from_full_voxels(&v).unwrap(), [93.0, 109.0], true)
        .unwrap();
    assert!(physics.flammable_at(91.5, 82.5, None).is_none());
    let hit = physics.flammable_at(91.5, 82.5, Some(id)).unwrap();
    assert_eq!(hit.0, id);
    let r = physics.props[0].raster.as_ref().unwrap();
    let wood = r.cells.iter().filter(|&&m| m == 8).count();
    let leaf_fuels: Vec<_> = r
        .cells
        .iter()
        .enumerate()
        .filter(|(_, m)| **m == 14)
        .map(|(i, _)| Fuel::Body(id, (i % r.width) as i32, (i / r.width) as i32))
        .collect();
    let mut fire = FireSystem::default();
    for fuel in leaf_fuels {
        fire.ignite(fuel);
    }
    let mut grains = Vec::new();
    for _ in 0..55 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    let r = physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_ref()
        .unwrap();
    assert_eq!(r.cells.iter().filter(|&&m| m == 14).count(), 0);
    assert_eq!(r.cells.iter().filter(|&&m| m == 8).count(), wood);
    assert!(fire.ash_units <= 2);
}
#[test]
fn flamethrower_hits_blades_above_the_soil_and_burns_the_grass_patch() {
    let mut world = World::new(137);
    let mut c = world.terrain.generate(0, 0);
    c.cells.fill(0);
    world.chunks.insert((0, 0), c);
    for x in 75..95 {
        world.set(x, 100, 12);
        world.set(x, 101, 1);
    }
    let mut grass = strata_native::grass::Grass::default();
    grass.refresh(&world, [0.0; 2], 0);
    let mut physics = Physics::new(20.0, 20.0);
    let mut fire = FireSystem::default();
    let mut grains = Vec::new();
    for frame in 0..390 {
        if frame == 180 {
            assert!(
                (75..95).all(|x| world.get(x, 100) == Some(12)),
                "grass burned in under three seconds"
            );
            assert!(fire.burning_count() > 0, "grass never ignited");
        }
        fire.jet(40.0, 95.0, 1.0, 0.0, None);
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut grains,
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(
        (75..95).any(|x| world.get(x, 100) == Some(10)),
        "flames did not burn elevated grass blades"
    );
    assert!(
        (75..95).all(|x| world.get(x, 101) == Some(1)),
        "grass fire consumed the soil beneath it"
    );
}
#[test]
fn loose_leaves_catch_fire_follow_their_particle_and_extinguish_in_water() {
    use strata_native::simulation::Grain;
    let mut world = World::new(137);
    let mut c = world.terrain.generate(0, 0);
    c.cells.fill(0);
    world.chunks.insert((0, 0), c);
    let mut physics = Physics::new(20.0, 20.0);
    let mut fire = FireSystem::default();
    let mut grains = vec![Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0x448822,
        seed: 137,
        x: 75.0,
        y: 80.0,
        vx: 12.0,
        vy: 5.0,
        mat: 14,
    }];
    for _ in 0..10 {
        fire.jet(60.0, 80.0, 1.0, 0.0, None);
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(grains[0].burning > 0.0);
    grains[0].x = 90.0;
    fire.step(
        &mut world,
        &mut physics,
        &mut grains,
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert!(fire.sources.iter().any(|s| s.position[0] == 90.0));
    let probe = fire.probes.iter().find(|p| p[2] > 0).unwrap()[2] as u32;
    fire.feedback(probe, 0.0, 1.0, 0.0);
    fire.step(
        &mut world,
        &mut physics,
        &mut grains,
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert_eq!(
        grains[0].burning, 0.0,
        "GPU water feedback did not extinguish the moving leaf"
    );
    let (key, i) = World::location(90, 80);
    world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
    fire.jets.clear();
    fire.step(
        &mut world,
        &mut physics,
        &mut grains,
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert_eq!(grains[0].burning, 0.0);
    world.chunks.get_mut(&key).unwrap().water[i] = 0.0;
    fire = FireSystem::default();
    grains[0].burning = 0.1;
    for _ in 0..50 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(grains.is_empty());
    assert_eq!(fire.ash_units, 0);
}
fn spread_arena() -> (World, Physics, strata_native::grass::Grass) {
    let mut w = World::new(137);
    for cy in 0..2 {
        for cx in 0..3 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    (
        w,
        Physics::new(20.0, 20.0),
        strata_native::grass::Grass::default(),
    )
}
fn spread_tree(p: &mut Physics, x: i32, front: bool) -> u32 {
    use strata_native::fracture::{Raster, Voxel};
    let voxels: Vec<_> = (82..90)
        .flat_map(|y| (x - 2..x + 5).map(move |x| Voxel { x, y, mat: 14 }))
        .chain((90..115).flat_map(|y| (x..x + 3).map(move |x| Voxel { x, y, mat: 8 })))
        .collect();
    p.make_tree(
        Raster::from_full_voxels(&voxels).unwrap(),
        [(x + 1) as f32, 114.0],
        front,
    )
    .unwrap()
}
fn body_fuel(p: &Physics, id: u32, x: i32, y: i32) -> Fuel {
    let r = p
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_ref()
        .unwrap();
    Fuel::Body(id, x - r.origin[0], y - r.origin[1])
}
#[test]
fn fire_transfers_between_separate_canopies_on_both_scenery_planes() {
    let (mut world, mut physics, grass) = spread_arena();
    let a = spread_tree(&mut physics, 80, false);
    let b = spread_tree(&mut physics, 91, true);
    let mut fire = FireSystem::default();
    fire.ignite(body_fuel(&physics, a, 84, 86));
    let mut grains = Vec::new();
    let mut caught = false;
    for _ in 0..50 {
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut grains,
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
        caught |= fire
            .saved_sites()
            .iter()
            .any(|(f, _)| matches!(f,Fuel::Body(id,_,_)if *id==b));
    }
    assert!(caught, "fire remained confined to the original tree");
    assert!(
        physics
            .props
            .iter()
            .find(|p| p.id == b)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .cells
            .contains(&14),
        "the whole neighboring crown burned instantly"
    );
}
#[test]
fn fire_transfers_from_grass_to_tree_and_from_tree_to_grass() {
    for grass_first in [true, false] {
        let (mut world, mut physics, mut grass) = spread_arena();
        let tree = spread_tree(&mut physics, 95, true);
        for x in 84..93 {
            world.set(x, 115, 12);
            world.set(x, 116, 1);
        }
        grass.refresh(&world, [0.0; 2], 0);
        let mut fire = FireSystem::default();
        fire.ignite(if grass_first {
            Fuel::Terrain(90, 115)
        } else {
            body_fuel(&physics, tree, 95, 109)
        });
        let mut grains = Vec::new();
        let mut caught = false;
        for _ in 0..65 {
            fire.step_with_grass(
                &mut world,
                &mut physics,
                &mut grains,
                Some(&grass),
                [0.0; 2],
                [20.0; 2],
                1.0 / 60.0,
            );
            caught |= fire.saved_sites().iter().any(|(f, _)| {
                if grass_first {
                    matches!(f,Fuel::Body(id,_,_)if *id==tree)
                } else {
                    matches!(f, Fuel::Terrain(_, 115))
                }
            });
        }
        assert!(
            caught,
            "grass_first={grass_first}: heat did not cross object boundaries"
        );
    }
}
#[test]
fn rock_barriers_distance_and_indestructibility_prevent_cross_ignition() {
    for mode in 0..3 {
        let (mut world, mut physics, grass) = spread_arena();
        let a = spread_tree(&mut physics, 80, false);
        let b = spread_tree(&mut physics, if mode == 1 { 125 } else { 91 }, true);
        if mode == 0 {
            for y in 0..128 {
                for x in 86..89 {
                    world.set(x, y, 2);
                }
            }
        }
        if mode == 2 {
            physics.configure_behavior(b, true, false);
        }
        let mut fire = FireSystem::default();
        fire.ignite(body_fuel(&physics, a, 84, 86));
        let mut grains = Vec::new();
        for _ in 0..80 {
            fire.step_with_grass(
                &mut world,
                &mut physics,
                &mut grains,
                Some(&grass),
                [0.0; 2],
                [20.0; 2],
                1.0 / 60.0,
            );
            assert!(
                !fire
                    .saved_sites()
                    .iter()
                    .any(|(f, _)| matches!(f,Fuel::Body(id,_,_)if *id==b)),
                "unexpected ignition, mode {mode}"
            );
        }
    }
}
#[test]
fn ignition_chain_dies_even_if_fuel_regrows_and_gpu_heat_lingers() {
    let (mut world, mut physics, mut grass) = spread_arena();
    for x in 20..350 {
        world.set(x, 115, 12);
        world.set(x, 116, 1);
    }
    grass.refresh(&world, [0.0; 2], 0);
    let mut fire = FireSystem::default();
    fire.ignite(Fuel::Terrain(180, 115));
    let mut grains = Vec::new();
    // Slow grass combustion leaves warm charcoal later; allow it to cool too.
    for tick in 0..3600 {
        for x in 20..350 {
            if world.get(x, 115) == Some(10) {
                world.set(x, 115, 12);
            }
        }
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut grains,
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
        let ids: Vec<_> = fire.probes.iter().skip(2).map(|p| p[2] as u32).collect();
        for id in ids {
            fire.feedback(id, 0.3, 0.0, 0.0);
        }
        if tick == 240 {
            assert!(fire.burning_count() > 0, "fire did not propagate at all");
        }
    }
    assert_eq!(
        fire.burning_count(),
        0,
        "residual heat restarted an endless ignition chain"
    );
    assert!(fire.sources.iter().all(|s| s.position[3] <= 0.0));
}
#[test]
fn natural_rain_extinguishes_grass_and_tree_fires_before_the_fuel_burns() {
    use strata_native::weather::{Drop, Weather};
    let (mut world, mut physics, mut grass) = spread_arena();
    let tree = spread_tree(&mut physics, 95, true);
    for x in 84..93 {
        world.set(x, 115, 12);
        world.set(x, 116, 1);
    }
    grass.refresh(&world, [0.0; 2], 0);
    let mut fire = FireSystem::default();
    fire.ignite(Fuel::Terrain(90, 115));
    fire.ignite(body_fuel(&physics, tree, 95, 109));
    let drops: Vec<Drop> = [90.5, 95.5]
        .into_iter()
        .map(|x| {
            serde_json::from_value(
                serde_json::json!({"x":x,"y":95.0,"vx":0.0,"vy":220.0,"life":3.0}),
            )
            .unwrap()
        })
        .collect();
    let mut weather = Weather {
        surface: Default::default(),
        enabled: false,
        drops,
        wet_cells: Default::default(),
    };
    let mut grains = Vec::new();
    for tick in 0u64..210 {
        if tick.is_multiple_of(6) {
            for x in [90.5, 95.5] {
                weather.drops.push(
                    serde_json::from_value(
                        serde_json::json!({"x":x,"y":95.0,"vx":0.0,"vy":220.0,"life":3.0}),
                    )
                    .unwrap(),
                );
            }
        }
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut grains,
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
        weather.step(&world, [0.0; 2], tick, 0.0, &mut Vec::new());
        fire.rain(&weather.wet_cells);
    }
    assert_eq!(fire.burning_count(), 0);
    assert_eq!(fire.burned_units, 0);
    assert_eq!(world.get(90, 115), Some(12));
}
#[test]
fn gpu_water_feedback_extinguishes_both_grass_and_tree_fuels() {
    let (mut world, mut physics, mut grass) = spread_arena();
    let tree = spread_tree(&mut physics, 95, false);
    world.set(90, 115, 12);
    grass.refresh(&world, [0.0; 2], 0);
    let mut fire = FireSystem::default();
    fire.ignite(Fuel::Terrain(90, 115));
    fire.ignite(body_fuel(&physics, tree, 95, 109));
    let mut grains = Vec::new();
    fire.step_with_grass(
        &mut world,
        &mut physics,
        &mut grains,
        Some(&grass),
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    let ids: Vec<_> = fire.probes.iter().skip(2).map(|p| p[2] as u32).collect();
    for id in ids {
        fire.feedback(id, 0.0, 1.0, 0.0);
    }
    fire.step_with_grass(
        &mut world,
        &mut physics,
        &mut grains,
        Some(&grass),
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert_eq!(fire.burning_count(), 0);
    assert_eq!(fire.burned_units, 0);
}
#[test]
fn saving_and_loading_preserves_age_of_the_entire_fire_chain() {
    let (mut world, mut physics, mut grass) = spread_arena();
    for x in 70..105 {
        world.set(x, 115, 12);
    }
    grass.refresh(&world, [0.0; 2], 0);
    let mut fire = FireSystem::default();
    fire.ignite(Fuel::Terrain(90, 115));
    for _ in 0..90 {
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut Vec::new(),
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    let before: std::collections::HashMap<_, _> = fire
        .saved_chain_ages()
        .into_iter()
        .map(|(f, a)| (f, a.to_bits()))
        .collect();
    assert!(!before.is_empty());
    let mut sim = strata_native::simulation::Simulation::new(137);
    sim.world = world;
    sim.physics = physics;
    sim.grass = grass;
    sim.fire = fire;
    sim.camera = [0.0; 2];
    let restored = strata_native::save::Snapshot::capture(&sim)
        .unwrap()
        .restore()
        .unwrap();
    let after: std::collections::HashMap<_, _> = restored
        .fire
        .saved_chain_ages()
        .into_iter()
        .map(|(f, a)| (f, a.to_bits()))
        .collect();
    assert!(
        before == after,
        "save/load reset the ignition chain lifetime"
    );
}
#[test]
fn sustained_flame_can_ignite_soaked_canopy_then_rain_extinguishes_it() {
    let (mut world, mut physics, _) = spread_arena();
    let tree = spread_tree(&mut physics, 95, true);
    let cells: std::collections::HashSet<_> = (22..27)
        .flat_map(|x| (18..31).map(move |y| (x, y)))
        .collect();
    let mut fire = FireSystem::default();
    let mut grains = Vec::new();
    for _ in 0..60 {
        fire.rain(&cells);
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    let mut visible = false;
    for _ in 0..150 {
        fire.rain(&cells);
        fire.jet(60.0, 85.5, 1.0, 0.0, Some(tree));
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
        visible |= fire
            .saved_sites()
            .iter()
            .any(|(f, _)| matches!(f,Fuel::Body(id,_,_)if *id==tree))
            && fire.sources.iter().any(|s| s.position[3] > 0.5);
    }
    assert!(visible, "rain prevented every attempt at ignition");
    assert!(
        fire.burned_units > 0,
        "continuous heating could not dry and ignite a leaf"
    );
    fire.jets.clear();
    for _ in 0..90 {
        fire.rain(&cells);
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert_eq!(fire.burning_count(), 0);
}
#[test]
fn burning_produces_hot_coal_and_ash_which_survive_save() {
    let (mut world, mut physics, grass) = spread_arena();
    let id = physics.spawn(BodyKind::Crate, 80.0, 80.0).unwrap();
    let mut fire = FireSystem::default();
    for x in 0..16 {
        fire.ignite(Fuel::Body(id, x, 0));
    }
    for y in 1..16 {
        fire.ignite(Fuel::Body(id, 0, y));
    }
    let mut grains = Vec::new();
    for _ in 0..260 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(grains.iter().any(|g| g.mat == 17 && g.burning > 0.45));
    assert!(grains.iter().any(|g| g.mat == 11));
    world.set(60, 120, 17);
    let hot = grains.iter().find(|g| g.mat == 17).unwrap().burning;
    let mut sim = strata_native::simulation::Simulation::new(137);
    sim.world = world;
    sim.physics = physics;
    sim.grass = grass;
    sim.fire = fire;
    sim.grains = grains;
    sim.camera = [0.0; 2];
    let restored = strata_native::save::Snapshot::capture(&sim)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(restored.world.get(60, 120), Some(17));
    assert_eq!(
        restored
            .grains
            .iter()
            .find(|g| g.mat == 17)
            .unwrap()
            .burning
            .to_bits(),
        hot.to_bits()
    );
}
#[test]
fn hot_coal_ignites_nearby_wood_and_cold_coal_can_be_relit_then_burn_to_ash() {
    use strata_native::simulation::Grain;
    let (mut world, mut physics, _) = spread_arena();
    let tree = spread_tree(&mut physics, 95, true);
    let mut fire = FireSystem::default();
    let mut grains = vec![Grain {
        ember: 0.0,
        burning: 0.8,
        color: 0,
        seed: 137,
        x: 90.0,
        y: 107.0,
        vx: 0.0,
        vy: 0.0,
        mat: 17,
    }];
    for _ in 0..30 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(
        fire.saved_sites()
            .iter()
            .any(|(f, _)| matches!(f,Fuel::Body(id,_,_)if *id==tree))
    );
    assert!(grains[0].burning > 0.7);
    let (mut world, mut physics, _) = spread_arena();
    world.set(80, 100, 17);
    let mut fire = FireSystem::default();
    fire.ignite(Fuel::Terrain(80, 100));
    let mut grains = Vec::new();
    fire.step(
        &mut world,
        &mut physics,
        &mut grains,
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    assert_eq!(grains[0].mat, 17);
    assert!(grains[0].ember > 0.0);
    let (key, i) = World::location(80, 100);
    world.chunks.get_mut(&key).unwrap().water[i] = 1.0;
    for _ in 0..40 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert_eq!(grains[0].mat, 17);
    assert_eq!(grains[0].burning, 0.0);
    world.chunks.get_mut(&key).unwrap().water[i] = 0.0;
    for _ in 0..12 {
        fire.jet(60.0, 100.0, 1.0, 0.0, None);
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert!(grains[0].burning > 0.9 && grains[0].ember > 0.0);
    fire.jets.clear();
    for _ in 0..520 {
        fire.step(
            &mut world,
            &mut physics,
            &mut grains,
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    assert_eq!(grains[0].mat, 11);
    assert!(fire.ash_units > 0);
}
#[test]
fn extinguished_foliage_grass_and_wood_keep_scorched_colors() {
    let (mut world, mut physics, mut grass) = spread_arena();
    let tree = spread_tree(&mut physics, 95, true);
    world.set(90, 115, 12);
    grass.refresh(&world, [0.0; 2], 0);
    let fuel = body_fuel(&physics, tree, 95, 85);
    let (x, y) = match fuel {
        Fuel::Body(_, x, y) => (x, y),
        _ => unreachable!(),
    };
    let r = physics
        .props
        .iter()
        .find(|p| p.id == tree)
        .unwrap()
        .raster
        .as_ref()
        .unwrap();
    let i = y as usize * r.width + x as usize;
    let before = r.colors[i];
    let mut fire = FireSystem::default();
    fire.ignite(fuel);
    fire.ignite(Fuel::Terrain(90, 115));
    for _ in 0..20 {
        fire.step_with_grass(
            &mut world,
            &mut physics,
            &mut Vec::new(),
            Some(&grass),
            [0.0; 2],
            [20.0; 2],
            1.0 / 60.0,
        );
    }
    let ids: Vec<_> = fire.probes.iter().skip(2).map(|p| p[2] as u32).collect();
    for id in ids {
        fire.feedback(id, 0.0, 1.0, 0.0);
    }
    fire.step_with_grass(
        &mut world,
        &mut physics,
        &mut Vec::new(),
        Some(&grass),
        [0.0; 2],
        [20.0; 2],
        1.0 / 60.0,
    );
    let r = physics
        .props
        .iter()
        .find(|p| p.id == tree)
        .unwrap()
        .raster
        .as_ref()
        .unwrap();
    assert_eq!(r.cells[i], 14);
    assert!((r.colors[i] >> 8 & 255) < (before >> 8 & 255));
    assert_eq!(world.get(90, 115), Some(12));
    assert_ne!(world.color(90, 115), 0);
    let id = physics.spawn(BodyKind::Crate, 160.0, 100.0).unwrap();
    physics.scorch(id, 0, 0);
    assert!(physics.props.iter().find(|p| p.id == id).unwrap().foliage[3] < 0.0);
}

#[test]
fn scorch_has_a_feathered_irregular_edge_and_does_not_accumulate_to_black() {
    use strata_native::fracture::{Raster, Voxel};
    let voxels: Vec<_> = (0..15)
        .flat_map(|y| (0..15).map(move |x| Voxel { x, y, mat: 8 }))
        .collect();
    let mut physics = Physics::new(20.0, 20.0);
    let id = physics
        .make_tree(
            Raster::from_full_voxels(&voxels).unwrap(),
            [7.0, 14.0],
            false,
        )
        .unwrap();
    physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_mut()
        .unwrap()
        .colors
        .fill(0xc0c0c0);
    physics.scorch(id, 7, 7);
    let colors = physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .colors
        .clone();
    let unique: std::collections::HashSet<_> = colors.iter().copied().collect();
    assert!(
        unique.len() >= 5,
        "scorch is a solid stamp without a feathered edge"
    );
    let width = physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_ref()
        .unwrap()
        .width;
    assert!(
        (1..=3).any(|d| colors[7 * width + 7 - d] != colors[7 * width + 7 + d]),
        "scorch is perfectly symmetric"
    );
    for _ in 0..60 {
        physics.scorch(id, 7, 7);
    }
    assert_eq!(
        physics
            .props
            .iter()
            .find(|p| p.id == id)
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .colors,
        colors
    );
}
