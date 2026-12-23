use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, Physics},
    simulation::{Grain, Input, Simulation},
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    s.physics = Physics::new(35.0, 100.0);
    s.teleport(35.0, 100.0);
    s.camera = [0.0, 0.0];
    s.free_camera = true;
    s.weather.enabled = false;
    for x in 0..512 {
        s.world.set(x, 160, 2);
    }
    s
}
#[test]
fn walking_disturbs_every_loose_material_without_deleting_it() {
    for mat in [3, 4, 5, 6, 7, 11] {
        let mut s = arena();
        for x in 35..56 {
            for y in 156..160 {
                s.world.set(x, y, mat);
            }
        }
        s.teleport(45.0, 137.0);
        s.player.grounded = true;
        s.player.vx = 76.0;
        s.free_camera = false;
        let before = s
            .world
            .chunks
            .values()
            .flat_map(|c| &c.cells)
            .filter(|&&m| m != 0)
            .count();
        s.disturb_ground(0.05);
        assert!(!s.grains.is_empty(), "material {mat}");
        assert!(s.grains.iter().any(|g| g.vx.abs() > 0.1));
        assert_eq!(
            before,
            s.world
                .chunks
                .values()
                .flat_map(|c| &c.cells)
                .filter(|&&m| m != 0)
                .count()
                + s.grains.len()
        );
        if mat == 11 {
            assert!(s.sparks.iter().any(|s| s.kind == 11));
        }
    }
}
#[test]
fn falling_soil_packs_into_a_heap_instead_of_a_single_column() {
    let mut s = arena();
    for i in 0..180 {
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0,
            seed: 0,
            x: 250.0 + (i % 7) as f32 - 3.0,
            y: 30.0 - (i / 7) as f32 * 0.6,
            vx: (i % 13) as f32 - 6.0,
            vy: 0.0,
            mat: 5,
        });
    }
    for _ in 0..210 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let mut cells = Vec::new();
    for y in 60..160 {
        for x in 200..300 {
            if s.world.get(x, y) == Some(5) {
                cells.push((x, y));
            }
        }
    }
    assert_eq!(
        cells.len() + s.grains.iter().filter(|g| g.mat == 5).count(),
        180
    );
    assert!(cells.len() > 160);
    let width =
        cells.iter().map(|p| p.0).max().unwrap() - cells.iter().map(|p| p.0).min().unwrap() + 1;
    let height = 160 - cells.iter().map(|p| p.1).min().unwrap();
    assert!(width > height, "needle shaped pile {width} x {height}");
}
#[test]
fn old_soft_slivers_crumble_but_stone_stays_rigid() {
    let mut s = arena();
    for (mat, y) in [(1, 70), (2, 90)] {
        let v = (0..28)
            .map(|i| Voxel { x: 200 + i, y, mat })
            .collect::<Vec<_>>();
        s.physics.spawn_raster(Raster::from_voxels(&v).unwrap());
    }
    s.physics.crumble_soft_slivers();
    assert_eq!(s.physics.released_pixels.len(), 28);
    assert!(s.physics.released_pixels.iter().all(|p| p.mat == 5));
    assert_eq!(s.physics.props.len(), 1);
    assert_eq!(s.physics.props[0].kind, BodyKind::TerrainChunk);
    assert_eq!(s.physics.props[0].raster.as_ref().unwrap().count(), 28);
}

#[test]
fn tall_loose_soil_column_collapses_quickly_without_losing_material() {
    let mut s = arena();
    for y in 85..160 {
        for x in 248..250 {
            s.world.set(x, y, 5);
        }
    }
    for _ in 0..60 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let mut remaining = 0;
    for y in 0..160 {
        for x in 170..330 {
            if s.world.get(x, y) == Some(5) {
                remaining += 1;
                assert!(y > 130, "soil still forms a tall column at {x},{y}");
            }
        }
    }
    assert_eq!(
        remaining + s.grains.iter().filter(|g| g.mat == 5).count(),
        150
    );
}

#[test]
fn contact_breaks_a_cohesive_loose_edge_that_is_stable_at_rest() {
    let mut s = arena();
    for y in 157..160 {
        s.world.set(250, y, 7);
    }
    assert_eq!(
        strata_native::granular::downhill(&s.world, &s.physics, 250, 157, 7, false, 1),
        None
    );
    assert_eq!(
        strata_native::granular::downhill(&s.world, &s.physics, 250, 157, 7, true, 1),
        Some(1)
    );
    s.teleport(245.0, 140.0);
    s.free_camera = false;
    for _ in 0..2 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    assert!(s.grains.iter().any(|g| g.mat == 7));
    let h = s.physics.spawn(BodyKind::Crate, 280.0, 100.0);
    assert!(h.is_some());
    let p = s.physics.props.last().unwrap();
    s.physics.scene.bodies[p.handle].set_linvel(rapier2d::prelude::Vector::new(1.0, 0.0), true);
    assert!(s.physics.moving_contact(280.0, 100.0));
    assert!(!s.physics.moving_contact(300.0, 100.0));
}

#[test]
fn destroyed_foliage_becomes_falling_nonblocking_leaf_particles() {
    let mut s = arena();
    let v = (0..30)
        .map(|i| Voxel {
            x: 230 + i % 6,
            y: 90 + i / 6,
            mat: 14,
        })
        .chain(std::iter::once(Voxel {
            x: 232,
            y: 95,
            mat: 8,
        }))
        .collect::<Vec<_>>();
    let id = s
        .physics
        .spawn_raster(Raster::from_voxels(&v).unwrap())
        .unwrap();
    s.physics.shed_leaves(id, 233.0, 92.0, 12.0);
    let first = s
        .physics
        .released_pixels
        .iter()
        .filter(|p| p.mat == 14)
        .count();
    assert!(
        first > 0 && first < 30,
        "one hit must keep most foliage attached"
    );
    for _ in 0..60 {
        s.physics.shed_leaves(id, 233.0, 92.0, 12.0);
    }
    assert_eq!(
        s.physics
            .released_pixels
            .iter()
            .filter(|p| p.mat == 14)
            .count(),
        30
    );
    for _ in 0..240 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let leaves = s.grains.iter().filter(|g| g.mat == 14).collect::<Vec<_>>();
    assert_eq!(leaves.len(), 30);
    assert!(
        leaves
            .iter()
            .all(|g| g.y > 150.0 && g.y < 160.0 && g.vy.abs() < 1.0)
    );
    assert!(!s.world.chunks.values().any(|c| c.cells.contains(&14)));
}

#[test]
fn floor_contact_keeps_sideways_momentum_instead_of_stacking_at_impact() {
    for mat in [3, 4, 5, 7] {
        let mut s = arena();
        s.wind = 0.0;
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0,
            seed: 17,
            x: 220.5,
            y: 159.5,
            vx: 140.0,
            vy: 10.0,
            mat,
        });
        for _ in 0..6 {
            s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
        }
        assert!(
            s.grains.iter().any(|g| g.mat == mat && g.x > 225.0),
            "material {mat} lost floor tangent velocity"
        );
    }
}
#[test]
fn wind_and_explosions_accelerate_existing_particles_sideways() {
    let mut s = arena();
    s.wind = 60.0;
    for mat in [3, 4, 5, 11, 14] {
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0,
            seed: 123 + mat as u32,
            x: 230.0,
            y: 20.0,
            vx: 0.0,
            vy: 0.0,
            mat,
        });
    }
    for _ in 0..12 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    assert!(
        s.grains.iter().all(|g| g.vx > 2.0),
        "wind must affect ordinary grains too"
    );
    s.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 19,
        x: 260.0,
        y: 80.0,
        vx: 0.0,
        vy: 0.0,
        mat: 4,
    });
    s.blast(245.0, 80.0, 15.0);
    assert!(s.grains.iter().any(|g| g.seed == 19 && g.vx > 20.0));
}
#[test]
fn leaf_cloud_has_independent_fall_rates_and_lateral_flutter() {
    let mut s = arena();
    s.wind = 0.0;
    for y in 30..40 {
        for x in 230..240 {
            s.grains.push(Grain {
                ember: 0.0,
                burning: 0.0,
                color: 0,
                seed: 0,
                x: x as f32 + 0.5,
                y: y as f32 + 0.5,
                vx: 8.0,
                vy: -5.0,
                mat: 14,
            });
        }
    }
    for _ in 0..36 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let vy = s
        .grains
        .iter()
        .map(|g| g.vy as i32)
        .collect::<std::collections::HashSet<_>>();
    let vx = s
        .grains
        .iter()
        .map(|g| g.vx as i32)
        .collect::<std::collections::HashSet<_>>();
    assert!(
        vy.len() > 15 && vx.len() > 15,
        "leaf rows synchronized into stripes"
    );
    assert_eq!(s.grains.len(), 100);
}
#[test]
fn sustained_dense_soil_rain_settles_into_a_broad_heap() {
    let mut s = arena();
    s.wind = 0.0;
    for tick in 0..240 {
        if tick < 120 {
            for j in 0..8 {
                s.grains.push(Grain {
                    ember: 0.0,
                    burning: 0.0,
                    color: 0,
                    seed: 0,
                    x: 245.5 + (j % 3) as f32,
                    y: 25.0 - (j / 3) as f32,
                    vx: 0.0,
                    vy: 0.0,
                    mat: 5,
                });
            }
        }
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    let mut minx = 512;
    let mut maxx = 0;
    let mut miny = 160;
    let mut mass = 0;
    for y in 0..160 {
        for x in 100..400 {
            if s.world.get(x, y) == Some(5) {
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                mass += 1;
            }
        }
    }
    assert_eq!(mass + s.grains.iter().filter(|g| g.mat == 5).count(), 960);
    assert!(
        maxx - minx > (160 - miny) * 3 / 2 && 160 - miny < 35,
        "heap is too steep: {} x {}",
        maxx - minx,
        160 - miny
    );
}
