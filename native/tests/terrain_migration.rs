use strata_native::{
    physics::{PX, Physics},
    save::Snapshot,
    simulation::Simulation,
    terrain::{CHUNK, GENERATOR_VERSION, Terrain},
    vegetation::{Root, tree_raster},
};
fn legacy() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(317.0, 1100.0);
    s.world.chunks.clear();
    let old = Terrain::with_version(137, 2).unwrap();
    for cy in 8..13 {
        let mut c = old.generate(2, cy);
        c.modified = true;
        s.world.chunks.insert((2, cy), c);
    }
    s.camera = [280.0, 1050.0];
    s.teleport(317.0, old.surface(317) as f32 - 19.0);
    s
}
fn old_snapshot(s: &Simulation) -> Snapshot {
    let mut value = serde_json::to_value(Snapshot::capture(s).unwrap()).unwrap();
    value["generator"] = 2.into();
    serde_json::from_value(value).unwrap()
}
#[test]
fn legacy_baseline_is_upgraded_without_a_seam_to_new_chunks_and_upgrade_is_idempotent() {
    let s = legacy();
    let mut upgraded = old_snapshot(&s).restore().unwrap();
    let t = Terrain::new(137);
    for cy in 8..13 {
        let c = &upgraded.world.chunks[&(2, cy)];
        let new = t.generate(2, cy);
        assert_eq!(c.cells, new.cells, "cells in row {cy}");
        assert_eq!(c.background, new.background);
        assert_eq!(c.anchors, new.anchors);
        assert_eq!(c.water, new.water);
    }
    assert_eq!(upgraded.world.chunks[&(3, 9)].cells, t.generate(3, 9).cells);
    let value = serde_json::to_value(Snapshot::capture(&upgraded).unwrap()).unwrap();
    assert_eq!(value["generator"], GENERATOR_VERSION);
    let again = Snapshot::capture(&upgraded).unwrap().restore().unwrap();
    assert_eq!(
        again.world.chunks[&(2, 9)].cells,
        upgraded.world.chunks[&(2, 9)].cells
    );
    let old = Terrain::with_version(137, 2).unwrap();
    assert_ne!(old.surface(317), t.surface(317));
    assert_eq!(upgraded.player.y, t.surface(317) as f32 - 19.0);
    upgraded.world.chunks.clear();
}
#[test]
fn upgrade_preserves_excavation_placed_material_colors_background_and_edited_water() {
    let mut s = legacy();
    let key = (2, 9);
    let t = Terrain::new(137);
    let new = t.generate(key.0, key.1);
    let c = &s.world.chunks[&key];
    let changed: Vec<_> = c
        .cells
        .iter()
        .enumerate()
        .filter(|(i, m)| **m != new.cells[*i])
        .map(|(i, _)| i)
        .collect();
    assert!(changed.len() >= 5);
    let edits: Vec<_> = changed
        .iter()
        .take(5)
        .map(|i| {
            (
                key.0 * CHUNK + (*i % CHUNK as usize) as i32,
                key.1 * CHUNK + (*i / CHUNK as usize) as i32,
            )
        })
        .collect();
    for (j, &(x, y)) in edits.iter().enumerate() {
        if j == 2 {
            s.world
                .set_colored(x, y, s.world.get(x, y).unwrap(), 0x332211);
        } else if j == 4 {
            let i = strata_native::world::World::location(x, y).1;
            s.world.chunks.get_mut(&key).unwrap().water[i] = 0.625;
        } else {
            let mat = if s.world.get(x, y) == Some(0) { 8 } else { 0 };
            s.world.set(x, y, mat);
        }
    }
    let background_edit = changed[0];
    s.world.chunks.get_mut(&key).unwrap().background[background_edit] = 8;
    let before = s.world.chunks[&key].cells.clone();
    let upgraded = old_snapshot(&s).restore().unwrap();
    for &i in changed.iter().take(5) {
        assert_eq!(upgraded.world.chunks[&key].cells[i], before[i]);
    }
    assert_eq!(upgraded.world.chunks[&key].background[background_edit], 8);
    assert_eq!(upgraded.world.color(edits[2].0, edits[2].1), 0x332211);
    assert_eq!(upgraded.world.chunks[&key].water[changed[4]], 0.625);
}
#[test]
fn naturally_rooted_tree_follows_the_repaired_surface_on_old_map_load() {
    let mut s = legacy();
    let y = Terrain::with_version(137, 2).unwrap().surface(317);
    let raster = tree_raster(317, y, 160, 137);
    let local = [
        (317 - raster.origin[0]) as f32,
        (y - raster.origin[1]) as f32,
    ];
    let id = s
        .physics
        .make_tree(raster, [317.0, y as f32], false)
        .unwrap();
    s.forest.roots.push(Root {
        id,
        x: 317.0,
        y: y as f32,
        local,
        shake: 0.0,
        base_angle: 0.0,
        branch_angles: [0.0; 6],
        branch_velocity: [0.0; 6],
    });
    let prop = &s.physics.props[0];
    let before = s.physics.scene.bodies[prop.handle].translation().y * PX;
    let upgraded = old_snapshot(&s).restore().unwrap();
    let floor = Terrain::new(137).surface(317);
    assert_eq!(upgraded.forest.roots[0].y, floor as f32);
    let prop = &upgraded.physics.props[0];
    let after = upgraded.physics.scene.bodies[prop.handle].translation().y * PX;
    assert!((after - before - (floor - y) as f32).abs() < 0.001);
    assert!(prop.passable && upgraded.physics.scene.bodies[prop.handle].is_fixed());
}

#[test]
fn version_three_ceiling_upgrade_preserves_excavation() {
    let mut s = legacy();
    let old = Terrain::with_version(137, 3).unwrap();
    for cy in 8..13 {
        let mut c = old.generate(2, cy);
        c.modified = true;
        s.world.chunks.insert((2, cy), c);
    }
    let key = (2, 9);
    let new = Terrain::new(137).generate(key.0, key.1);
    let old_cells = &s.world.chunks[&key].cells;
    let differences: Vec<_> = old_cells
        .iter()
        .enumerate()
        .filter(|(i, m)| **m != new.cells[*i])
        .map(|(i, _)| i)
        .collect();
    assert!(
        !differences.is_empty(),
        "ceiling shape must actually change"
    );
    let edited = differences[0];
    let x = key.0 * CHUNK + (edited % CHUNK as usize) as i32;
    let y = key.1 * CHUNK + (edited / CHUNK as usize) as i32;
    s.world.set_colored(x, y, 8, 0x234567);
    let mut value = serde_json::to_value(Snapshot::capture(&s).unwrap()).unwrap();
    value["generator"] = 3.into();
    let upgraded = serde_json::from_value::<Snapshot>(value)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(upgraded.world.get(x, y), Some(8));
    assert_eq!(upgraded.world.color(x, y), 0x234567);
    for i in differences.into_iter().skip(1) {
        assert_eq!(upgraded.world.chunks[&key].cells[i], new.cells[i]);
    }
    // Ceiling-only v3→v4 kept the surface. V5 intentionally carves a lake here.
    assert_eq!(
        old.surface(317),
        Terrain::with_version(137, 4).unwrap().surface(317)
    );
    assert!(Terrain::new(137).surface(317) > old.surface(317));
}
