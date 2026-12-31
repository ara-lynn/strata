use strata_native::{
    fracture::components,
    outcrops::{RockForm, RockPlane, release_unsupported, rock_raster},
    physics::{BodyKind, Physics},
    simulation::Simulation,
};
#[test]
fn seeded_art_has_facets_moss_connected_mass_and_climbable_shoulders() {
    let r = rock_raster([100, 200], 120, 100, 137, RockForm::Cliff);
    let same = rock_raster([100, 200], 120, 100, 137, RockForm::Cliff);
    assert_eq!(r.cells, same.cells);
    assert_eq!(r.colors, same.colors);
    assert_ne!(
        r.colors,
        rock_raster([100, 200], 120, 100, 138, RockForm::Cliff).colors
    );
    assert_eq!(components(r.voxels()).len(), 1);
    assert!(r.count() > 4000);
    let tones = r
        .colors
        .iter()
        .copied()
        .filter(|c| *c != 0)
        .collect::<std::collections::HashSet<_>>();
    assert!(tones.len() >= 7, "missing stone facets or moss");
    let tops: Vec<_> = (0..r.width)
        .filter_map(|x| (0..r.height).find(|y| r.cells[y * r.width + x] != 0))
        .collect();
    assert!(tops.iter().max().unwrap() - tops.iter().min().unwrap() > 40);
}
#[test]
fn planes_have_correct_depth_collisions_and_survive_save() {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    for (i, plane) in [
        RockPlane::Background,
        RockPlane::Actor,
        RockPlane::Foreground,
    ]
    .into_iter()
    .enumerate()
    {
        let x = 80 + i as i32 * 90;
        let id = s
            .physics
            .make_outcrop(
                rock_raster([x, 150], 60, 50, 137, RockForm::Boulder),
                plane,
                true,
            )
            .unwrap();
        assert_eq!(
            s.physics.point_actor_solid(x as f32, 140.0),
            plane == RockPlane::Actor
        );
        assert_eq!(
            s.physics.background_target(x as f32, 140.0) == Some(id),
            plane != RockPlane::Actor
        );
        let prop = s.physics.props.iter().find(|p| p.id == id).unwrap();
        assert!(
            s.physics.scene.bodies[prop.handle]
                .colliders()
                .iter()
                .all(|c| s.physics.scene.colliders[*c].is_sensor() == (plane != RockPlane::Actor))
        );
    }
    let (draw, _) = s.physics.render_data([0.0, 0.0]);
    assert_eq!(
        draw.iter().map(|b| b.texture[3] as i32).collect::<Vec<_>>(),
        vec![-1, 0, 1]
    );
    let restored = strata_native::save::Snapshot::capture(&s)
        .unwrap()
        .restore()
        .unwrap();
    for (a, b) in s.physics.props.iter().zip(&restored.physics.props) {
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.passable, b.passable);
        assert_eq!(a.foreground, b.foreground);
        assert_eq!(
            a.raster.as_ref().unwrap().colors,
            b.raster.as_ref().unwrap().colors
        );
    }
}
#[test]
fn local_cuts_keep_foundation_and_release_detached_colored_chunks_without_mass_loss() {
    let mut p = Physics::new(10.0, 10.0);
    let r = rock_raster([100, 150], 100, 100, 137, RockForm::Cliff);
    let mass = r.count();
    let palette = r
        .colors
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    let id = p.make_outcrop(r, RockPlane::Background, true).unwrap();
    let mut released = 0;
    for x in (45..=155).step_by(3) {
        released += p.damage_outcrop(id, x as f32, 103.0, 3.5).len();
    }
    assert_eq!(p.mineral_units() + released, mass);
    assert!(
        p.props
            .iter()
            .any(|p| p.kind == BodyKind::Outcrop && p.passable)
    );
    assert!(
        p.props
            .iter()
            .any(|p| p.kind == BodyKind::StoneFragment && !p.passable)
    );
    for prop in &p.props {
        let r = prop.raster.as_ref().unwrap();
        assert!(r.colors.iter().all(|c| palette.contains(c)));
        if prop.kind == BodyKind::StoneFragment {
            assert!(p.scene.bodies[prop.handle].is_dynamic());
        }
    }
}
#[test]
fn digging_the_footprint_releases_a_supported_outcrop() {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(10.0, 10.0);
    for cy in 0..2 {
        for cx in 0..2 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let r = rock_raster([100, 100], 60, 40, 137, RockForm::Boulder);
    let id = s.physics.make_outcrop(r, RockPlane::Actor, true).unwrap();
    for x in 70..130 {
        s.world.set(x, 100, 2);
    }
    release_unsupported(&s.world, &mut s.physics, [0.0, 0.0]);
    let handle = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    assert!(s.physics.scene.bodies[handle].is_fixed());
    for x in 70..130 {
        s.world.set(x, 100, 0);
    }
    release_unsupported(&s.world, &mut s.physics, [0.0, 0.0]);
    assert!(s.physics.scene.bodies[handle].is_dynamic());
}

#[test]
fn player_can_reach_the_top_using_normal_movement_and_jumps() {
    use strata_native::{physics::PhysicsStep, simulation::Player};
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 200..204 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    let mut physics = Physics::new(70.0, 181.0);
    physics
        .make_outcrop(
            rock_raster([180, 202], 150, 100, 137, RockForm::Cliff),
            RockPlane::Actor,
            true,
        )
        .unwrap();
    let mut actor = Player {
        x: 70.0,
        y: 181.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    for tick in 0..480 {
        let moving = actor.x < 178.0;
        physics.step(
            &s.world,
            &mut actor,
            PhysicsStep {
                camera: [0.0, 0.0],
                direction: if moving { 1.0 } else { 0.0 },
                jump: moving,
                free_camera: false,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    assert!(
        actor.x > 170.0 && actor.y < 100.0 && actor.grounded,
        "could not climb rock: {},{} grounded={}",
        actor.x,
        actor.y,
        actor.grounded
    );
}

#[test]
fn seeds_change_geometry_not_just_surface_noise() {
    let mut silhouettes = std::collections::HashSet::new();
    for seed in 100..120 {
        let r = rock_raster([0, 100], 90, 70, seed, RockForm::Boulder);
        assert_eq!(
            components(r.voxels()).len(),
            1,
            "disconnected boulder seed {seed}"
        );
        silhouettes.insert(r.cells);
    }
    assert!(silhouettes.len() >= 18, "too few distinct rock silhouettes");
}

#[test]
fn first_blast_detaches_chunks_and_a_later_hit_turns_them_into_gravel() {
    use strata_native::physics::PX;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(10.0, 10.0);
    s.world.chunks.clear();
    s.grains.clear();
    let r = rock_raster([100, 150], 100, 100, 137, RockForm::Cliff);
    let mass = r.count();
    s.physics.make_outcrop(r, RockPlane::Actor, true).unwrap();
    s.blast(88.0, 108.0, 16.0);
    assert!(
        s.grains.is_empty(),
        "first explosion pulverised intact stone"
    );
    assert!(s.physics.released_pixels.is_empty());
    assert_eq!(s.physics.mineral_units(), mass);
    let piece = s
        .physics
        .props
        .iter()
        .filter(|p| p.kind == BodyKind::StoneFragment)
        .min_by_key(|p| p.raster.as_ref().unwrap().count())
        .unwrap();
    assert!(piece.fracture_cooldown > 0.0);
    let id = piece.id;
    let count = piece.raster.as_ref().unwrap().count();
    let position = s.physics.scene.bodies[piece.handle].translation() * PX;
    let preserved = strata_native::save::Snapshot::capture(&s)
        .unwrap()
        .restore()
        .unwrap();
    assert!(
        preserved
            .physics
            .saved_props()
            .iter()
            .any(|p| p.id == id && p.kind == BodyKind::StoneFragment && p.fracture_cooldown > 0.0)
    );
    let gravel = s
        .physics
        .crack_rocks(position.x, position.y, 20.0, usize::MAX);
    assert!(
        gravel.is_empty(),
        "fresh pieces were destroyed by the same event"
    );
    assert_eq!(s.physics.mineral_units(), mass);
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .fracture_cooldown = 0.0;
    let gravel = s.physics.damage_outcrop(id, position.x, position.y, 100.0);
    assert_eq!(gravel.len(), count);
    assert!(gravel.iter().all(|p| p.mat == 4));
    assert_eq!(s.physics.mineral_units() + gravel.len(), mass);
}

#[test]
fn natural_rocks_share_a_stony_gravel_patch_and_do_not_regrow_after_digging() {
    use std::collections::HashSet;
    use strata_native::outcrops::populate;
    let mut s = Simulation::new(137);
    // Preserve the original flat-ground patch fixture separately from v6 mountains.
    s.world.terrain = strata_native::terrain::Terrain::with_version(137, 5).unwrap();
    for cy in 8..12 {
        for cx in 10..21 {
            s.world
                .chunks
                .insert((cx, cy), s.world.terrain.generate(cx, cy));
        }
    }
    let rock_count = |s: &Simulation| {
        s.world
            .chunks
            .values()
            .flat_map(|c| &c.cells)
            .filter(|&&m| m == 2)
            .count()
    };
    let before = rock_count(&s);
    let mut visited = HashSet::new();
    populate(&mut s.world, &mut s.physics, [1536.0, 1024.0], &mut visited);
    assert!(
        rock_count(&s) > before + 300,
        "no underlying rocky material"
    );
    assert!(
        s.physics
            .props
            .iter()
            .filter(|p| p.kind == BodyKind::Outcrop)
            .count()
            > 3,
        "missing mixed boulder sizes"
    );
    let main = s
        .physics
        .props
        .iter()
        .filter(|p| p.kind == BodyKind::Outcrop)
        .max_by_key(|p| p.raster.as_ref().unwrap().width)
        .unwrap();
    let r = main.raster.as_ref().unwrap();
    let lowest = (r.origin[0]..=r.origin[0] + r.width as i32)
        .map(|x| s.world.terrain.surface(x))
        .max()
        .unwrap();
    assert_eq!(
        r.origin[1] + r.height as i32,
        lowest + 4,
        "rock was not embedded at the lowest surface point"
    );
    let digging_x = r.origin[0] + r.width as i32 / 2;
    let gravel = (r.origin[0] - 60..r.origin[0] + r.width as i32 + 60)
        .filter(|x| s.world.get(*x, s.world.terrain.surface(*x)) == Some(4))
        .count();
    assert!(gravel > 5, "missing surface gravel");
    let y = s.world.terrain.surface(digging_x);
    s.world.set(digging_x, y, 0);
    let bodies = s.physics.props.len();
    populate(&mut s.world, &mut s.physics, [1536.0, 1024.0], &mut visited);
    assert_eq!(s.physics.props.len(), bodies);
    assert_eq!(s.world.get(digging_x, y), Some(0));
    let mut restored = strata_native::save::Snapshot::capture(&s)
        .unwrap()
        .restore()
        .unwrap();
    for (key, chunk) in &s.world.chunks {
        if chunk.modified {
            restored.world.bootstrap(key.0 * 128 + 64, key.1 * 128 + 64);
            // v5 migrates its pristine baseline; edits to the rocky patch must survive.
            let baseline = s.world.terrain.generate(key.0, key.1);
            for (i, &material) in chunk.cells.iter().enumerate() {
                if material != baseline.cells[i] {
                    assert_eq!(material, restored.world.chunks[key].cells[i]);
                }
            }
        }
    }
}
#[test]
fn anchored_cliffs_have_no_buoyancy_work_but_detached_stone_still_has_mass() {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(10.0, 10.0);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let id = s
        .physics
        .make_outcrop(
            rock_raster([180, 220], 180, 190, 137, RockForm::Cliff),
            RockPlane::Actor,
            true,
        )
        .unwrap();
    let draw = s.physics.instances([0.0; 2]);
    let fixed = draw.iter().find(|b| b.meta[0] == id as f32).unwrap();
    assert_eq!(fixed.motion[3], 0.0);
    assert_eq!(fixed.meta[3], 0.0, "fixed cliffs must still block water");
    release_unsupported(&s.world, &mut s.physics, [0.0; 2]);
    let draw = s.physics.instances([0.0; 2]);
    let loose = draw.iter().find(|b| b.meta[0] == id as f32).unwrap();
    assert!(loose.motion[3] > 0.0);
    assert_eq!(loose.shape[3], BodyKind::StoneFragment.code());
}
#[test]
fn attached_foreground_is_dimmed_and_fallen_trees_move_to_the_actor_plane() {
    let mut p = Physics::new(0.0, 0.0);
    let rock = p
        .make_outcrop(
            rock_raster([200, 250], 90, 80, 137, RockForm::Boulder),
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let tree = p
        .make_tree(
            strata_native::vegetation::tree_raster(100, 250, 160, 137),
            [100.0, 250.0],
            true,
        )
        .unwrap();
    p.uproot(tree);
    p.configure_behavior(rock, false, true);
    for (id, plane, brightness) in [(rock, 1.0, 0.44), (tree, 0.0, 1.0)] {
        let b = p
            .instances([0.0; 2])
            .into_iter()
            .find(|b| b.meta[0] == id as f32)
            .unwrap();
        assert_eq!(b.texture[3], plane);
        assert_eq!(b.texture[2], brightness);
    }
}
