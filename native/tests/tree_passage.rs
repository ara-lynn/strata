use rapier2d::prelude::*;
use strata_native::{
    fracture::{Raster, Voxel},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
fn setup(x: f32, y: f32) -> (World, Physics, Player) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        for y in 190..194 {
            w.set(x, y, 2);
        }
    }
    let mut p = Physics::new(x, y);
    let vox: Vec<_> = (180..187)
        .flat_map(|y| (120..260).map(move |x| Voxel { x, y, mat: 8 }))
        .collect();
    let mut r = Raster::from_full_voxels(&vox).unwrap();
    r.trunk = vec![1; r.cells.len()];
    let id = p.spawn_raster(r).unwrap();
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
    (
        w,
        p,
        Player {
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        },
    )
}
fn step(w: &World, p: &mut Physics, a: &mut Player, tick: u64, direction: f32, jump: bool) {
    p.step(
        w,
        a,
        PhysicsStep {
            camera: [0.0; 2],
            direction,
            jump,
            free_camera: false,
            tick,
            dt: 1.0 / 60.0,
        },
    );
}
#[test]
fn player_crosses_wood_from_side_with_only_minor_drag() {
    let (w, mut p, mut a) = setup(90.0, 171.0);
    assert!(p.actor_tree_speed([160.0, 171.0], [4.0, 19.0]) < 1.0);
    assert!(!p.point_actor_barrier(140.0, 183.0));
    assert!(!p.actor_supported_at(140.0, 184.0, 184.6));
    for t in 0..180 {
        step(&w, &mut p, &mut a, t, 1.0, false);
        assert!(a.y > 169.5, "wood ejected player onto itself");
    }
    assert!(a.x > 275.0, "player stuck at {}", a.x);
}
#[test]
fn player_lands_on_and_walks_across_trunk_bridge() {
    let (w, mut p, mut a) = setup(155.0, 130.0);
    for t in 0..90 {
        step(&w, &mut p, &mut a, t, 0.0, false);
    }
    assert!(
        (159.0..162.0).contains(&a.y),
        "did not land on bridge: {}",
        a.y
    );
    assert!(a.grounded);
    assert_eq!(p.actor_tree_speed([a.x, a.y], [4.0, 19.0]), 1.0);
    for t in 90..150 {
        step(&w, &mut p, &mut a, t, 1.0, false);
    }
    assert!(
        a.x > 225.0 && a.y < 162.0,
        "bridge walk failed {} {}",
        a.x,
        a.y
    );
}
#[test]
fn boxes_still_collide_with_trunk_and_restore_keeps_actor_policy() {
    let (_w, mut p, _a) = setup(90.0, 171.0);
    let saved = p.saved_props();
    let old = p.props[0].handle;
    assert!(p.scene.bodies[old].colliders().iter().any(|&h| {
        p.scene.colliders[h]
            .active_hooks()
            .contains(ActiveHooks::MODIFY_SOLVER_CONTACTS)
    }));
    let box_id = p.spawn(BodyKind::Crate, 170.0, 140.0).unwrap();
    let h = p.props.iter().find(|p| p.id == box_id).unwrap().handle;
    for _ in 0..180 {
        p.scene.step_with_events(
            &strata_native::engine::one_way::OneWayContacts {
                actors: Group::GROUP_2,
                platforms: Group::GROUP_3,
                skin: 0.75 / PX,
                min_up_normal: 0.35,
                dt: 1.0 / 60.0,
            },
            &(),
        );
    }
    assert!(p.scene.bodies[h].translation().y * PX < 180.0);
    let mut restored = Physics::new(90.0, 171.0);
    restored.restore_prop(saved[0].clone()).unwrap();
    assert!(
        restored
            .props
            .iter()
            .any(|p| p.raster.as_ref().is_some_and(|r| !r.trunk.is_empty()))
    );
}

#[test]
fn ground_enemy_can_land_on_and_cross_the_same_bridge() {
    let (w, mut physics, mut player) = setup(350.0, 171.0);
    let mut enemies = strata_native::kikimora::Kikimoras::default();
    enemies.spawn([155.0, 120.0]).unwrap();
    for tick in 0..110 {
        enemies.before_physics(&w, &mut physics, Some(&player), [0.0; 2], tick, 1.0 / 60.0);
        step(&w, &mut physics, &mut player, tick, 0.0, false);
        enemies.after_physics(&w, &mut physics, Some(&player), [0.0; 2], tick);
    }
    let e = &enemies.entities[0];
    assert!(
        (e.position[0] - 155.0).abs() > 10.0,
        "enemy did not walk across bridge {:?}",
        e.position
    );
    assert!(
        e.position[1] + e.kind.height() < 181.0,
        "enemy fell through bridge {:?}",
        e.position
    );
}

#[test]
fn ground_enemy_crosses_inside_wood_without_jumping_onto_it() {
    let (w, mut physics, mut player) = setup(90.0, 171.0);
    let mut enemies = strata_native::kikimora::Kikimoras::default();
    enemies.spawn([220.0, 169.0]).unwrap();
    for tick in 0..110 {
        enemies.before_physics(&w, &mut physics, Some(&player), [0.0; 2], tick, 1.0 / 60.0);
        step(&w, &mut physics, &mut player, tick, 0.0, false);
        enemies.after_physics(&w, &mut physics, Some(&player), [0.0; 2], tick);
        assert!(
            enemies.entities[0].position[1] > 168.0,
            "enemy jumped/popped onto wood"
        );
    }
    assert!(
        (enemies.entities[0].position[0] - 220.0).abs() > 5.0,
        "enemy was blocked inside wood"
    );
}

#[test]
fn fast_falling_trunks_keep_solid_ground_contacts() {
    for angle in [0.0, 0.45, -0.45] {
        let (w, mut p, mut a) = setup(40.0, 171.0);
        let h = p.props[0].handle;
        p.scene.bodies[h].set_body_type(RigidBodyType::Dynamic, true);
        p.scene.bodies[h].set_translation(Vector::new(190.0 / PX, 80.0 / PX), true);
        p.scene.bodies[h].set_rotation(Rotation::new(angle), true);
        p.scene.bodies[h].set_linvel(Vector::new(0.0, 700.0 / PX), true);
        for tick in 0..240 {
            step(&w, &mut p, &mut a, tick, 0.0, false);
        }
        let max_y = p.scene.bodies[h]
            .colliders()
            .iter()
            .filter_map(|&c| {
                let c = &p.scene.colliders[c];
                (!c.is_sensor()).then(|| c.compute_aabb().maxs.y * PX)
            })
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y <= 191.0,
            "trunk penetrated floor angle={angle} bottom={max_y}"
        );
    }
}

#[test]
fn natural_tree_non_actor_contacts_match_the_legacy_solver() {
    fn scene(seed: u32) -> Physics {
        let mut p = Physics::new(-100.0, -100.0);
        p.scene.bodies[p.player].set_enabled(false);
        p.scene.insert_collider(
            ColliderBuilder::cuboid(400.0 / PX, 12.0 / PX)
                .translation(Vector::new(180.0 / PX, 252.0 / PX)),
            None,
        );
        let r = strata_native::vegetation::tree_raster(160, 160, 100, seed);
        let id = p.make_tree(r, [160.0, 160.0], false).unwrap();
        p.uproot(id);
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        p.scene.bodies[h].set_rotation(Rotation::new(0.7), true);
        p.spawn(BodyKind::Rock, 210.0, 220.0).unwrap();
        p.spawn(BodyKind::Crate, 110.0, 220.0).unwrap();
        p
    }
    for seed in [42, 17] {
        let mut legacy = scene(seed);
        let mut current = scene(seed);
        for _ in 0..240 {
            legacy.scene.step();
            current.scene.step_with_events(
                &strata_native::engine::one_way::OneWayContacts {
                    actors: Group::GROUP_2,
                    platforms: Group::GROUP_3,
                    skin: 0.75 / PX,
                    min_up_normal: 0.35,
                    dt: 1.0 / 60.0,
                },
                &(),
            );
            for (a, b) in legacy.props.iter().zip(&current.props) {
                let a = &legacy.scene.bodies[a.handle];
                let b = &current.scene.bodies[b.handle];
                assert_eq!(
                    a.position(),
                    b.position(),
                    "ordinary tree/ground/rock/crate pose changed"
                );
                assert_eq!(a.linvel(), b.linvel());
                assert_eq!(a.angvel(), b.angvel());
            }
        }
    }
}

#[test]
fn player_keeps_trunk_support_while_reversing_on_slopes() {
    for angle in [0.0, 0.12, -0.12, 0.3, -0.3] {
        let (w, mut p, mut a) = setup(190.0, 120.0);
        let h = p.props[0].handle;
        p.scene.bodies[h].set_rotation(Rotation::new(angle), true);
        for t in 0..90 {
            step(&w, &mut p, &mut a, t, 0.0, false);
        }
        for t in 90..690 {
            let direction = if (t - 90) / 20 % 2 == 0 { 1.0 } else { -1.0 };
            step(&w, &mut p, &mut a, t, direction, false);
            let top = 183.5 + angle.tan() * (a.x - 190.0) - 3.5 / angle.cos();
            assert!(
                a.y + 19.0 <= top + 1.5,
                "lost trunk support angle={angle} tick={t} dir={direction} player=({}, {}) feet={} top={top}",
                a.x,
                a.y,
                a.y + 19.0
            );
        }
    }
}

#[test]
fn player_reverses_across_pixel_trunk_collider_seams_and_can_still_jump() {
    let (w, mut p, mut a) = setup(190.0, 120.0);
    let id = p.props[0].id;
    let cuts: Vec<_> = (0..140)
        .filter(|x| x / 6 % 2 == 0)
        .flat_map(|x| (0..2).map(move |y| (x, y)))
        .collect();
    p.cut_wood(id, &cuts);
    for t in 0..90 {
        step(&w, &mut p, &mut a, t, 0.0, false);
    }
    let mut jumped = false;
    for t in 90..690 {
        let direction = match (t - 90) / 15 % 4 {
            0 => 1.0,
            2 => -1.0,
            _ => 0.0,
        };
        step(&w, &mut p, &mut a, t, direction, t == 390);
        jumped |= t > 390 && a.y < 150.0;
        assert!(
            a.y + 19.0 < 184.5,
            "fell through pixel trunk at tick {t}: {} {}",
            a.x,
            a.y
        );
    }
    assert!(jumped, "bridge contact prevented jump");
    assert!((a.y + 19.0 - 181.0).abs() < 3.0, "did not return to bridge");
}

#[test]
fn player_keeps_support_across_rotated_pixel_contacts_for_a_long_walk() {
    for angle in [0.3_f32, -0.3, 0.6, -0.6, 0.8, -0.8] {
        let (w, mut p, mut a) = setup(190.0, 70.0);
        let id = p.props[0].id;
        let cuts: Vec<_> = (0..140)
            .filter(|x| x / 6 % 2 == 0)
            .flat_map(|x| (0..2).map(move |y| (x, y)))
            .collect();
        p.cut_wood(id, &cuts);
        let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
        p.scene.bodies[h].set_translation(Vector::new(190.0 / PX, 140.0 / PX), true);
        p.scene.bodies[h].set_rotation(Rotation::new(angle), true);
        for t in 0..90 {
            step(&w, &mut p, &mut a, t, 0.0, false);
        }
        let mut direction = 1.0;
        for t in 90..3690 {
            if a.x > 212.0 {
                direction = -1.0;
            }
            if a.x < 172.0 {
                direction = 1.0;
            }
            step(&w, &mut p, &mut a, t, direction, false);
            let top = 140.0 + angle.tan() * (a.x - 190.0) - 3.5 / angle.cos();
            assert!(
                a.y + 19.0 <= top + 8.0,
                "lost segmented support angle={angle} tick={t} x={} feet={} top={top}",
                a.x,
                a.y + 19.0
            );
        }
    }
}

#[test]
fn long_walk_on_generated_fallen_trunks_keeps_upper_support() {
    use strata_native::vegetation::{TreeShape, tree_raster_variant};
    for (seed, shape) in [
        (42, TreeShape::Straight),
        (17, TreeShape::Bent),
        (137, TreeShape::Forked),
    ] {
        let (w, mut p, mut a) = setup(30.0, 40.0);
        p.delete_prop(p.props[0].id);
        let r = tree_raster_variant(160, 239, 160, seed, shape, false);
        let id = p.make_tree(r, [160.0, 239.0], false).unwrap();
        p.uproot(id);
        let prop = p.props.iter_mut().find(|q| q.id == id).unwrap();
        let h = prop.handle;
        // Preserve generated trunk geometry, isolate it from falling/branch
        // motion so loss of actor support cannot be explained by a moving log.
        prop.skeleton = None;
        p.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
        p.scene.bodies[h].set_translation(Vector::new(200.0 / PX, 125.0 / PX), true);
        p.scene.bodies[h].set_rotation(Rotation::new(std::f32::consts::FRAC_PI_2), true);
        let tops: Vec<_> = (0..400)
            .map(|x| {
                (5..180)
                    .find(|&y| p.point_actor_solid(x as f32 + 0.5, y as f32 + 0.5))
                    .map(|y| y as f32)
            })
            .collect();
        let mut runs = Vec::new();
        let mut start = 0;
        for x in 0..=400 {
            if x == 400 || tops[x].is_none() {
                if x > start {
                    runs.push((start, x));
                }
                start = x + 1;
            }
        }
        let (lo, hi) = runs.into_iter().max_by_key(|(a, b)| b - a).unwrap();
        assert!(hi - lo > 40, "generated trunk has no testable span");
        let centre = (lo + hi) as f32 * 0.5;
        a.x = centre;
        a.y = tops[centre as usize].unwrap() - 55.0;
        p.scene.bodies[p.player].set_translation(Vector::new(a.x / PX, (a.y + 9.5) / PX), true);
        for t in 0..90 {
            step(&w, &mut p, &mut a, t, 0.0, false);
        }
        let mut direction = 1.0;
        for t in 90..3690 {
            if a.x > centre + 12.0 {
                direction = -1.0;
            }
            if a.x < centre - 12.0 {
                direction = 1.0;
            }
            step(&w, &mut p, &mut a, t, direction, false);
            let x = a.x.floor() as usize;
            let upper = tops[x.saturating_sub(3)..=(x + 3).min(399)]
                .iter()
                .filter_map(|v| *v)
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                a.y + 19.0 <= upper + 2.0,
                "generated trunk lost support seed={seed} tick={t} x={} feet={} top={upper}",
                a.x,
                a.y + 19.0
            );
        }
    }
}
