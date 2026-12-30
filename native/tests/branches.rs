use strata_native::{
    branches::{lightning, offset, unbend},
    noise::Noise,
    vegetation::tree_raster,
};
#[test]
fn lightning_paths_are_seeded_irregular_and_keep_both_endpoints() {
    let a = [0.0, 0.0];
    let b = [55.0, -40.0];
    let p = lightning(Noise(137), a, b, 11);
    assert_eq!(p.first(), Some(&a));
    assert_eq!(p.last(), Some(&b));
    assert_eq!(p, lightning(Noise(137), a, b, 11));
    assert_ne!(p, lightning(Noise(137), a, b, 12));
    assert!(p.len() > 8 && p.len() <= 17);
    let turns = p
        .windows(3)
        .map(|p| {
            (p[1][0] - p[0][0]) * (p[2][1] - p[1][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[1][0])
        })
        .collect::<Vec<_>>();
    assert!(turns.iter().any(|v| *v > 0.0) && turns.iter().any(|v| *v < 0.0));
}
#[test]
fn inverse_elastic_mapping_has_no_folds_and_keeps_trunk_fixed() {
    let size = [130.0, 240.0];
    let flex = [0.14, -0.14, 0.12, -2.0, -0.13, 0.14, -0.12, 1.0];
    for y in -120..120 {
        assert_eq!(offset([-2.0, y as f32], size, flex), 0.0);
        for x in -60..60 {
            let p = [x as f32, y as f32];
            let posed = [p[0], p[1] + offset(p, size, flex)];
            let q = unbend(posed, size, flex);
            assert!((q[1] - p[1]).abs() < 0.002);
            let next = [p[0], p[1] + 1.0];
            assert!(next[1] + offset(next, size, flex) > posed[1]);
        }
    }
    assert_eq!(
        std::mem::size_of::<strata_native::physics::BodyInstance>(),
        224
    );
}
#[test]
fn branch_variations_produce_continuous_connected_wood() {
    for seed in [42, 137, 983] {
        let r = tree_raster(200, 360, 240, seed);
        let groups = strata_native::fracture::components(
            r.voxels()
                .into_iter()
                .filter(|v| matches!(v.mat, 8 | 15))
                .collect(),
        );
        assert_eq!(
            groups.len(),
            1,
            "lightning bends cannot create floating twigs"
        );
    }
}

#[test]
fn branch_springs_respond_independently_and_settle_after_an_impact() {
    use strata_native::{
        physics::Physics,
        vegetation::{Forest, Root},
        world::World,
    };
    let mut world = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            world.chunks.insert((x, y), world.terrain.generate(x, y));
        }
    }
    for x in 195..206 {
        world.set(x, 300, 2);
    }
    let mut physics = Physics::new(20.0, 20.0);
    let r = tree_raster(200, 300, 180, 137);
    let local = [200.0 - r.origin[0] as f32, 300.0 - r.origin[1] as f32];
    let id = physics.make_tree(r, [200.0, 300.0], false).unwrap();
    let mut forest = Forest::new(137);
    forest.sites.clear();
    forest.roots.push(Root {
        id,
        x: 200.0,
        y: 300.0,
        local,
        shake: 0.0,
        base_angle: 0.0,
        branch_angles: [0.0; 6],
        branch_velocity: [0.0; 6],
    });
    forest.shake(id, 0.1);
    let mut peak = 0.0_f32;
    let mut reversed = false;
    let mut previous = 0.0;
    for tick in 0..600 {
        forest.update(&world, &mut physics, [0.0, 0.0], tick, 0.0, &mut Vec::new());
        let angle = forest.roots[0].branch_angles[0];
        peak = peak.max(angle.abs());
        if tick > 10 && angle * previous < 0.0 {
            reversed = true;
        }
        previous = angle;
    }
    assert!(peak > 0.01 && reversed);
    assert!(
        forest.roots[0]
            .branch_angles
            .iter()
            .all(|a| a.abs() < 0.0001)
    );
    let saved = physics.saved_props().pop().unwrap();
    let flex = saved.flex;
    let mut restored = Physics::new(0.0, 0.0);
    restored.restore_prop(saved).unwrap();
    assert_eq!(restored.props[0].flex, flex);
}

#[test]
fn player_brushes_high_crowns_both_ways_and_leaves_spring_back() {
    use strata_native::{physics::Physics, simulation::Player, vegetation::Forest};
    for (speed, foreground, fallen) in [
        (76.0, false, false),
        (-76.0, true, false),
        (76.0, true, true),
    ] {
        let mut physics = Physics::new(20.0, 20.0);
        let raster = tree_raster(200, 270, 190, 137);
        let point = raster
            .voxels()
            .into_iter()
            .find(|v| {
                v.mat == 14
                    && v.y < 170
                    && [-3.0, 0.0, 3.0].into_iter().all(|dx| {
                        raster.at(
                            v.x as f32 + dx - raster.origin[0] as f32 - raster.width as f32 * 0.5,
                            v.y as f32 - raster.origin[1] as f32 - raster.height as f32 * 0.5,
                        ) == 14
                    })
            })
            .unwrap();
        let id = physics
            .make_tree(raster, [200.0, 270.0], foreground)
            .unwrap();
        if fallen {
            physics.uproot(id);
        }
        let original = physics.props[0].raster.as_ref().unwrap().cells.clone();
        let mut forest = Forest::new(137);
        let player = Player {
            x: point.x as f32,
            y: point.y as f32 - 9.5,
            vx: speed,
            vy: 0.0,
            grounded: false,
        };
        // Deliberately far above the root: this must not use shrub/root proximity.
        assert!(270.0 - player.y > 90.0);
        for tick in 1..23 {
            forest.interact(&mut physics, Some(&player), [0.0, 0.0], tick);
        }
        let p = &physics.props[0];
        assert!(
            p.foliage[4] * speed.signum() > 2.0,
            "contact must bend with motion"
        );
        assert!(
            !physics.point_actor_solid(player.x, player.y + 9.5),
            "leaf contact cannot block the player"
        );
        assert_eq!(
            p.raster.as_ref().unwrap().cells,
            original,
            "ordinary brushing must not erase the canopy"
        );
        let saved = physics.saved_props().pop().unwrap();
        let foliage = saved.foliage;
        let mut restored = Physics::new(0.0, 0.0);
        restored.restore_prop(saved).unwrap();
        assert_eq!(restored.props[0].foliage, foliage);
        for tick in 24..264 {
            forest.interact(&mut physics, None, [0.0, 0.0], tick);
        }
        assert_eq!(
            physics.props[0].foliage, [0.0; 8],
            "the crown must recover completely"
        );
    }
}

#[test]
fn canopy_inverse_is_continuous_and_keeps_distant_leaves_fixed() {
    use strata_native::branches::{foliage_offset, foliage_unbend};
    let brush = [0.0, 0.0, 26.0, 0.0, 7.0, 4.0, 0.0, 0.0];
    for y in -40..40 {
        for x in -40..40 {
            let q = [x as f32, y as f32];
            let offset = foliage_offset(q, brush);
            let posed = [q[0] + offset[0], q[1] + offset[1]];
            let rest = foliage_unbend(posed, brush);
            assert!(
                (q[0] - rest[0]).hypot(q[1] - rest[1]) < 0.025,
                "inverse sampling must not tear or fold the crown"
            );
            if q[0].hypot(q[1]) >= 26.0 {
                assert_eq!(offset, [0.0; 2]);
            }
        }
    }
}

fn canopy_with_branch(covered: bool) -> strata_native::fracture::Raster {
    use strata_native::fracture::{Raster, Voxel};
    let v = (0..41)
        .flat_map(|y| {
            (0..41).map(move |x| Voxel {
                x,
                y,
                mat: if (19..22).contains(&x) {
                    if covered { 15 } else { 8 }
                } else {
                    14
                },
            })
        })
        .collect::<Vec<_>>();
    Raster::from_full_voxels(&v).unwrap()
}
#[test]
fn displaced_foliage_does_not_carry_branch_shaped_holes_or_bark_colors() {
    use strata_native::branches::{canopy_source, foliage_material, foliage_offset};
    for covered in [false, true] {
        let r = canopy_with_branch(covered);
        let original = r.cells.clone();
        for motion in [[7.0, 0.0], [-7.0, 0.0], [6.0, 4.0], [-6.0, -4.0]] {
            let brush = [0.0, 0.0, 26.0, 0.0, motion[0], motion[1], 0.0, 0.0];
            for y in -10..=10 {
                let source = [0.0, y as f32];
                let d = foliage_offset(source, brush);
                let point = [source[0] + d[0], source[1] + d[1]];
                assert_eq!(r.at(point[0], point[1]), 14);
                assert_eq!(
                    foliage_material(&r, point, brush),
                    14,
                    "gap from wood at {source:?}"
                );
                let donor = canopy_source(&r, source).unwrap();
                assert!(matches!(r.at(donor[0], donor[1]), 14 | 15));
            }
        }
        assert_eq!(r.cells, original, "brushing must not create material");
    }
}
#[test]
fn natural_air_gaps_and_cut_canopy_stay_transparent() {
    use strata_native::branches::{canopy_bridge, canopy_source, foliage_material, foliage_offset};
    let mut r = canopy_with_branch(false);
    assert!(canopy_bridge(&r, [0.0, 0.0]).is_some());
    for y in 0..41 {
        r.cells[y * 41 + 18] = 0;
    }
    assert!(
        canopy_bridge(&r, [0.0, 0.0]).is_none(),
        "air must break the under-branch bridge"
    );
    r.cells[20 * 41 + 20] = 0;
    assert!(canopy_source(&r, [0.0, 0.0]).is_none());
    let brush = [0.0, 0.0, 26.0, 0.0, 7.0, 0.0, 0.0, 0.0];
    let d = foliage_offset([0.0, 0.0], brush);
    assert_eq!(
        foliage_material(&r, d, brush),
        0,
        "a destroyed hole regrew during brushing"
    );
}
