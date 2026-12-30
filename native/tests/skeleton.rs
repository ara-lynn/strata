use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, PX, Physics},
    skeleton::Skeleton,
    vegetation::tree_raster,
};
#[test]
fn real_branch_network_is_hierarchical_and_bends_without_tearing() {
    let r = tree_raster(200, 270, 190, 137);
    let mut rig =
        Skeleton::from_raster(&r, Some([(200 - r.origin[0]) as usize, r.height - 1])).unwrap();
    assert!(rig.bones.len() > 20 && rig.bones.len() <= 240);
    assert!(rig.bones.iter().skip(1).any(|b| b.parent > 0));
    let still = rig.grid.clone();
    for _ in 0..120 {
        rig.step([30.0, 0.0], [0.0, 0.0], &[], 0.0);
    }
    assert!(
        still
            .iter()
            .zip(&rig.grid)
            .any(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 0.15)
    );
    for y in (0..r.height).step_by(3) {
        for x in (0..r.width).step_by(3) {
            let q = [
                x as f32 - r.width as f32 * 0.5,
                y as f32 - r.height as f32 * 0.5,
            ];
            let rest = rig.unbend(rig.bend(q));
            assert!(
                (rest[0] - q[0]).hypot(rest[1] - q[1]) < 0.035,
                "folded skin at {q:?}"
            );
        }
    }
    for _ in 0..600 {
        rig.step([0.0; 2], [0.0; 2], &[], 0.0);
    }
    assert!(
        rig.bones
            .iter()
            .all(|b| b.angle.abs() < 0.0001 && b.velocity.abs() < 0.0001)
    );
}
fn branch_fixture() -> Raster {
    let mut v = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            v.push(Voxel { x, y, mat: 14 });
        }
    }
    Raster::from_full_voxels(&v).unwrap()
}
#[test]
fn crates_and_rocks_pass_standing_trees_but_collide_with_fallen_wood() {
    use rapier2d::prelude::*;
    for foreground in [false, true] {
        for kind in [BodyKind::Crate, BodyKind::Rock] {
            for fallen in [false, true] {
                let mut p = Physics::new(20.0, 20.0);
                p.scene.gravity = Vector::ZERO;
                let tree = p
                    .make_tree(branch_fixture(), [100.0, 270.0], foreground)
                    .unwrap();
                if fallen {
                    p.uproot(tree);
                    let h = p.props[0].handle;
                    p.scene.bodies[h].set_angvel(0.0, true);
                }
                let moving = p.spawn(kind, 70.0, 220.0).unwrap();
                let h = p.props.iter().find(|p| p.id == moving).unwrap().handle;
                p.scene.bodies[h].set_linvel(Vector::new(76.0 / PX, 0.0), true);
                let mut collided = false;
                for tick in 0..120 {
                    p.step_skeletons([0.0; 2], tick, 8.0, &[]);
                    p.scene.step();
                    let prop = p.props.iter().find(|p| p.id == tree).unwrap();
                    for &c in p.scene.bodies[prop.handle].colliders() {
                        assert_eq!(
                            p.scene.colliders[c].is_sensor(),
                            !fallen || p.scene.colliders[c].user_data == 1
                        );
                        collided |= p
                            .scene
                            .narrow_phase
                            .contact_pairs_with(c)
                            .any(|pair| pair.total_impulse_magnitude() > 0.0001);
                    }
                }
                if fallen {
                    assert!(collided, "fallen wood must retain physical collisions");
                } else {
                    assert!(!collided, "standing trees must not stop crates or stones");
                    assert!(
                        p.scene.bodies[h].translation().x * PX > 140.0,
                        "the object did not pass through the trunk"
                    );
                }
                let state = p.saved_props().into_iter().find(|p| p.id == tree).unwrap();
                let grid = p
                    .props
                    .iter()
                    .find(|p| p.id == tree)
                    .unwrap()
                    .skeleton
                    .as_ref()
                    .unwrap()
                    .grid
                    .clone();
                let mut restored = Physics::new(0.0, 0.0);
                restored.restore_prop(state).unwrap();
                let prop = &restored.props[0];
                assert_eq!(grid, prop.skeleton.as_ref().unwrap().grid);
                for &c in restored.scene.bodies[prop.handle].colliders() {
                    assert_eq!(
                        restored.scene.colliders[c].is_sensor(),
                        !fallen || restored.scene.colliders[c].user_data == 1
                    );
                }
            }
        }
    }
}

#[test]
fn fallen_trees_settle_without_self_sustained_shaking() {
    use rapier2d::prelude::*;
    for wind in [0.0, 15.0] {
        let mut p = Physics::new(20.0, 20.0);
        let first = p.make_tree(branch_fixture(), [100.0, 270.0], true).unwrap();
        p.uproot(first);
        let mut r = branch_fixture();
        r.origin[0] += 34;
        r.origin[1] -= 18;
        let id = p.make_tree(r, [134.0, 252.0], true).unwrap();
        p.uproot(id);
        let handle = p.props.iter().find(|p| p.id == id).unwrap().handle;
        // Overlapping tree silhouettes settle independently on the ground.
        p.scene.insert_collider(
            ColliderBuilder::cuboid(200.0 / PX, 4.0 / PX)
                .translation(Vector::new(180.0 / PX, 278.0 / PX))
                .friction(0.85)
                .restitution(0.0),
            None,
        );
        let mut late_motion = 0.0_f32;
        let mut late_branch = 0.0_f32;
        for tick in 0..1200 {
            p.step_skeletons([0.0; 2], tick, wind, &[]);
            p.scene.step();
            if tick > 1000 {
                let b = &p.scene.bodies[handle];
                late_motion = late_motion.max(b.linvel().length() * PX + b.angvel().abs() * 50.0);
                for prop in &p.props {
                    let rig = prop.skeleton.as_ref().unwrap();
                    late_branch = late_branch.max(
                        rig.bones
                            .iter()
                            .map(|b| b.velocity.abs())
                            .fold(0.0, f32::max),
                    );
                }
            }
        }
        assert!(
            late_motion < 1.0,
            "resting interlocked trees keep moving: {late_motion} px/s"
        );
        assert!(
            late_branch < if wind == 0.0 { 0.005 } else { 0.1 },
            "branch feedback keeps exciting the joint: {late_branch} rad/s"
        );
        // Settling preserves a dynamic body which can be woken by a new impact.
        p.scene.bodies[handle].apply_impulse(Vector::new(400.0, -600.0), true);
        assert!(p.scene.bodies[handle].is_dynamic());
        assert!(!p.scene.bodies[handle].is_sleeping());
        assert!(p.scene.bodies[handle].linvel().length() * PX > 2.0);
    }
}

#[test]
fn shooting_a_fallen_tree_rebuilds_contacts_before_the_next_physics_step() {
    let mut p = Physics::new(20.0, 20.0);
    let bar = |y| {
        Raster::from_full_voxels(
            &(y..y + 8)
                .flat_map(|y| (150..214).map(move |x| Voxel { x, y, mat: 8 }))
                .collect::<Vec<_>>(),
        )
        .unwrap()
    };
    let lower = p.spawn_raster(bar(200)).unwrap();
    let rig = Skeleton::from_raster(
        p.props
            .iter()
            .find(|p| p.id == lower)
            .unwrap()
            .raster
            .as_ref()
            .unwrap(),
        None,
    );
    p.enable_skeleton(lower, rig).unwrap();
    let handle = p.props.iter().find(|p| p.id == lower).unwrap().handle;
    p.scene.bodies[handle].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
    let id = p.make_tree(bar(188), [180.0, 196.0], true).unwrap();
    p.uproot(id);
    let mut touching = false;
    for tick in 0..120 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
        p.scene.step();
        let other = p.props.iter().find(|p| p.id == lower).unwrap();
        touching = p.scene.bodies[other.handle].colliders().iter().any(|&h| {
            p.scene
                .narrow_phase
                .contact_pairs_with(h)
                .any(|pair| pair.total_impulse_magnitude() > 0.0)
        });
        if touching {
            break;
        }
    }
    assert!(
        touching,
        "fixture must have a tree-to-prop contact before shooting"
    );
    let mut shots_fired = 0;
    for shot in 0..12 {
        let Some(prop) = p.props.iter().find(|p| p.id == id) else {
            break;
        };
        let r = prop.raster.as_ref().unwrap();
        let Some((index, _)) = r
            .cells
            .iter()
            .enumerate()
            .filter(|(_, m)| matches!(**m, 8 | 15))
            .nth(shot * 7)
        else {
            break;
        };
        let target = p
            .wood_position(id, (index % r.width) as i32, (index / r.width) as i32)
            .unwrap();
        let chips = p.damage_wood(
            id,
            target[0],
            target[1],
            if shot % 2 == 0 { 2.2 } else { 7.0 },
        );
        assert!(!chips.is_empty());
        shots_fired += 1;
        // Gameplay destroys/replaces bodies before Rapier refreshes its narrow phase.
        p.step_skeletons([0.0; 2], 240 + shot as u64, 0.0, &[]);
        p.scene.step();
        let (bodies, pixels) = p.render_data([0.0; 2]);
        assert!(!bodies.is_empty() && !pixels.is_empty());
    }
    assert!(
        shots_fired >= 6,
        "must cover repeated destruction of the remaining tree"
    );
}

#[test]
fn full_sized_fallen_tree_rests_without_hopping_in_ambient_wind() {
    use rapier2d::prelude::*;
    for (seed, height) in [(137, 190), (4, 300)] {
        let mut p = Physics::new(20.0, 20.0);
        let id = p
            .make_tree(tree_raster(190, 270, height, seed), [190.0, 270.0], true)
            .unwrap();
        p.uproot(id);
        p.scene.insert_collider(
            ColliderBuilder::cuboid(600.0 / PX, 4.0 / PX)
                .translation(Vector::new(200.0 / PX, 278.0 / PX))
                .friction(0.85)
                .restitution(0.0),
            None,
        );
        let handle = p.props.iter().find(|p| p.id == id).unwrap().handle;
        let mut bounds = [f32::MAX, f32::MIN];
        let mut speed = 0.0_f32;
        for tick in 0..1200 {
            p.step_skeletons([-50.0, -80.0], tick, 8.0, &[]);
            p.scene.step();
            if tick >= 1080 {
                let b = &p.scene.bodies[handle];
                let y = b.translation().y * PX;
                bounds[0] = bounds[0].min(y);
                bounds[1] = bounds[1].max(y);
                speed = speed.max(b.linvel().length() * PX + b.angvel().abs() * 100.0);
            }
        }
        assert!(
            bounds[1] - bounds[0] < 0.1,
            "tree {seed} keeps hopping: {} px",
            bounds[1] - bounds[0]
        );
        assert!(
            speed < 0.5,
            "resting full-sized tree {seed} keeps moving: {speed} px/s"
        );
    }
}

#[test]
fn uprooting_does_not_turn_the_last_hit_into_a_permanent_shake() {
    use strata_native::{
        vegetation::{Forest, Root},
        world::World,
    };
    let mut world = World::new(137);
    world.chunks.insert((0, 2), world.terrain.generate(0, 2));
    let mut physics = Physics::new(20.0, 20.0);
    let r = branch_fixture();
    let local = [100.0 - r.origin[0] as f32, 270.0 - r.origin[1] as f32];
    let id = physics.make_tree(r, [100.0, 270.0], true).unwrap();
    let mut forest = Forest::new(137);
    forest.sites.clear();
    forest.roots.push(Root {
        id,
        x: 100.0,
        y: 270.0,
        local,
        shake: 0.1,
        base_angle: 0.0,
        branch_angles: [0.0; 6],
        branch_velocity: [0.0; 6],
    });
    for tick in 0..140 {
        forest.update(&world, &mut physics, [0.0; 2], tick, 8.0, &mut Vec::new());
    }
    assert!(!physics.props[0].passable);
    assert!(
        forest.roots[0].shake < 0.00001,
        "the falling tree retained an endless hit force"
    );
}

#[test]
fn fallen_branches_pass_the_player_but_trunks_block_in_both_orientations_and_after_cuts_and_save() {
    use rapier2d::prelude::*;
    for angle in [0.0, std::f32::consts::FRAC_PI_2] {
        let mut r = branch_fixture();
        r.trunk = (0..r.cells.len())
            .map(|i| u8::from((97..104).contains(&(r.origin[0] + (i % r.width) as i32))))
            .collect();
        let trunk = [
            100.5 - r.origin[0] as f32 - r.width as f32 * 0.5,
            220.5 - r.origin[1] as f32 - r.height as f32 * 0.5,
        ];
        let branch = [
            140.5 - r.origin[0] as f32 - r.width as f32 * 0.5,
            181.5 - r.origin[1] as f32 - r.height as f32 * 0.5,
        ];
        let mut p = Physics::new(0.0, 0.0);
        let id = p.make_tree(r, [100.0, 270.0], true).unwrap();
        p.uproot(id);
        let h = p.props[0].handle;
        p.scene.bodies[h].set_rotation(Rotation::new(angle), true);
        let pose = *p.scene.bodies[h].position();
        let solid = pose.transform_point(Vector::from(trunk) / PX) * PX;
        let through = pose.transform_point(Vector::from(branch) / PX) * PX;
        assert!(p.point_actor_solid(solid.x, solid.y));
        assert!(!p.point_solid(through.x, through.y));
        assert!(!p.point_actor_solid(through.x, through.y));
        let player_group =
            InteractionGroups::new(Group::GROUP_2, Group::ALL, InteractionTestMode::And);
        for &c in p.scene.bodies[h].colliders() {
            let c = &p.scene.colliders[c];
            assert_eq!(c.collision_groups().test(player_group), c.user_data != 1);
        }
        let saved = p.saved_props().into_iter().find(|p| p.id == id).unwrap();
        let mut restored = Physics::new(0.0, 0.0);
        restored.restore_prop(saved).unwrap();
        assert!(restored.point_actor_solid(solid.x, solid.y));
        assert!(!restored.point_actor_solid(through.x, through.y));
        p.damage_wood(id, through.x, through.y, 2.0);
        assert!(
            p.props
                .iter()
                .filter_map(|p| p.raster.as_ref())
                .all(|r| !r.trunk.is_empty())
        );
        for prop in &p.props {
            for &c in p.scene.bodies[prop.handle].colliders() {
                let c = &p.scene.colliders[c];
                assert_eq!(c.collision_groups().test(player_group), c.user_data != 1);
            }
        }
    }
}

#[test]
fn player_walks_through_fallen_branches_and_trunk_from_the_side() {
    use rapier2d::prelude::*;
    use strata_native::simulation::{Input, Simulation};
    for (start, passes) in [(125.0, true), (70.0, false)] {
        let mut s = Simulation::new(137);
        s.world.chunks.clear();
        for cy in 0..3 {
            for cx in 0..4 {
                s.world
                    .chunks
                    .insert((cx, cy), s.world.terrain.generate(cx, cy));
            }
        }
        for x in 0..512 {
            for y in 190..194 {
                s.world.set(x, y, 2);
            }
        }
        s.physics = Physics::new(start, 171.0);
        s.teleport(start, 171.0);
        s.camera = [0.0, 0.0];
        s.free_camera = false;
        s.weather.enabled = false;
        let id = s
            .physics
            .make_tree(branch_fixture(), [100.0, 270.0], true)
            .unwrap();
        s.physics.uproot(id);
        let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        // Immobilise the fallen fixture to isolate the player's collision filter.
        s.physics.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
        s.physics
            .props
            .iter_mut()
            .find(|p| p.id == id)
            .unwrap()
            .skeleton = None;
        for _ in 0..90 {
            s.step(
                &Input {
                    right: true,
                    ..Default::default()
                },
                [350.0, 175.0],
                1.0 / 60.0,
            );
        }
        if passes {
            assert!(
                s.player.x > 220.0,
                "branches blocked player at {}",
                s.player.x
            );
        } else {
            assert!(
                s.player.x > start + 70.0,
                "trunk blocked player at {}",
                s.player.x
            );
        }
    }
}

#[test]
fn bending_a_parent_carries_every_upper_node_without_a_fixed_pixel_limit() {
    use strata_native::skeleton::Bone;
    let r = Raster::from_full_voxels(
        &(0..280)
            .flat_map(|y| (0..100).map(move |x| Voxel { x, y, mat: 8 }))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut rig = Skeleton::default();
    rig.bones = vec![
        Bone {
            a: [0.0, 130.0],
            b: [0.0, 129.5],
            parent: usize::MAX,
            radius: 5.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
        Bone {
            a: [0.0, 130.0],
            b: [0.0, 50.0],
            parent: 0,
            radius: 4.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
        Bone {
            a: [0.0, 50.0],
            b: [0.0, -30.0],
            parent: 1,
            radius: 3.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
        Bone {
            a: [0.0, -30.0],
            b: [0.0, -120.0],
            parent: 2,
            radius: 1.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        },
    ];
    rig.bind(&r);
    for (joint, pivot) in [(1, [0.0, 130.0]), (2, [0.0, 50.0]), (3, [0.0, -30.0])] {
        for b in &mut rig.bones {
            b.angle = 0.0;
        }
        rig.bones[joint].angle = 0.18;
        rig.pose();
        for q in [[0.0, -120.0], [15.0, -110.0]] {
            let expected = [
                pivot[0] + (q[0] - pivot[0]) * 0.18f32.cos() - (q[1] - pivot[1]) * 0.18f32.sin(),
                pivot[1] + (q[0] - pivot[0]) * 0.18f32.sin() + (q[1] - pivot[1]) * 0.18f32.cos(),
            ];
            let actual = rig.bend(q);
            assert!(
                (actual[0] - expected[0]).hypot(actual[1] - expected[1])
                    < if q[0] == 0.0 { 0.03 } else { 0.12 },
                "joint{joint}: {actual:?} expected {expected:?}"
            );
            let rest = rig.unbend(actual);
            assert!((rest[0] - q[0]).hypot(rest[1] - q[1]) < 0.001);
        }
        if joint == 1 {
            assert!(
                rig.bend([0.0, -120.0])[0] > 40.0,
                "canopy was pinned by the old 18px cap"
            );
        } else {
            assert!(
                rig.bend([0.0, 110.0])[0].abs() < 0.001,
                "upper joint moved wood below it"
            );
        }
    }
}

#[test]
fn standing_trees_remain_passable_but_fallen_trunks_can_stack_after_save() {
    use rapier2d::prelude::*;
    let mut p = Physics::new(0.0, 0.0);
    let a = p.make_tree(branch_fixture(), [100.0, 270.0], true).unwrap();
    let mut r = branch_fixture();
    r.origin[0] += 50;
    let b = p.make_tree(r, [150.0, 270.0], false).unwrap();
    for id in [a, b] {
        p.uproot(id);
    }
    let mut restored = Physics::new(0.0, 0.0);
    for prop in p.saved_props() {
        restored.restore_prop(prop).unwrap();
    }
    let groups: Vec<_> = restored
        .props
        .iter()
        .map(|p| {
            let cols = restored.scene.bodies[p.handle].colliders();
            let trunk = cols
                .iter()
                .map(|h| &restored.scene.colliders[*h])
                .find(|c| c.user_data == 0)
                .unwrap();
            assert!(!trunk.is_sensor());
            for c in cols
                .iter()
                .map(|h| &restored.scene.colliders[*h])
                .filter(|c| c.user_data == 1)
            {
                assert!(c.is_sensor());
            }
            trunk.collision_groups()
        })
        .collect();
    assert!(
        groups[0].test(groups[1]),
        "fallen trunks must collide with one another"
    );
    assert_eq!(groups[0].memberships, Group::GROUP_3);
}
#[test]
fn strong_wind_keeps_large_tree_bend_moderate_and_impacts_still_move_branches() {
    let mut p = Physics::new(0.0, 0.0);
    let r = strata_native::vegetation::tree_raster(180, 320, 280, 137);
    let id = p.make_tree(r, [180.0, 320.0], false).unwrap();
    let rig = p
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .skeleton
        .as_ref()
        .unwrap();
    let samples: Vec<_> = rig.bones.iter().map(|b| b.b).collect();
    let mut calm = rig.clone();
    let mut gale = rig.clone();
    for _ in 0..240 {
        calm.step([0.0, 0.0], [0.0, 1200.0], &[], 0.0);
        gale.step([80.0, 0.0], [0.0, 1200.0], &[], 0.0);
    }
    let bend = samples
        .iter()
        .map(|&q| {
            let a = calm.bend(q);
            let b = gale.bend(q);
            (a[0] - b[0]).hypot(a[1] - b[1])
        })
        .fold(0.0, f32::max);
    eprintln!("280px tree in strong wind: maximum added bend {bend:.2}px");
    assert!(bend > 0.2 && bend < 22.4, "excessive wind bend {bend}px");
    let before = gale.grid.clone();
    gale.step([80.0, 0.0], [0.0, 1200.0], &[], 0.8);
    assert!(
        gale.grid
            .iter()
            .zip(before)
            .any(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 0.001)
    );
}

#[test]
fn horizontal_log_reaches_ground_while_lower_canopy_folds_without_supporting_it() {
    use rapier2d::prelude::*;
    let mut p = Physics::new(0.0, 0.0);
    p.scene.bodies[p.player].set_enabled(false);
    let mut raster = branch_fixture();
    raster.infer_trunk();
    let trunk_x = 100.5 - raster.origin[0] as f32 - raster.width as f32 * 0.5;
    let tip = [
        170.0 - raster.origin[0] as f32 - raster.width as f32 * 0.5,
        181.5 - raster.origin[1] as f32 - raster.height as f32 * 0.5,
    ];
    let id = p.make_tree(raster, [100.0, 270.0], true).unwrap();
    p.uproot(id);
    let h = p.props[0].handle;
    p.scene.bodies[h].set_rotation(Rotation::new(std::f32::consts::FRAC_PI_2), true);
    p.scene.bodies[h].set_translation(Vector::new(170.0, 230.0 - trunk_x) / PX, true);
    p.scene.bodies[h].set_angvel(0.0, true);
    p.scene.insert_collider(
        ColliderBuilder::cuboid(300.0 / PX, 12.0 / PX)
            .translation(Vector::new(180.0 / PX, 282.0 / PX))
            .friction(0.85)
            .restitution(0.0),
        None,
    );
    let original = p.scene.bodies[h]
        .position()
        .transform_point(Vector::from(tip) / PX)
        * PX;
    assert!(original.y > 280.0, "fixture needs a downward branch");
    for tick in 0..360 {
        p.step_skeletons([0.0; 2], tick, 18.0, &[]);
        p.scene.step();
    }
    let prop = &p.props[0];
    let body = &p.scene.bodies[h];
    let trunk_y = body
        .position()
        .transform_point(Vector::new(trunk_x, 0.0) / PX)
        .y
        * PX;
    assert!(
        trunk_y > 262.0 && trunk_y < 271.0,
        "trunk suspended at {trunk_y}"
    );
    let rig = prop.skeleton.as_ref().unwrap();
    let rest = body.position().transform_point(Vector::from(tip) / PX) * PX;
    let folded = body
        .position()
        .transform_point(Vector::from(rig.bend(tip)) / PX)
        * PX;
    eprintln!("lower branch: rest {rest:?}, folded {folded:?}; trunk {trunk_y}");
    assert!(
        rest.y - folded.y > 40.0,
        "branch did not fold: {rest:?} -> {folded:?}"
    );
    assert!(
        folded.y < 272.0,
        "lower canopy was not compressed near the ground"
    );
    assert!(body.linvel().length() * PX + body.angvel().abs() * 100.0 < 0.5);
    for y in (0..prop.raster.as_ref().unwrap().height).step_by(3) {
        for x in (0..prop.raster.as_ref().unwrap().width).step_by(3) {
            let q = [x as f32 - prop.size[0] * 0.5, y as f32 - prop.size[1] * 0.5];
            let back = rig.unbend(rig.bend(q));
            assert!(
                (back[0] - q[0]).hypot(back[1] - q[1]) < 0.04,
                "folded texels at {q:?}: {back:?}"
            );
        }
    }
    let grid = rig.grid.clone();
    let state = p.saved_props().into_iter().find(|q| q.id == id).unwrap();
    let mut restored = Physics::new(0.0, 0.0);
    restored.restore_prop(state).unwrap();
    assert_eq!(restored.props[0].skeleton.as_ref().unwrap().grid, grid);
}

#[test]
fn crates_and_stones_pass_attached_branches_without_moving_the_log() {
    use rapier2d::prelude::*;
    for kind in [BodyKind::Crate, BodyKind::Rock] {
        let mut p = Physics::new(0.0, 0.0);
        p.scene.gravity = Vector::ZERO;
        p.scene.bodies[p.player].set_enabled(false);
        let id = p.make_tree(branch_fixture(), [100.0, 270.0], true).unwrap();
        p.uproot(id);
        let tree = p.props[0].handle;
        p.scene.bodies[tree].set_angvel(0.0, true);
        let start = *p.scene.bodies[tree].position();
        let object = p.spawn(kind, 145.0, 145.0).unwrap();
        let h = p.props.iter().find(|p| p.id == object).unwrap().handle;
        p.scene.bodies[h].set_linvel(Vector::new(0.0, 90.0 / PX), true);
        for tick in 0..90 {
            p.step_skeletons([0.0; 2], tick, 0.0, &[]);
            p.scene.step();
        }
        assert!(p.scene.bodies[h].translation().y * PX > 245.0);
        assert!((p.scene.bodies[tree].translation() - start.translation).length() * PX < 0.01);
        assert!(p.scene.bodies[tree].linvel().length() < 0.001);
    }
}
