use strata_native::{
    engine::{
        chain::Node,
        chain_rest::RestState,
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::{FlowSource, Flows},
    },
    flexible::FlexibleBody,
    simulation::Player,
    world::World,
};
fn scene(n: u32, offset: f32) -> (World, Player, Fields, Flows, FlexibleBody) {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in (offset as i32 / 128)..=(offset as i32 / 128) + 3 {
            w.chunks.insert((x, y), w.terrain.generate(x, y));
        }
    }
    w.set(offset as i32 + 100, 59, 2);
    let p = Player {
        x: offset + 350.0,
        y: 220.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    let mut f = Fields::default();
    let mut flows = Flows::default();
    f.replace(
        (1..=n)
            .map(|id| RadialSource {
                id,
                position: [
                    offset + 180.5 + (id % 16) as f32 * 2.0,
                    90.5 + (id / 16) as f32 * 2.0,
                ],
                radius: 400.0,
                core_radius: 8.0,
                strength: 300.0 / n as f32,
                channel: Channel::Acceleration,
                owner: None,
            })
            .collect(),
    )
    .unwrap();
    flows
        .replace(
            (1..=n)
                .map(|id| FlowSource {
                    id,
                    position: [
                        offset + 180.5 + (id % 16) as f32 * 2.0,
                        90.5 + (id / 16) as f32 * 2.0,
                    ],
                    radius: 400.0,
                    velocity: [30.0, 0.0],
                    influence: 1.0 / n as f32,
                    owner: None,
                })
                .collect(),
        )
        .unwrap();
    (w, p, f, flows, FlexibleBody::vine(offset + 100.0, 60.0, 16))
}
fn warm(c: &mut FlexibleBody, w: &World, p: &Player, f: &Fields, flows: &Flows) {
    for t in 0..1800 {
        c.step_with_forces(w, p, t, 0.0, ForceSources { fields: f, flows });
    }
    assert!(c.is_sleeping());
}
#[test]
fn constant_load_stops_queries_and_constraints_without_a_visible_pose_error() {
    for offset in [0.0, 7900.0] {
        for n in [0, 1, 128] {
            let (w, p, f, flows, mut c) = scene(n, offset);
            let mut reference = c.clone();
            let mut error = 0.0f32;
            for t in 0..6000 {
                c.step_with_forces(
                    &w,
                    &p,
                    t,
                    0.0,
                    ForceSources {
                        fields: &f,
                        flows: &flows,
                    },
                );
                reference.step_reference(
                    &w,
                    &p,
                    t,
                    0.0,
                    ForceSources {
                        fields: &f,
                        flows: &flows,
                    },
                );
                for (a, b) in c.nodes.iter().zip(&reference.nodes) {
                    error = error
                        .max((a.position[0] - b.position[0]).hypot(a.position[1] - b.position[1]));
                }
            }
            assert!(c.is_sleeping(), "offset {offset}, n {n}");
            assert!(
                error <= 1.0 / 128.0,
                "sleep error {error} at {offset}, n {n}"
            );
            let count = (c.field_queries(), c.flow_queries(), c.simulated_steps());
            let nodes = serde_json::to_vec(&c.nodes).unwrap();
            for t in 6000..6120 {
                c.step_with_forces(
                    &w,
                    &p,
                    t,
                    0.0,
                    ForceSources {
                        fields: &f,
                        flows: &flows,
                    },
                );
            }
            assert_eq!(
                count,
                (c.field_queries(), c.flow_queries(), c.simulated_steps())
            );
            assert_eq!(nodes, serde_json::to_vec(&c.nodes).unwrap());
            assert!(c.sleeping_steps() > 100);
            println!("rest offset={offset} sources={n} max_error={error:.8}px");
        }
    }
}
#[test]
fn wind_player_impulse_and_external_node_edits_wake_without_repeating_rest_work() {
    for mode in 0..4 {
        let (w, mut p, f, flows, mut c) = scene(1, 0.0);
        warm(&mut c, &w, &p, &f, &flows);
        let before = c.simulated_steps();
        let mut wind = 0.0;
        match mode {
            0 => wind = 15.0,
            1 => {
                p.x = c.nodes[7].position[0];
                p.y = c.nodes[7].position[1] - 10.0;
                p.vx = 90.0;
            }
            2 => c.impulse(90.0, 80.0, 80.0, 7.0),
            _ => c.nodes[7].position[0] += 1.0,
        }
        c.step_with_forces(
            &w,
            &p,
            1800,
            wind,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        assert_eq!(c.simulated_steps(), before + 1, "mode {mode}");
        assert!(!c.is_sleeping(), "mode {mode}");
    }
}
#[test]
fn source_change_removal_and_support_change_wake_immediately() {
    for mode in 0..4 {
        let (mut w, p, mut f, mut flows, mut c) = scene(1, 0.0);
        warm(&mut c, &w, &p, &f, &flows);
        let before = c.simulated_steps();
        match mode {
            0 => {
                f.replace(vec![]).unwrap();
                flows.replace(vec![]).unwrap();
            }
            1 => {
                let mut s = f.sources()[0];
                s.strength = -s.strength;
                f.replace(vec![s]).unwrap();
            }
            2 => {
                w.set(100, 59, 0);
            }
            _ => {
                w.set(110, 63, 2);
            }
        }
        c.step_with_forces(
            &w,
            &p,
            1800,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        assert_eq!(c.simulated_steps(), before + 1, "mode {mode}");
        if mode == 2 {
            assert!(!c.anchored);
        }
    }
}
#[test]
fn distant_edits_and_copy_on_write_do_not_invalidate_unchanged_collision_tiles() {
    let (mut w, p, f, flows, mut c) = scene(1, 0.0);
    warm(&mut c, &w, &p, &f, &flows);
    let before = c.simulated_steps();
    let checkpoint = w.chunks.clone();
    w.set(10, 10, 2); // Same chunk, different collision tile; forces a new Arc allocation.
    c.impulse(1000.0, 1000.0, 3.0, 7.0);
    c.step_with_forces(
        &w,
        &p,
        1800,
        0.0,
        ForceSources {
            fields: &f,
            flows: &flows,
        },
    );
    assert_eq!(c.simulated_steps(), before);
    assert!(c.is_sleeping());
    drop(checkpoint);
    // A missing resident chunk is a dependency change, even if restored later.
    w.chunks.remove(&(0, 0));
    c.step_with_forces(
        &w,
        &p,
        1801,
        0.0,
        ForceSources {
            fields: &f,
            flows: &flows,
        },
    );
    assert_eq!(c.simulated_steps(), before + 1);
}
#[test]
fn serialized_sleep_and_quiet_windows_resume_exactly_and_new_sources_are_not_ignored() {
    for saved_tick in [80u64, 240, 1800] {
        let (w, p, mut f, flows, mut c) = scene(128, 0.0);
        for t in 0..saved_tick {
            c.step_with_forces(
                &w,
                &p,
                t,
                0.0,
                ForceSources {
                    fields: &f,
                    flows: &flows,
                },
            );
        }
        let json = serde_json::to_vec(&c).unwrap();
        let mut restored: FlexibleBody = serde_json::from_slice(&json).unwrap();
        assert!(restored.valid());
        for t in saved_tick..saved_tick + 180 {
            for s in [&mut c, &mut restored] {
                s.step_with_forces(
                    &w,
                    &p,
                    t,
                    0.0,
                    ForceSources {
                        fields: &f,
                        flows: &flows,
                    },
                );
            }
            assert_eq!(
                serde_json::to_vec(&c).unwrap(),
                serde_json::to_vec(&restored).unwrap(),
                "tick {t}"
            );
        }
        if restored.is_sleeping() {
            let mut s = f.sources().to_vec();
            s[0].strength = 6000.0;
            f.replace(s).unwrap();
            let before = restored.simulated_steps();
            restored.step_with_forces(
                &w,
                &p,
                saved_tick + 180,
                0.0,
                ForceSources {
                    fields: &f,
                    flows: &flows,
                },
            );
            assert_eq!(restored.simulated_steps(), before + 1);
        }
    }
}
#[test]
fn engine_rest_rejects_slow_accumulated_drift_and_registry_stamps_are_portable() {
    let mut gate = RestState::default();
    let mut nodes = vec![Node::at([10.0, 10.0])];
    for t in 0..1000 {
        assert!(!gate.begin(&nodes, t, [0; 3], true));
        nodes[0].predict([0.0001, 0.0], 0.0, 1.0 / 60.0, 240.0, None);
        gate.observe(&nodes, true);
        assert!(!gate.sleeping());
    }
    let (_, _, f, flows, _) = scene(128, 0.0);
    let (_, _, mut g, mut other, _) = scene(0, 0.0);
    g.replace(f.sources().iter().rev().copied().collect())
        .unwrap();
    other
        .replace(flows.sources().iter().rev().copied().collect())
        .unwrap();
    assert_eq!(f.content_stamp(), g.content_stamp());
    assert_eq!(flows.content_stamp(), other.content_stamp());
}

#[test]
fn longer_chain_finishes_settling_before_rest_and_stays_near_the_awake_reference() {
    let (mut w, p, mut f, _, _) = scene(0, 0.0);
    w.set(120, 79, 2);
    f.replace(vec![RadialSource {
        id: 1,
        position: [350.0, 130.0],
        radius: 400.0,
        core_radius: 8.0,
        strength: 600.0,
        channel: Channel::Acceleration,
        owner: None,
    }])
    .unwrap();
    let flows = Flows::default();
    let mut c = FlexibleBody::vine(120.0, 80.0, 18);
    let mut reference = c.clone();
    let mut error = 0.0f32;
    for t in 0..6000 {
        c.step_with_forces(
            &w,
            &p,
            t,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        reference.step_reference(
            &w,
            &p,
            t,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        for (a, b) in c.nodes.iter().zip(&reference.nodes) {
            error = error.max((a.position[0] - b.position[0]).hypot(a.position[1] - b.position[1]));
        }
    }
    assert!(c.is_sleeping());
    assert!(error <= 1.0 / 128.0, "long-chain error {error}");
}

#[test]
fn point_contact_slides_along_a_surface_and_stops_at_a_corner() {
    let mut n = Node::at([0.0, 1.0]);
    n.predict([4.0, -3.0], 0.0, 1.0 / 60.0, 240.0, None);
    n.sweep_slide([0.0, 1.0], 1.0 / 256.0, |p| p[1] < 0);
    assert_eq!(n.position[0], 4.0);
    assert!(n.position[1] > 0.0);
    assert_eq!(n.velocity(1.0)[1], 0.0);
    assert!(n.velocity(1.0)[0] > 3.0);
    let mut corner = Node::at([0.0, 1.0]);
    corner.predict([4.0, -3.0], 0.0, 1.0 / 60.0, 240.0, None);
    corner.sweep_slide([0.0, 1.0], 1.0 / 256.0, |p| p[1] < 0 || p[0] >= 3);
    assert!(corner.position[0] < 3.0 && corner.position[1] > 0.0);
    assert_eq!(corner.velocity(1.0), [0.0; 2]);
}

#[test]
fn ceiling_contact_motion_is_not_hidden_by_sleep() {
    let (mut w, p, mut f, _, _) = scene(0, 0.0);
    for x in 90..330 {
        w.set(x, 79, 2);
    }
    f.replace(vec![RadialSource {
        id: 1,
        position: [350.0, 130.0],
        radius: 400.0,
        core_radius: 8.0,
        strength: -600.0,
        channel: Channel::Acceleration,
        owner: None,
    }])
    .unwrap();
    let flows = Flows::default();
    let mut c = FlexibleBody::vine(120.0, 80.0, 18);
    let mut reference = c.clone();
    for t in 0..6000 {
        c.step_with_forces(
            &w,
            &p,
            t,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        reference.step_reference(
            &w,
            &p,
            t,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        assert!(c.valid());
        for (a, b) in c.nodes.iter().zip(&reference.nodes) {
            assert!(
                (a.position[0] - b.position[0]).hypot(a.position[1] - b.position[1]) <= 1.0 / 128.0
            );
        }
    }
}
