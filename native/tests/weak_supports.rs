use strata_native::{
    fracture::{Raster, Voxel},
    outcrops::{RockPlane, release_unsupported},
    physics::{PX, Physics},
    world::World,
};
fn world() -> World {
    let mut w = World::new(137);
    for cy in 0..2 {
        for cx in 0..2 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    w
}
fn tree(p: &mut Physics) -> u32 {
    let voxels: Vec<_> = (30..60)
        .flat_map(|y| (70..138).map(move |x| Voxel { x, y, mat: 8 }))
        .chain((60..145).flat_map(|y| (100..108).map(move |x| Voxel { x, y, mat: 8 })))
        .collect();
    let mut r = Raster::from_full_voxels(&voxels).unwrap();
    r.colors = vec![0x806343; r.cells.len()];
    p.make_tree(r, [104.0, 145.0], false).unwrap()
}
#[test]
fn large_crown_snaps_the_last_wooden_pixel_without_losing_material() {
    let mut p = Physics::new(20.0, 20.0);
    let id = tree(&mut p);
    let r = p.props[0].raster.as_ref().unwrap();
    let before = r.count();
    let ox = r.origin[0];
    let oy = r.origin[1];
    let cuts: Vec<_> = (100..107).map(|x| (x - ox, 100 - oy)).collect();
    let removed = p.cut_wood(id, &cuts);
    assert!(
        removed.len() > cuts.len(),
        "overloaded one-pixel neck did not break"
    );
    assert_eq!(
        before,
        removed.len()
            + p.props
                .iter()
                .filter_map(|p| p.raster.as_ref())
                .map(Raster::count)
                .sum::<usize>()
    );
    let stump = p.props.iter().find(|p| p.id == id).unwrap();
    assert!(p.scene.bodies[stump.handle].is_fixed());
    let falling = p
        .props
        .iter()
        .find(|q| q.id != id && q.size[1] > 60.0)
        .unwrap();
    assert!(p.scene.bodies[falling.handle].is_dynamic());
    assert!(!falling.passable);
    assert!(
        p.props.iter().filter_map(|p| p.raster.as_ref()).all(|r| r
            .colors
            .iter()
            .filter(|&&c| c != 0)
            .all(|&c| c == 0x806343))
    );
}
#[test]
fn a_broad_healthy_joint_stays_anchored_after_a_minor_hit() {
    let mut p = Physics::new(20.0, 20.0);
    let id = tree(&mut p);
    let r = p.props[0].raster.as_ref().unwrap();
    let cut = (70 - r.origin[0], 30 - r.origin[1]);
    assert_eq!(p.cut_wood(id, &[cut]).len(), 1);
    assert_eq!(p.props.len(), 1);
    assert!(p.scene.bodies[p.props[0].handle].is_fixed());
}
#[test]
fn tree_requires_multiple_ground_contacts_and_waits_for_unloaded_terrain() {
    let mut p = Physics::new(20.0, 20.0);
    let id = tree(&mut p);
    let mut w = world();
    for x in 100..108 {
        w.set(x, 145, 2);
    }
    assert!(p.tree_supported(&w, id));
    for x in 100..107 {
        w.set(x, 145, 0);
    }
    assert!(!p.tree_supported(&w, id));
    w.chunks.clear();
    assert!(p.tree_supported(&w, id));
    p.configure_behavior(id, false, true);
    assert!(p.tree_supported(&world(), id));
}
#[test]
fn anchored_rock_cannot_be_held_by_one_ground_pixel() {
    let mut p = Physics::new(20.0, 20.0);
    let mut w = world();
    let voxels: Vec<_> = (70..120)
        .flat_map(|y| (70..130).map(move |x| Voxel { x, y, mat: 2 }))
        .collect();
    let id = p
        .make_outcrop(
            Raster::from_full_voxels(&voxels).unwrap(),
            RockPlane::Actor,
            true,
        )
        .unwrap();
    for x in 70..130 {
        w.set(x, 120, 2);
    }
    release_unsupported(&w, &mut p, [0.0; 2]);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    assert!(p.scene.bodies[h].is_fixed());
    for x in 70..130 {
        if x != 100 {
            w.set(x, 120, 0);
        }
    }
    release_unsupported(&w, &mut p, [0.0; 2]);
    assert!(p.scene.bodies[h].is_dynamic());
    let mut player = strata_native::simulation::Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    for tick in 0..120 {
        p.step(
            &w,
            &mut player,
            strata_native::physics::PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
    }
    assert!(
        p.scene.bodies[h].translation().y * PX > 100.0
            || p.scene.bodies[h].rotation().angle().abs() > 0.1,
        "released rock remained balanced on its broken anchor"
    );
}

#[test]
fn a_restored_weak_tree_breaks_when_physics_runs_without_losing_released_pixels() {
    let mut original = Physics::new(20.0, 20.0);
    let id = tree(&mut original);
    let r = original.props[0].raster.as_mut().unwrap();
    for x in 100..107 {
        let i = (100 - r.origin[1]) as usize * r.width + (x - r.origin[0]) as usize;
        r.cells[i] = 0;
    }
    let before = r.count();
    let mut p = Physics::new(20.0, 20.0);
    p.restore_prop(original.saved_props().remove(0)).unwrap();
    assert_eq!(
        p.props.len(),
        1,
        "loading must not mutate an editor snapshot"
    );
    let mut actor = strata_native::simulation::Player {
        x: 20.0,
        y: 20.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    p.step(
        &world(),
        &mut actor,
        strata_native::physics::PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: 0,
            dt: 1.0 / 60.0,
        },
    );
    assert!(
        p.props
            .iter()
            .any(|q| q.id != id && p.scene.bodies[q.handle].is_dynamic())
    );
    assert_eq!(
        before,
        p.released_pixels.len()
            + p.props
                .iter()
                .filter_map(|p| p.raster.as_ref())
                .map(Raster::count)
                .sum::<usize>()
    );
}

#[test]
fn generated_trees_keep_their_natural_base_under_their_own_weight() {
    for height in [150, 300, 400] {
        for seed in [137, 42, 901] {
            let mut p = Physics::new(20.0, 20.0);
            let r = strata_native::vegetation::tree_raster(150, 500, height, seed);
            let id = p.make_tree(r, [150.0, 500.0], false).unwrap();
            p.cut_wood(id, &[]);
            let tree = p.props.iter().find(|p| p.id == id).unwrap();
            assert!(
                p.scene.bodies[tree.handle].is_fixed(),
                "healthy tree lost its base: height={height}, seed={seed}"
            );
        }
    }
}
