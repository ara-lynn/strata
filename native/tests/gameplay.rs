mod common;
use strata_native::{
    fire::Fuel,
    physics::{BodyKind, Physics},
    simulation::{Input, Simulation},
    vegetation::{Forest, tree_raster},
    weapons::Weapon,
};
fn arena() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    s.physics = Physics::new(40.0, 100.0);
    s.teleport(40.0, 100.0);
    s.free_camera = true;
    s.camera = [0.0, 0.0];
    s
}
#[test]
fn forest_sites_are_irregular_unique_and_canopies_have_padding() {
    let f = Forest::new(137);
    let gaps: std::collections::HashSet<_> = f.sites.windows(2).map(|s| s[1].x - s[0].x).collect();
    assert!(gaps.len() > 20);
    for seed in 0..12 {
        let r = tree_raster(160, 280, 180, seed);
        assert!(r.cells[..r.width * 2].iter().all(|&m| m == 0));
        assert!(
            r.cells
                .chunks(r.width)
                .all(|row| row[..2] == [0, 0] && row[r.width - 2..] == [0, 0])
        );
        assert!(r.count() > 1000);
    }
}
#[test]
fn cutting_a_tree_preserves_wood_and_releases_a_physical_crown() {
    let mut s = arena();
    let r = tree_raster(160, 280, 180, 42);
    let count = r.count();
    let id = s.physics.make_tree(r, [160.0, 280.0], false).unwrap();
    assert!(!s.physics.point_solid(160.0, 265.0));
    let removed = s.physics.damage_wood(id, 160.0, 268.0, 8.0);
    assert!(!removed.is_empty());
    assert_eq!(
        s.physics.mineral_units()
            + removed.len()
            + s.physics
                .released_pixels
                .iter()
                .filter(|p| p.mat != 14)
                .count(),
        count
    );
    assert!(
        s.physics
            .props
            .iter()
            .any(|p| !p.passable && p.raster.as_ref().is_some_and(|r| r.count() > 100))
    );
    for p in &s.physics.props {
        if !p.passable {
            assert!(!s.physics.scene.bodies[p.handle].is_fixed());
        }
    }
}
#[test]
fn foliage_does_not_become_a_collision_shape() {
    let mut s = arena();
    let r = tree_raster(160, 280, 180, 42);
    let leaf = r.voxels().into_iter().find(|p| p.mat == 14).unwrap();
    let id = s.physics.make_tree(r, [160.0, 280.0], false).unwrap();
    let p = s.physics.props.iter_mut().find(|p| p.id == id).unwrap();
    p.passable = false;
    assert!(
        !s.physics
            .point_solid(leaf.x as f32 + 0.5, leaf.y as f32 + 0.5)
    );
}
#[test]
fn launcher_aims_down_and_remote_dynamite_waits_for_command() {
    let mut s = arena();
    s.weapon = Weapon::Launcher;
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [80.0, 180.0],
        1.0 / 60.0,
    );
    assert!(s.shots[0].vy > 0.0);
    assert!(s.shots[0].vx > 0.0);
    s.weapon = Weapon::Dynamite;
    for _ in 0..50 {
        s.step(&Input::default(), [80.0, 140.0], 1.0 / 60.0);
    }
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [80.0, 140.0],
        1.0 / 60.0,
    );
    assert_eq!(s.charges.len(), 1);
    for _ in 0..120 {
        s.step(&Input::default(), [80.0, 140.0], 1.0 / 60.0);
    }
    assert_eq!(s.charges.len(), 1);
    s.step(
        &Input {
            detonate: true,
            ..Default::default()
        },
        [80.0, 140.0],
        1.0 / 60.0,
    );
    assert!(s.charges.is_empty());
}
#[test]
fn shovel_does_not_mine_rock_but_pickaxe_does() {
    let mut s = arena();
    for y in 100..120 {
        for x in 52..60 {
            s.world.set(x, y, 2);
        }
    }
    s.weapon = Weapon::Shovel;
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [60.0, 109.0],
        1.0 / 60.0,
    );
    assert!(s.grains.is_empty());
    for _ in 0..20 {
        s.step(&Input::default(), [60.0, 109.0], 1.0 / 60.0);
    }
    s.weapon = Weapon::Pickaxe;
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [60.0, 109.0],
        1.0 / 60.0,
    );
    assert!(!s.grains.is_empty());
}
#[test]
fn a_burning_crate_consumes_slowly_and_does_not_make_a_mountain_of_ash() {
    let mut s = arena();
    // Isolate fuel consumption from the rain-quenching behavior.
    s.weather.enabled = false;
    let id = s.physics.spawn(BodyKind::Crate, 120.0, 120.0).unwrap();
    let handle = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[handle].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
    s.fire.ignite(Fuel::Body(id, 0, 0));
    for _ in 0..120 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    assert_eq!(s.fire.burned_units, 0);
    for _ in 0..300 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    assert!(s.fire.burned_units > 0);
    assert!(s.fire.ash_units <= s.fire.burned_units / 24);
}
#[test]
fn background_bullets_only_target_the_selected_tree() {
    let mut s = arena();
    let id = s
        .physics
        .make_tree(tree_raster(110, 230, 145, 42), [110.0, 230.0], false)
        .unwrap();
    let before = s.physics.mineral_units();
    s.weapon = Weapon::MachineGun;
    s.teleport(40.0, 210.0);
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [300.0, 218.0],
        1.0 / 60.0,
    );
    for _ in 0..50 {
        s.step(&Input::default(), [300.0, 218.0], 1.0 / 60.0);
    }
    assert_eq!(s.physics.mineral_units(), before);
    assert!(s.physics.props.iter().any(|p| p.id == id));
}
#[test]
fn removing_ground_under_a_tree_releases_the_whole_trunk() {
    let mut s = common::legacy_scene();
    for y in 6..12 {
        for x in 0..5 {
            s.world
                .chunks
                .entry((x, y))
                .or_insert_with(|| s.world.terrain.generate(x, y));
        }
    }
    s.step(&Input::default(), [200.0, 1100.0], 1.0 / 60.0);
    let root = s.forest.roots[0].clone();
    let h = s
        .physics
        .props
        .iter()
        .find(|p| p.id == root.id)
        .unwrap()
        .handle;
    let before = s.physics.scene.bodies[h].translation().y;
    for y in root.y as i32..root.y as i32 + 10 {
        for x in root.x as i32 - 16..root.x as i32 + 17 {
            s.world.set(x, y, 0);
        }
    }
    for _ in 0..50 {
        s.step(&Input::default(), [200.0, 1100.0], 1.0 / 60.0);
    }
    assert!(s.physics.scene.bodies[h].is_dynamic());
    assert!(s.physics.scene.bodies[h].translation().y > before + 0.1);
    assert!(
        !s.physics
            .props
            .iter()
            .find(|p| p.id == root.id)
            .unwrap()
            .passable
    );
}

#[test]
fn shovel_throws_vertical_excavation_far_behind_without_losing_soil() {
    let mut s = arena();
    s.teleport(200.0, 100.0);
    s.weather.enabled = false;
    for y in 125..136 {
        for x in 196..205 {
            s.world.set(x, y, 5);
        }
    }
    for x in 0..512 {
        s.world.set(x, 155, 2);
    }
    s.weapon = Weapon::Shovel;
    let total = |s: &Simulation| -> usize {
        s.world
            .chunks
            .values()
            .map(|c| c.cells.iter().filter(|&&m| m == 5).count())
            .sum::<usize>()
            + s.grains.iter().filter(|g| g.mat == 5).count()
    };
    let before = total(&s);
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [200.0, 150.0],
        1.0 / 60.0,
    );
    assert!(
        s.grains
            .iter()
            .any(|g| g.mat == 5 && g.vx < -110.0 && g.vy < -140.0)
    );
    assert_eq!(total(&s), before);
    for _ in 0..24 {
        s.step(&Input::default(), [200.0, 150.0], 1.0 / 60.0);
    }
    assert!(
        s.grains
            .iter()
            .filter(|g| g.mat == 5 && g.x < 165.0)
            .count()
            > 10
    );
    assert_eq!(total(&s), before);
}
#[test]
fn shovel_does_not_teleport_dirt_through_a_wall_behind_the_player() {
    let mut s = arena();
    s.teleport(200.0, 100.0);
    s.weather.enabled = false;
    for y in 80..150 {
        s.world.set(195, y, 2);
    }
    for y in 103..115 {
        for x in 213..220 {
            s.world.set(x, y, 5);
        }
    }
    s.weapon = Weapon::Shovel;
    s.step(
        &Input {
            fire: true,
            ..Default::default()
        },
        [230.0, 108.0],
        1.0 / 60.0,
    );
    assert!(!s.grains.is_empty());
    assert!(s.grains.iter().filter(|g| g.mat == 5).all(|g| g.x > 195.0));
}
#[test]
fn carrying_uses_g_and_player_position_while_ignoring_mouse_aim() {
    let mut s = arena();
    s.weapon = Weapon::Launcher;
    let id = s.physics.spawn(BodyKind::Crate, 58.0, 110.0).unwrap();
    s.step(
        &Input {
            grab: true,
            fire: true,
            ..Default::default()
        },
        [350.0, 250.0],
        1.0 / 60.0,
    );
    assert!(s.shots.is_empty());
    assert_eq!(s.physics.grab_info().unwrap().0, id);
    for i in 0..120 {
        s.step(
            &Input {
                fire: true,
                ..Default::default()
            },
            if i % 2 == 0 {
                [0.0, 0.0]
            } else {
                [390.0, 280.0]
            },
            1.0 / 60.0,
        );
    }
    assert!(s.shots.is_empty());
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    let q = s.physics.scene.bodies[h].translation() * strata_native::physics::PX;
    assert!(
        (q.x - s.player.x).abs() < 3.0 && q.y + 8.0 < s.player.y - 2.0,
        "{q:?}"
    );
    s.step(
        &Input {
            grab: true,
            ..Default::default()
        },
        [0.0, 0.0],
        1.0 / 60.0,
    );
    assert!(s.physics.grab_info().is_none());
}

#[test]
fn carrying_lifts_beside_the_solid_player_and_follows_walking_and_jumping() {
    let mut s = arena();
    s.free_camera = false;
    s.teleport(100.0, 136.0);
    s.weather.enabled = false;
    for y in 155..159 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    let id = s.physics.spawn(BodyKind::Crate, 118.0, 147.0).unwrap();
    s.step(
        &Input {
            grab: true,
            ..Default::default()
        },
        [390.0, 0.0],
        1.0 / 60.0,
    );
    for _ in 0..90 {
        s.step(&Input::default(), [0.0, 280.0], 1.0 / 60.0);
    }
    assert_eq!(s.physics.grab_info().unwrap().0, id);
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    let q = s.physics.scene.bodies[h].translation() * strata_native::physics::PX;
    assert!(
        (q.x - s.player.x).abs() < 3.0 && q.y + 8.0 < s.player.y - 2.0,
        "lift blocked by player: {q:?}"
    );
    for i in 0..90 {
        s.step(
            &Input {
                right: true,
                jump: i == 0,
                ..Default::default()
            },
            [0.0, 280.0],
            1.0 / 60.0,
        );
    }
    let q = s.physics.scene.bodies[h].translation() * strata_native::physics::PX;
    assert!(s.player.x > 180.0);
    assert!(
        (q.x - s.player.x).abs() < 6.0 && q.y + 8.0 < s.player.y,
        "carry lost on walk/jump: {q:?}"
    );
}

#[test]
fn picking_up_the_box_underfoot_does_not_launch_the_player() {
    let mut s = arena();
    s.free_camera = false;
    s.teleport(100.0, 119.0);
    s.weather.enabled = false;
    for y in 155..159 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    s.physics.spawn(BodyKind::Crate, 100.0, 147.0).unwrap();
    s.step(
        &Input {
            grab: true,
            ..Default::default()
        },
        [0.0, 0.0],
        1.0 / 60.0,
    );
    for _ in 0..120 {
        s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
    }
    assert!(s.physics.grab_info().is_some());
    assert!(
        (s.player.y - 136.0).abs() < 2.0,
        "self-lifting player: {}",
        s.player.y
    );
}
