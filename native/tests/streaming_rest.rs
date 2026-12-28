use rapier2d::prelude::*;
use strata_native::{
    engine::fields::{Channel, RadialSource},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
fn step(p: &mut Physics, w: &World, camera: [f32; 2], tick: u64) {
    p.step(
        w,
        &mut Player {
            x: 20.0,
            y: 20.0,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        },
        PhysicsStep {
            camera,
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick,
            dt: 1.0 / 60.0,
        },
    );
}
fn fixture(beam: bool) -> (Physics, World, u32) {
    let mut p = Physics::new(20.0, 20.0);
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
    if beam {
        let id = p.spawn(BodyKind::Beam, 150.0, 200.0).unwrap();
        let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
        p.scene.bodies[h].set_body_type(RigidBodyType::Fixed, true);
    } else {
        for x in 0..400 {
            w.set(x, 200, 2);
        }
    }
    let id = p.spawn(BodyKind::Crate, 150.0, 175.0).unwrap();
    for n in 0..300 {
        step(&mut p, &w, [0.0; 2], n);
    }
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    assert!(p.scene.bodies[h].is_sleeping());
    (p, w, id)
}
#[test]
fn unchanged_streamed_crate_keeps_rest_across_three_camera_returns() {
    let (mut p, w, id) = fixture(false);
    let q = p.saved_prop(id).unwrap();
    let pose = Pose::new(Vector::new(q.position[0] / PX, q.position[1] / PX), q.angle);
    for visit in 0..3 {
        p.stream_bodies_in_world(&w, [4000.0, 0.0]);
        assert!(p.props.is_empty());
        step(&mut p, &w, [4000.0, 0.0], 400);
        p.stream_bodies_in_world(&w, [0.0; 2]);
        let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
        for tick in 0..120 {
            step(&mut p, &w, [0.0; 2], 500 + tick);
            assert!(p.scene.bodies[h].is_sleeping(), "visit={visit} tick={tick}");
            assert_eq!(*p.scene.bodies[h].position(), pose);
        }
    }
}
#[test]
fn edited_support_or_new_load_cannot_freeze_a_streamed_crate() {
    for mode in 0..4 {
        let (mut p, mut w, id) = fixture(false);
        if mode == 0 {
            for x in 130..171 {
                if x != 144 {
                    w.set(x, 200, 0);
                }
            }
        }
        p.stream_bodies_in_world(&w, [4000.0, 0.0]);
        step(&mut p, &w, [4000.0, 0.0], 400);
        if mode == 1 {
            for x in 130..171 {
                if x != 144 {
                    w.set(x, 200, 0);
                }
            }
        }
        if mode == 2 {
            p.fields
                .replace(vec![RadialSource {
                    id: 1,
                    position: [150.0, 120.0],
                    radius: 300.0,
                    core_radius: 8.0,
                    strength: 6000.0,
                    channel: Channel::Acceleration,
                    owner: None,
                }])
                .unwrap();
        }
        if mode == 3 {
            p.scene.gravity *= 2.0;
        }
        p.stream_bodies_in_world(&w, [0.0; 2]);
        let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
        let before = *p.scene.bodies[h].position();
        step(&mut p, &w, [0.0; 2], 500);
        assert!(!p.scene.bodies[h].is_sleeping(), "mode={mode}");
        for tick in 0..20 {
            step(&mut p, &w, [0.0; 2], 501 + tick);
        }
        assert_ne!(*p.scene.bodies[h].position(), before, "mode={mode}");
    }
}
#[test]
fn changed_rigid_support_does_not_preserve_the_old_sleep() {
    let (mut p, w, id) = fixture(true);
    let support = p.props.iter().find(|q| q.id != id).unwrap().id;
    p.stream_bodies_in_world(&w, [4000.0, 0.0]);
    step(&mut p, &w, [4000.0, 0.0], 400);
    let mut saved = p.saved_prop(support).unwrap();
    p.delete_prop(support);
    saved.position[0] += saved.size[0] * 0.5 + 2.0;
    p.restore_prop(saved).unwrap();
    p.stream_bodies_in_world(&w, [0.0; 2]);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    let before = *p.scene.bodies[h].position();
    step(&mut p, &w, [0.0; 2], 500);
    assert!(!p.scene.bodies[h].is_sleeping());
    for tick in 0..20 {
        step(&mut p, &w, [0.0; 2], 501 + tick);
    }
    assert_ne!(*p.scene.bodies[h].position(), before);
}

#[test]
fn streamed_sleep_waits_for_terrain_and_survives_reset_revision_counters() {
    let (mut p, mut w, id) = fixture(false);
    p.stream_bodies_in_world(&w, [4000.0, 0.0]);
    step(&mut p, &w, [4000.0, 0.0], 400);
    let mut chunk = w.chunks.remove(&(1, 1)).unwrap();
    p.stream_bodies_in_world(&w, [0.0; 2]);
    assert!(p.props.is_empty(), "must wait for archived support");
    chunk.collision_revision.fill(1); // Archive load reconstructs counters, not geometry.
    w.chunks.insert((1, 1), chunk);
    p.stream_bodies_in_world(&w, [0.0; 2]);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    let pose = *p.scene.bodies[h].position();
    for tick in 0..120 {
        step(&mut p, &w, [0.0; 2], 500 + tick);
        assert!(p.scene.bodies[h].is_sleeping());
        assert_eq!(*p.scene.bodies[h].position(), pose);
    }
}
#[test]
fn unchanged_rigid_support_returns_in_the_same_batch() {
    let (mut p, w, id) = fixture(true);
    p.stream_bodies_in_world(&w, [4000.0, 0.0]);
    assert!(p.props.is_empty());
    step(&mut p, &w, [4000.0, 0.0], 400);
    p.stream_bodies_in_world(&w, [0.0; 2]);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    let pose = *p.scene.bodies[h].position();
    for tick in 0..120 {
        step(&mut p, &w, [0.0; 2], 500 + tick);
        assert!(p.scene.bodies[h].is_sleeping());
        assert_eq!(*p.scene.bodies[h].position(), pose);
    }
}

#[test]
#[ignore = "CPU streaming benchmark; release and STRATA_RESTORE_FIXTURE required"]
fn benchmark_streaming_rest() {
    use std::time::Instant;
    use strata_native::{save::Snapshot, simulation::Simulation};
    let tree = Snapshot::read(std::path::Path::new(
        &std::env::var("STRATA_RESTORE_FIXTURE").unwrap(),
    ))
    .unwrap();
    let (mut p, w, original) = fixture(false);
    p.delete_prop(original);
    for i in 0..16 {
        p.spawn(BodyKind::Crate, 15.0 + i as f32 * 24.0, 170.0)
            .unwrap();
    }
    for n in 0..400 {
        step(&mut p, &w, [0.0; 2], n);
    }
    assert_eq!(p.props.len(), 16);
    assert!(
        p.props
            .iter()
            .all(|q| p.scene.bodies[q.handle].is_sleeping())
    );
    let mut crates = Simulation::new(137);
    crates.world = w;
    crates.physics = p;
    crates.camera = [0.0; 2];
    crates.free_camera = true;
    let crates = Snapshot::capture(&crates).unwrap();
    for (name, snapshot) in [("fallen tree", tree), ("16 crates", crates)] {
        let bytes = serde_json::to_vec(&snapshot).unwrap();
        let mut samples: [Vec<[f64; 3]>; 2] = Default::default();
        for run in 0usize..40 {
            for strategy in if run.is_multiple_of(2) {
                [0, 1]
            } else {
                [1, 0]
            } {
                let mut s: Simulation = serde_json::from_slice::<Snapshot>(&bytes)
                    .unwrap()
                    .restore()
                    .unwrap();
                let before: Vec<_> = s
                    .physics
                    .props
                    .iter()
                    .map(|q| (q.id, *s.physics.scene.bodies[q.handle].position()))
                    .collect();
                let begin = Instant::now();
                for _ in 0..100 {
                    if strategy == 0 {
                        s.physics.stream_bodies([0.0; 2]);
                    } else {
                        s.physics.stream_bodies_in_world(&s.world, [0.0; 2]);
                    }
                }
                let idle = begin.elapsed().as_secs_f64() * 1e6 / 100.0;
                let begin = Instant::now();
                if strategy == 0 {
                    s.physics.stream_bodies([4000.0, 0.0]);
                } else {
                    s.physics.stream_bodies_in_world(&s.world, [4000.0, 0.0]);
                }
                s.snow.sync_physics(&mut s.physics);
                step(&mut s.physics, &s.world, [4000.0, 0.0], 5000);
                let departure = begin.elapsed().as_secs_f64() * 1000.0;
                let begin = Instant::now();
                if strategy == 0 {
                    s.physics.stream_bodies([0.0; 2]);
                } else {
                    s.physics.stream_bodies_in_world(&s.world, [0.0; 2]);
                }
                s.snow.sync_physics(&mut s.physics);
                step(&mut s.physics, &s.world, [0.0; 2], 5001);
                let returned = begin.elapsed().as_secs_f64() * 1000.0;
                if strategy == 1 {
                    for (id, pose) in before {
                        let h = s.physics.props.iter().find(|q| q.id == id).unwrap().handle;
                        assert!(s.physics.scene.bodies[h].is_sleeping());
                        let recorded = Pose::new(pose.translation, pose.rotation.angle());
                        assert_eq!(*s.physics.scene.bodies[h].position(), recorded);
                    }
                }
                if run >= 8 {
                    samples[strategy].push([departure, returned, idle]);
                }
            }
        }
        for (strategy, rows) in samples.iter_mut().enumerate() {
            for (i, label) in ["departure ms", "return ms", "idle stream us"]
                .iter()
                .enumerate()
            {
                rows.sort_by(|a, b| a[i].total_cmp(&b[i]));
                println!(
                    "{name} {} {label}: p50={:.3} p95={:.3}",
                    ["cold reference", "supported rest"][strategy],
                    rows[16][i],
                    rows[30][i]
                );
            }
        }
    }
}

#[test]
fn changed_support_geometry_at_the_same_pose_invalidates_streamed_sleep() {
    let (mut p, w, id) = fixture(true);
    let support = p.props.iter().find(|q| q.id != id).unwrap().id;
    p.stream_bodies_in_world(&w, [4000.0, 0.0]);
    step(&mut p, &w, [4000.0, 0.0], 400);
    p.stream_bodies_in_world(&w, [0.0; 2]);
    let beam = p.props.iter().find(|q| q.id == support).unwrap().handle;
    let collider = p.scene.bodies[beam].colliders()[0];
    p.scene.colliders[collider].set_shape(SharedShape::cuboid(0.03, 0.1));
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    step(&mut p, &w, [0.0; 2], 500);
    assert!(!p.scene.bodies[h].is_sleeping());
}

#[test]
fn real_chunk_archive_round_trip_preserves_streamed_rest() {
    let (mut p, mut w, id) = fixture(false);
    p.stream_bodies_in_world(&w, [4000.0, 0.0]);
    step(&mut p, &w, [4000.0, 0.0], 400);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while w.chunks.contains_key(&(1, 1)) && std::time::Instant::now() < deadline {
        w.stream([4000.0, 0.0]);
        std::thread::yield_now();
    }
    assert!(w.archive_error.is_none(), "{:?}", w.archive_error);
    assert!(!w.chunks.contains_key(&(1, 1)), "support was not archived");
    p.stream_bodies_in_world(&w, [0.0; 2]);
    assert!(p.props.is_empty());
    w.bootstrap(150, 200);
    assert!(w.archive_error.is_none());
    assert_eq!(w.chunks[&(1, 1)].collision_revision, [1; 16]);
    p.stream_bodies_in_world(&w, [0.0; 2]);
    let h = p.props.iter().find(|q| q.id == id).unwrap().handle;
    let pose = *p.scene.bodies[h].position();
    for tick in 0..120 {
        step(&mut p, &w, [0.0; 2], 500 + tick);
        assert!(p.scene.bodies[h].is_sleeping());
        assert_eq!(*p.scene.bodies[h].position(), pose);
    }
}
