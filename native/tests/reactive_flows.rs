use strata_native::{
    engine::flows::FlowSource,
    fire::FireSystem,
    physics::{BodyKind, Physics},
    reactive_liquids::{ACID, LAVA, ReactiveLiquids},
    save::Snapshot,
    simulation::{Input, Simulation},
    world::World,
};
fn scene(m: u8, strength: f32) -> (World, Physics, FireSystem, ReactiveLiquids) {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            w.chunks.insert((x, y), c);
        }
    }
    for x in 0..512 {
        w.set(x, 200, 2);
    }
    w.set(200, 199, m);
    let mut p = Physics::new(20.0, 20.0);
    if strength != 0.0 {
        p.flows
            .replace(vec![FlowSource {
                id: 1,
                position: [200.0, 199.0],
                radius: 1024.0,
                velocity: [strength, 0.0],
                influence: 1.0,
                owner: None,
            }])
            .unwrap();
    }
    (w, p, FireSystem::default(), ReactiveLiquids::default())
}
fn positions(w: &World, m: u8) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for (&(cx, cy), c) in &w.chunks {
        for (i, &v) in c.cells.iter().enumerate() {
            if v == m {
                out.push((cx * 128 + (i % 128) as i32, cy * 128 + (i / 128) as i32));
            }
        }
    }
    out.sort_unstable();
    out
}
#[test]
fn flow_moves_both_liquids_in_both_directions_and_acid_is_more_mobile() {
    let mut distances = Vec::new();
    for m in [LAVA, ACID] {
        for speed in [120.0, -120.0] {
            let (mut w, mut p, mut f, mut l) = scene(m, speed);
            for tick in 1..=180 {
                l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
            }
            let pos = positions(&w, m);
            assert_eq!(pos.len(), 1);
            assert_eq!(pos[0].1, 199);
            let distance = (pos[0].0 - 200) as f32 * speed.signum();
            assert!(distance > 3.0, "m={m}, speed={speed}, position={pos:?}");
            distances.push(distance);
        }
    }
    assert!(
        distances[2] > distances[0] * 2.0 && distances[3] > distances[1] * 2.0,
        "mobility lost: {distances:?}"
    );
}
#[test]
fn fields_cannot_cross_terrain_or_rigid_objects_and_cells_are_conserved() {
    for rigid in [false, true] {
        let (mut w, mut p, mut f, mut l) = scene(ACID, 2000.0);
        if rigid {
            let id = p
                .spawn(
                    BodyKind::Rock,
                    240.0,
                    200.0 - BodyKind::Rock.size()[1] * 0.5,
                )
                .unwrap();
            p.scene.bodies[p.props.iter().find(|q| q.id == id).unwrap().handle]
                .set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
        } else {
            for y in 0..200 {
                w.set(240, y, 2);
            }
        }
        for tick in 1..=180 {
            l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
        }
        let pos = positions(&w, ACID);
        assert_eq!(pos.len(), 1);
        assert!(pos[0].0 < 240, "wall/rock leaked (rigid={rigid}): {pos:?}");
    }
}
#[test]
fn strong_upward_flow_lifts_cells_and_removal_restores_gravity() {
    for m in [LAVA, ACID] {
        let (mut w, mut p, mut f, mut l) = scene(m, 120.0);
        let mut s = p.flows.sources()[0];
        s.velocity = [0.0, -2000.0];
        p.flows.replace(vec![s]).unwrap();
        for tick in 1..=120 {
            l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
        }
        let before = positions(&w, m);
        assert_eq!(before.len(), 1);
        assert!(before[0].1 < 195, "upward flow failed: {before:?}");
        p.flows.replace(vec![]).unwrap();
        for tick in 121..=240 {
            l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
        }
        assert_eq!(positions(&w, m), vec![(200, 199)]);
    }
}
#[test]
fn inactive_regions_remain_frozen_and_far_sources_preserve_legacy_transport() {
    for far in [false, true] {
        let (mut w, mut p, mut f, mut l) = scene(ACID, 120.0);
        if far {
            let mut s = p.flows.sources()[0];
            s.position = [4000.0, 200.0];
            p.flows.replace(vec![s]).unwrap();
        }
        let camera = if far { [0.0; 2] } else { [4000.0, 0.0] };
        for tick in 1..=120 {
            l.step(&mut w, &mut p, &mut f, &mut vec![], camera, tick);
        }
        assert_eq!(positions(&w, ACID), vec![(200, 199)]);
    }
}

#[test]
fn field_broadphase_covers_the_edges_of_complete_active_chunks() {
    let (mut w, mut p, mut f, mut l) = scene(ACID, 120.0);
    w.set(200, 199, 0);
    w.set(490, 350, ACID);
    for x in 0..512 {
        w.set(x, 351, 2);
    }
    let mut s = p.flows.sources()[0];
    s.position = [490.0, 350.0];
    s.radius = 16.0;
    p.flows.replace(vec![s]).unwrap();
    for tick in 1..=60 {
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
    }
    let pos = positions(&w, ACID);
    assert_eq!(pos.len(), 1);
    assert!(pos[0].0 > 490, "active chunk edge was excluded: {pos:?}");
}
#[test]
fn distant_sources_leave_moving_legacy_liquid_bit_identical() {
    let (mut a, mut pa, mut fa, mut la) = scene(ACID, 0.0);
    let (mut b, mut pb, mut fb, mut lb) = scene(ACID, 120.0);
    let mut s = pb.flows.sources()[0];
    s.position = [4000.0, 200.0];
    pb.flows.replace(vec![s]).unwrap();
    for w in [&mut a, &mut b] {
        for x in 80..100 {
            for y in 50..70 {
                w.set(x, y, ACID);
            }
        }
    }
    for tick in 1..=60 {
        la.step(&mut a, &mut pa, &mut fa, &mut vec![], [0.0; 2], tick);
        lb.step(&mut b, &mut pb, &mut fb, &mut vec![], [0.0; 2], tick);
        assert_eq!(positions(&a, ACID), positions(&b, ACID));
    }
}

#[test]
fn upper_world_boundary_blocks_escape_but_keeps_tangential_flow() {
    for tick in 1..=16 {
        let (mut w, mut p, mut f, mut l) = scene(ACID, 120.0);
        w.set(200, 199, 0);
        w.set(200, 0, ACID);
        let mut s = p.flows.sources()[0];
        s.position = [200.0, 0.0];
        s.velocity = [1200.0, -1600.0];
        p.flows.replace(vec![s]).unwrap();
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
        let pos = positions(&w, ACID);
        assert_eq!(pos.len(), 1);
        assert_eq!(pos[0].1, 0);
        assert!(
            pos[0].0 >= 202,
            "upper bound swallowed tangential motion: {pos:?}, tick={tick}"
        );
    }
}
#[test]
fn large_pool_remains_conservative_under_a_changing_field() {
    let (mut w, mut p, mut f, mut l) = scene(ACID, 2000.0);
    for x in 50..350 {
        for y in 160..200 {
            w.set(x, y, ACID);
        }
    }
    let count = positions(&w, ACID).len();
    for tick in 1..=60 {
        if tick == 30 {
            let mut s = p.flows.sources()[0];
            s.velocity = [-2000.0, 0.0];
            p.flows.replace(vec![s]).unwrap();
        }
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
    }
    assert_eq!(positions(&w, ACID).len(), count);
}
#[test]
fn saved_tick_and_geometry_reproduce_transport_without_hidden_motion_state() {
    let (w, mut p, _, _) = scene(ACID, 120.0);
    radial(&mut p, 6000.0, [350.0, 199.5], false);
    let mut sim = Simulation::new(137);
    sim.world = w;
    sim.physics = p;
    sim.teleport(20.0, 20.0);
    sim.camera = [0.0; 2];
    sim.free_camera = true;
    sim.weather.enabled = false;
    for _ in 0..20 {
        sim.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
        sim.camera = [0.0; 2];
    }
    let mut restored = Snapshot::capture(&sim).unwrap().restore().unwrap();
    restored.free_camera = true;
    for _ in 0..30 {
        sim.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
        restored.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
        sim.camera = [0.0; 2];
        restored.camera = [0.0; 2];
    }
    assert_eq!(
        positions(&sim.world, ACID),
        positions(&restored.world, ACID)
    );
}

fn radial(p: &mut Physics, strength: f32, position: [f32; 2], magnetic: bool) {
    use strata_native::engine::fields::{Channel, RadialSource};
    p.fields
        .replace(vec![RadialSource {
            id: 1,
            position,
            radius: 1024.0,
            core_radius: 4.0,
            strength,
            channel: if magnetic {
                Channel::Magnetic
            } else {
                Channel::Acceleration
            },
            owner: None,
        }])
        .unwrap();
}

#[test]
fn radial_attraction_and_repulsion_move_both_liquids_without_creating_cells() {
    for m in [LAVA, ACID] {
        for strength in [-6000.0, 6000.0] {
            let (mut w, mut p, mut f, mut l) = scene(m, 0.0);
            radial(&mut p, strength, [350.0, 199.5], false);
            for tick in 1..=90 {
                l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
                assert_eq!(positions(&w, m).len(), 1);
                assert_eq!(l.flow_samples, 0);
            }
            let x = positions(&w, m)[0].0;
            assert!(
                (x - 200) as f32 * strength > 0.0,
                "material={m} strength={strength} x={x}"
            );
            assert!(l.field_samples > 0);
        }
    }
}

#[test]
fn radial_lift_respects_barriers_and_returns_to_legacy_gravity_when_removed() {
    let (mut w, mut p, mut f, mut l) = scene(LAVA, 0.0);
    radial(&mut p, 6000.0, [200.5, 50.0], false);
    for tick in 1..=60 {
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
    }
    assert!(positions(&w, LAVA)[0].1 < 190);
    p.fields.replace(vec![]).unwrap();
    for tick in 61..=240 {
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
    }
    assert_eq!(positions(&w, LAVA)[0].1, 199);
    assert_eq!(l.field_samples, 0);
    for y in 0..200 {
        w.set(220, y, 2);
    }
    radial(&mut p, 6000.0, [350.0, 199.5], false);
    for tick in 241..=480 {
        l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
    }
    assert_eq!(positions(&w, LAVA).len(), 1);
    assert!(positions(&w, LAVA)[0].0 < 220);
}

#[test]
fn irrelevant_radial_sources_preserve_legacy_results_without_cell_queries() {
    for m in [LAVA, ACID] {
        for (magnetic, position) in [(true, [250.0, 199.5]), (false, [5000.0, 199.5])] {
            let (mut w, mut p, mut f, mut l) = scene(m, 0.0);
            let (mut reference, mut rp, mut rf, mut rl) = scene(m, 0.0);
            radial(&mut p, 6000.0, position, magnetic);
            w.set(200, 199, 0);
            reference.set(200, 199, 0);
            w.set(200, 100, m);
            reference.set(200, 100, m);
            for tick in 1..=120 {
                l.step(&mut w, &mut p, &mut f, &mut vec![], [0.0; 2], tick);
                rl.step(
                    &mut reference,
                    &mut rp,
                    &mut rf,
                    &mut vec![],
                    [0.0; 2],
                    tick,
                );
                assert_eq!(positions(&w, m), positions(&reference, m));
                assert_eq!(l.field_samples, 0);
            }
        }
    }
}

#[test]
fn distant_camera_freezes_radially_driven_liquid() {
    let (mut w, mut p, mut f, mut l) = scene(ACID, 0.0);
    radial(&mut p, 6000.0, [350.0, 199.5], false);
    for tick in 1..=30 {
        l.step(&mut w, &mut p, &mut f, &mut vec![], [4000.0, 0.0], tick);
        assert_eq!(positions(&w, ACID), vec![(200, 199)]);
        assert_eq!(l.field_samples, 0);
    }
}
