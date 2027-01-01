use strata_native::{
    physics::Physics,
    simulation::{Grain, Simulation},
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.teleport(20.0, 20.0);
    s.world.chunks.clear();
    for cy in 0..4 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        s.world.set(x, 260, 2);
    }
    s.world.structural_changes.clear();
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.wind = 0.0;
    s
}
fn step(s: &mut Simulation, n: usize) {
    for _ in 0..n {
        s.step(&Default::default(), [0.0; 2], 1.0 / 60.0);
    }
}
fn high(s: &Simulation, mat: u8) -> usize {
    (60..180)
        .flat_map(|y| (100..300).map(move |x| (x, y)))
        .filter(|&(x, y)| s.world.get(x, y) == Some(mat))
        .count()
        + s.grains
            .iter()
            .filter(|g| g.mat == mat && g.y < 180.0)
            .count()
}
#[test]
fn standard_powders_fall_after_their_sleeping_support_is_removed() {
    for mat in [3, 4, 5, 7, 11, 17, 21] {
        let mut s = arena();
        for x in 170..230 {
            s.world.set(x, 140, 2);
        }
        for y in 130..140 {
            for x in 180..220 {
                s.world.set(x, y, mat);
            }
        }
        step(&mut s, 180);
        let initial = high(&s, mat);
        for x in 170..230 {
            s.world.set(x, 140, 0);
        }
        step(&mut s, 480);
        assert_eq!(
            high(&s, mat),
            0,
            "material {mat} remains above vanished support; initial {initial}"
        );
    }
}
#[test]
fn unsupported_standard_powders_fall_from_midair() {
    for mat in [3, 4, 5, 7, 11, 17, 21] {
        let mut s = arena();
        for y in 100..110 {
            for x in 180..220 {
                s.world.set(x, y, mat);
            }
        }
        step(&mut s, 480);
        assert_eq!(high(&s, mat), 0, "material {mat} remains suspended");
    }
}
#[test]
fn normal_blast_does_not_leave_motionless_unbacked_particles() {
    let mut s = Simulation::new(137);
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.wind = 0.0;
    s.free_camera = true;
    let x = s.player.x + 24.0;
    let y = s.world.terrain.surface(x as i32) as f32 + 12.0;
    s.blast(x, y, 32.0);
    step(&mut s, 400);
    let frozen: Vec<_> = s
        .grains
        .iter()
        .filter(|g| {
            [3, 4, 5, 7, 11, 21].contains(&g.mat)
                && g.vx.abs() < 0.01
                && g.vy.abs() < 0.01
                && s.world.get(g.x.floor() as i32, (g.y + 1.0).floor() as i32) == Some(0)
                && !s.physics.point_solid(g.x, g.y + 1.0)
        })
        .map(|g| (g.seed, g.mat, g.x.to_bits(), g.y.to_bits()))
        .collect();
    step(&mut s, 120);
    for id in frozen {
        assert!(
            !s.grains
                .iter()
                .any(|g| (g.seed, g.mat, g.x.to_bits(), g.y.to_bits()) == id),
            "unsupported motionless particle {id:?}"
        );
    }
}

#[test]
fn streamed_out_rigid_support_wakes_powder_on_its_remaining_loaded_side() {
    use rapier2d::prelude::RigidBodyType;
    use strata_native::fracture::{Raster, Voxel};
    for mat in [3, 4, 5, 7, 11, 17, 21] {
        let mut s = arena();
        let cells: Vec<_> = (140..144)
            .flat_map(|y| (40..240).map(move |x| Voxel { x, y, mat: 2 }))
            .collect();
        let id = s
            .physics
            .spawn_raster(Raster::from_full_voxels(&cells).unwrap())
            .unwrap();
        let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        s.physics.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
        for y in 135..140 {
            for x in 185..215 {
                s.world.set(x, y, mat);
            }
        }
        step(&mut s, 180);
        assert!(
            high(&s, mat) > 0,
            "fixture material {mat} never rested on plank"
        );
        // Only the remote end of the beam loses its chunk. The powder's own
        // 3x3 dependency halo stays loaded and the beam's pose does not move.
        s.world.chunks.remove(&(0, 1));
        step(&mut s, 480);
        assert!(!s.physics.scene.bodies[h].is_enabled());
        assert_eq!(
            high(&s, mat),
            0,
            "material {mat} asleep on disabled rigid support"
        );
    }
}

#[test]
fn clay_cannot_deposit_on_a_tall_one_or_two_pixel_tip() {
    for width in [1, 2] {
        let mut s = arena();
        for y in 100..260 {
            for x in 200..200 + width {
                s.world.set(x, y, 7);
            }
        }
        assert!(
            !strata_native::granular::deposit(&mut s.world, &s.physics, [200.5, 99.5], 7, 1),
            "clay extends a {width}px needle instead of falling sideways"
        );
    }
}
#[test]
fn periodic_compaction_cannot_extend_clay_needles() {
    for width in [1, 2] {
        let mut s = arena();
        for y in 100..260 {
            for x in 200..200 + width {
                s.world.set(x, y, 7);
            }
        }
        s.grains.push(Grain {
            x: 200.5,
            y: 99.5,
            vx: 0.0,
            vy: 0.0,
            mat: 7,
            color: 0,
            seed: 1,
            ember: 0.0,
            burning: 0.0,
        });
        s.physics.compact_grains(&mut s.world, &mut s.grains);
        assert_eq!(
            s.grains.len(),
            1,
            "compaction cemented unstable {width}px clay tip"
        );
        assert_eq!(s.world.get(200, 99), Some(0));
    }
}

#[test]
fn settling_clay_stream_forms_no_long_one_or_two_pixel_spikes_and_keeps_mass() {
    let mut s = arena();
    for i in 0..600 {
        s.grains.push(Grain {
            x: 200.5 + (i % 5) as f32,
            y: 40.0 - (i / 5) as f32 * 0.3,
            vx: (i % 9) as f32 - 4.0,
            vy: 0.0,
            mat: 7,
            color: 0,
            seed: 0,
            ember: 0.0,
            burning: 0.0,
        });
    }
    step(&mut s, 480);
    let count = s
        .world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|m| **m == 7)
        .count()
        + s.grains.iter().filter(|g| g.mat == 7).count();
    assert_eq!(count, 600);
    for w in [1, 2] {
        for x in 100..300 {
            let mut run = 0;
            for y in 100..260 {
                if (x..x + w).all(|xx| s.world.get(xx, y) == Some(7))
                    && s.world.get(x - 1, y) == Some(0)
                    && s.world.get(x + w, y) == Some(0)
                {
                    run += 1;
                } else {
                    run = 0;
                }
                assert!(run <= 3, "clay has a {w}px spike at {x},{y}, run {run}");
            }
        }
    }
}

#[test]
#[ignore = "bounded CPU benchmark; run separately without compilation/GPU load"]
fn benchmark_stable_compaction() {
    use std::time::Instant;
    fn legacy(s: &mut Simulation) {
        let mut i = 0;
        let mut count = 0;
        while i < s.grains.len() && count < 1024 {
            let g = &s.grains[i];
            let x = g.x.floor() as i32;
            let y = g.y.floor() as i32;
            if matches!(g.mat, 3 | 4 | 5 | 7 | 11)
                && g.vx.abs() < 8.0
                && g.vy.abs() < 8.0
                && s.world.get(x, y) == Some(0)
                && s.world.get(x, y + 1).is_some_and(|m| m != 0)
                && !s.physics.point_solid(g.x, g.y)
            {
                s.world.set(x, y, g.mat);
                s.grains.swap_remove(i);
                count += 1;
            } else {
                i += 1;
            }
        }
    }
    let mut samples: [Vec<f64>; 2] = Default::default();
    for trial in 0..40 {
        for mode in if trial % 2 == 0 { [0, 1] } else { [1, 0] } {
            let mut s = arena();
            for row in 0..8 {
                for x in 68..372 {
                    s.world.set(x, 101 + row * 16, 2);
                }
                for x in 70..370 {
                    let y = 100 + row * 16;
                    s.world.set(x, y + 1, 2);
                    s.grains.push(Grain {
                        x: x as f32 + 0.5,
                        y: y as f32 + 0.5,
                        vx: 0.0,
                        vy: 0.0,
                        mat: 7,
                        color: 0,
                        seed: 1,
                        ember: 0.0,
                        burning: 0.0,
                    });
                }
            }
            // Resolve COW before measuring. Both algorithms see identical broad ledges.
            for c in s.world.chunks.values_mut() {
                std::hint::black_box(c);
            }
            let t = Instant::now();
            if mode == 0 {
                legacy(&mut s);
            } else {
                s.physics.compact_grains(&mut s.world, &mut s.grains);
            }
            let us = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(s.grains.len(), 2400 - 1024);
            if trial >= 8 {
                samples[mode].push(us);
            }
        }
    }
    for (mode, v) in samples.iter_mut().enumerate() {
        v.sort_by(f64::total_cmp);
        eprintln!(
            "COMPACT {} 1024 cells p50 {:.1} p95 {:.1} us",
            if mode == 0 { "legacy" } else { "stable" },
            v[16],
            v[30]
        );
    }
}

#[test]
fn existing_thin_clay_columns_collapse_after_loading() {
    for width in [1, 2] {
        let mut s = arena();
        for y in 160..260 {
            for x in 200..200 + width {
                s.world.set(x, y, 7);
            }
        }
        let saved = strata_native::save::Snapshot::capture(&s).unwrap();
        let mut restored = saved.restore().unwrap();
        step(&mut restored, 240);
        let mut count = restored.grains.iter().filter(|g| g.mat == 7).count();
        for y in 0..260 {
            for x in 0..512 {
                if restored.world.get(x, y) == Some(7) {
                    count += 1;
                    assert!(y > 220, "old {width}px clay needle remains at {x},{y}");
                }
            }
        }
        assert_eq!(count, 100 * width as usize);
    }
}
