use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, PX, Physics},
    save::Snapshot,
    simulation::{Grain, Simulation},
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(10.0, 10.0);
    for cy in 0..4 {
        for cx in 0..5 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    s.teleport(10.0, 10.0);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s
}
fn fragment(s: &mut Simulation, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let mut r = Raster::from_full_voxels(
        &(y..y + h)
            .flat_map(|y| (x..x + w).map(move |x| Voxel { x, y, mat: 2 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    r.colors = (0..r.cells.len())
        .map(|i| if i % 3 == 0 { 0x657b82 } else { 0x829793 })
        .collect();
    let id = s.physics.spawn_raster(r).unwrap();
    let p = s.physics.props.iter_mut().find(|p| p.id == id).unwrap();
    p.kind = BodyKind::StoneFragment;
    s.physics.scene.bodies[p.handle].sleep();
    id
}
fn stone_cells(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m == 2)
        .count()
}
#[test]
fn rotated_resting_rocks_free_body_slots_and_keep_exact_mass_palette_and_save() {
    let mut s = arena();
    let id = fragment(&mut s, 110, 110, 13, 9);
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_rotation(rapier2d::prelude::Rotation::new(0.61), false);
    s.physics.scene.bodies[h].sleep();
    assert_eq!(s.physics.compact_rocks(&mut s.world, 0, false), 1);
    assert!(s.physics.props.is_empty());
    assert_eq!(stone_cells(&s), 117);
    let colors: Vec<_> = s
        .world
        .colors
        .values()
        .flatten()
        .copied()
        .filter(|c| *c != 0)
        .collect();
    assert_eq!(colors.len(), 117);
    assert!(colors.iter().all(|c| [0x657b82, 0x829793].contains(c)));
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(stone_cells(&restored), 117);
    assert_eq!(restored.world.colors, s.world.colors);
    assert_eq!(
        restored
            .physics
            .debris_store
            .rocks
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        1
    );
}
#[test]
fn removing_support_reactivates_cached_rock_without_duplication() {
    let mut s = arena();
    for x in 95..125 {
        s.world.set(x, 168, 1);
    }
    fragment(&mut s, 100, 160, 12, 8);
    s.physics.compact_rocks(&mut s.world, 0, false);
    s.physics
        .wake_rocks(&mut s.world, [106.0, 164.0], 30.0, false);
    assert!(s.physics.props.is_empty());
    for x in 95..125 {
        s.world.set(x, 168, 0);
    }
    s.physics
        .wake_rocks(&mut s.world, [106.0, 164.0], 30.0, false);
    assert_eq!(s.physics.props.len(), 1);
    assert_eq!(stone_cells(&s), 0);
    assert_eq!(s.physics.mineral_units(), 96);
    let h = s.physics.props[0].handle;
    let before = s.physics.scene.bodies[h].translation().y * PX;
    for _ in 0..15 {
        s.physics.scene.step();
    }
    assert!(s.physics.scene.bodies[h].translation().y * PX > before + 10.0);
}
#[test]
fn destroyed_cached_cells_never_return_and_pressure_falls_back_to_gravel() {
    let mut s = arena();
    fragment(&mut s, 100, 100, 12, 8);
    s.physics.compact_rocks(&mut s.world, 0, false);
    s.world.set(100, 100, 0);
    s.physics
        .wake_rocks(&mut s.world, [106.0, 104.0], 20.0, true);
    assert_eq!(s.physics.mineral_units(), 95);
    assert_eq!(stone_cells(&s), 0);
    let id = fragment(&mut s, 150, 100, 5, 5);
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::new(5.0, 0.0), true);
    s.physics.compact_rocks(&mut s.world, 256, true);
    assert!(s.physics.released_pixels.iter().any(|p| p.mat == 4));
    assert_eq!(
        s.physics.mineral_units() + s.physics.released_pixels.len() + stone_cells(&s),
        120
    );
}
#[test]
fn more_than_256_fragments_can_accumulate_without_exhausting_the_live_budget() {
    let mut s = arena();
    for i in 0..600 {
        s.physics.compact_rocks(&mut s.world, 32, true);
        fragment(&mut s, 20 + (i % 60) * 6, 30 + (i / 60) * 6, 3, 3);
    }
    assert!(s.physics.props.len() <= 225);
    assert_eq!(stone_cells(&s) + s.physics.mineral_units(), 600 * 9);
}
#[test]
fn offscreen_grains_are_saved_and_restored_to_the_viewport_with_their_velocity() {
    let mut s = arena();
    let g = Grain {
        ember: 0.0,
        burning: 0.0,
        x: 600.5,
        y: 180.5,
        vx: 32.0,
        vy: -11.0,
        mat: 4,
        color: 0x657b82,
        seed: 71,
    };
    s.grains.push(g);
    s.physics.stream_grains(&mut s.grains, s.camera);
    assert!(s.grains.is_empty());
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    restored
        .physics
        .stream_grains(&mut restored.grains, [450.0, 0.0]);
    assert_eq!(restored.grains.len(), 1);
    assert_eq!(restored.grains[0].vx, 32.0);
    assert_eq!(restored.grains[0].color, 0x657b82);
    restored.grains[0].x = 200.5;
    restored.grains[0].y = 200.5;
    restored.grains[0].vx = 0.0;
    restored.grains[0].vy = 0.0;
    // A resting gravel pixel needs a stable ledge, not a one-pixel pedestal.
    for x in 199..=201 {
        restored.world.set(x, 201, 2);
    }
    restored
        .physics
        .compact_grains(&mut restored.world, &mut restored.grains);
    assert!(restored.grains.is_empty());
    assert_eq!(restored.world.get(200, 200), Some(4));
}

#[test]
fn excess_released_gravel_waits_in_chunk_storage_instead_of_stopping_destruction() {
    use strata_native::fracture::ReleasedPixel;
    let mut s = arena();
    s.grains = vec![
        Grain {
            ember: 0.0,
            burning: 0.0,
            x: 100.5,
            y: 100.5,
            vx: 0.0,
            vy: 20.0,
            mat: 4,
            color: 0,
            seed: 19
        };
        24000
    ];
    s.physics.released_pixels = vec![
        ReleasedPixel {
            x: 110.5,
            y: 110.5,
            vx: 25.0,
            vy: -20.0,
            mat: 4,
            color: 0x657b82
        };
        10000
    ];
    s.physics.flush_debris(&mut s.grains, 1, 137);
    assert_eq!(s.grains.len(), 24000);
    assert!(s.physics.released_pixels.is_empty());
    assert_eq!(
        s.physics
            .debris_store
            .grains
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        10000
    );
    s.grains.truncate(23990);
    s.physics.stream_grains(&mut s.grains, [0.0, 0.0]);
    assert_eq!(s.grains.len(), 24000);
    assert_eq!(
        s.physics
            .debris_store
            .grains
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        9990
    );
    assert!(
        s.grains
            .iter()
            .skip(23990)
            .all(|g| g.color == 0x657b82 && g.vx == 25.0)
    );
}

#[test]
fn sandstone_fragment_keeps_material_when_compacted_and_reactivated() {
    let mut s = arena();
    let id = fragment(&mut s, 110, 110, 13, 9);
    let p = s.physics.props.iter_mut().find(|p| p.id == id).unwrap();
    let h = p.handle;
    p.raster.as_mut().unwrap().cells.fill(1);
    s.physics.scene.bodies[h].set_rotation(rapier2d::prelude::Rotation::new(0.61), false);
    s.physics.scene.bodies[h].sleep();
    assert_eq!(s.physics.compact_rocks(&mut s.world, 0, false), 1);
    assert_eq!(stone_cells(&s), 0);
    let count = s
        .world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|m| **m == 1)
        .count();
    assert_eq!(count, 117);
    s.physics
        .wake_rocks(&mut s.world, [116.0, 114.0], 40.0, true);
    assert_eq!(s.physics.mineral_units(), 117);
    assert!(s.physics.props.iter().all(|p| {
        p.raster
            .as_ref()
            .unwrap()
            .cells
            .iter()
            .all(|m| *m == 0 || *m == 1)
    }));
}
