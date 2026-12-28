use strata_native::{
    engine::{
        chain::{ForceSamples, Node, NodeForcing, constrain},
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::{FlowSample, FlowSource, Flows},
        material::{FieldResponse, MaterialProfile},
    },
    flexible::{FlexibleBody, Vegetation},
    save::Snapshot,
    simulation::{Player, Simulation},
    world::World,
};
fn world() -> World {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            w.chunks.insert((x, y), w.terrain.generate(x, y));
        }
    }
    w.set(100, 59, 2);
    w
}
fn player() -> Player {
    Player {
        x: 350.0,
        y: 220.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    }
}
fn radial(strength: f32) -> RadialSource {
    RadialSource {
        id: 1,
        position: [180.0, 85.0],
        radius: 220.0,
        core_radius: 8.0,
        strength,
        channel: Channel::Acceleration,
        owner: None,
    }
}
fn flow(x: f32) -> FlowSource {
    FlowSource {
        id: 1,
        position: [130.0, 80.0],
        radius: 250.0,
        velocity: [x, 0.0],
        influence: 1.0,
        owner: None,
    }
}
fn bytes(c: &FlexibleBody) -> Vec<u8> {
    serde_json::to_vec(c).unwrap()
}
#[test]
fn engine_chain_integrates_acceleration_before_drag_and_keeps_anchor_constraints() {
    let mut n = Node::at([0.0; 2]);
    n.predict(
        [0.0; 2],
        1.0,
        1.0 / 60.0,
        240.0,
        Some(NodeForcing {
            acceleration: [3600.0, 0.0],
            flow: FlowSample {
                velocity: [0.0; 2],
                coverage: 1.0,
            },
            drag: 60.0,
        }),
    );
    assert!((n.position[0] - 0.5).abs() < 0.000001);
    assert!((n.velocity(1.0 / 60.0)[0] - 30.0).abs() < 0.00001);
    let saved = serde_json::to_string(&n).unwrap();
    n.predict([1.0; 2], 1.0, 0.0, 240.0, None);
    assert_eq!(saved, serde_json::to_string(&n).unwrap());
    let mut nodes = vec![
        Node::at([0.0, 0.0]),
        Node::at([5.0, 0.0]),
        Node::at([8.0, 0.0]),
    ];
    constrain(&mut nodes, Some([0.0, 0.0]), 3.0, 20);
    assert_eq!(nodes[0].position, [0.0, 0.0]);
    assert!((nodes[2].position[0] - 6.0).abs() < 0.00001);
}
#[test]
fn exact_engine_cache_respects_profile_revision_position_and_inactive_channels() {
    let mut f = Fields::default();
    let flows = Flows::default();
    let mut magnet = radial(600.0);
    magnet.channel = Channel::Magnetic;
    f.replace(vec![magnet]).unwrap();
    let mut cache = ForceSamples::default();
    let mut nodes = vec![Node::at([100.0, 70.0])];
    let mut profile = MaterialProfile::default();
    assert!(!cache.prepare(
        ForceSources {
            fields: &f,
            flows: &flows
        },
        profile,
        &nodes
    ));
    profile.field_response = FieldResponse { magnetic: 2.0 };
    assert!(cache.prepare(
        ForceSources {
            fields: &f,
            flows: &flows
        },
        profile,
        &nodes
    ));
    let a = cache
        .sample(
            0,
            nodes[0].position,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        )
        .acceleration;
    assert!(a[0] > 0.0);
    assert_eq!(cache.field_queries, 1);
    assert!(cache.prepare(
        ForceSources {
            fields: &f,
            flows: &flows
        },
        profile,
        &nodes
    ));
    assert_eq!(
        a,
        cache
            .sample(
                0,
                nodes[0].position,
                ForceSources {
                    fields: &f,
                    flows: &flows
                }
            )
            .acceleration
    );
    assert_eq!(cache.field_queries, 1);
    nodes[0].position[0] += 0.001;
    assert!(cache.prepare(
        ForceSources {
            fields: &f,
            flows: &flows
        },
        profile,
        &nodes
    ));
    cache.sample(
        0,
        nodes[0].position,
        ForceSources {
            fields: &f,
            flows: &flows,
        },
    );
    assert_eq!(cache.field_queries, 2, "position reuse was approximate");
    f.replace(vec![RadialSource {
        strength: -600.0,
        ..magnet
    }])
    .unwrap();
    assert!(cache.prepare(
        ForceSources {
            fields: &f,
            flows: &flows
        },
        profile,
        &nodes
    ));
    assert!(
        cache
            .sample(
                0,
                nodes[0].position,
                ForceSources {
                    fields: &f,
                    flows: &flows
                }
            )
            .acceleration[0]
            < 0.0
    );
    assert_eq!(cache.field_queries, 3);
    let mut other = Fields::default();
    other
        .replace(vec![RadialSource {
            strength: -600.0,
            ..magnet
        }])
        .unwrap();
    other.replace(vec![magnet]).unwrap();
    assert_eq!(other.revision(), f.revision());
    assert!(cache.prepare(
        ForceSources {
            fields: &other,
            flows: &flows
        },
        profile,
        &nodes
    ));
    assert!(
        cache
            .sample(
                0,
                nodes[0].position,
                ForceSources {
                    fields: &other,
                    flows: &flows
                }
            )
            .acceleration[0]
            > 0.0
    );
    assert_eq!(
        cache.field_queries, 4,
        "different registry reused a coincident revision"
    );
}
#[test]
fn empty_distant_and_irrelevant_sources_preserve_legacy_chain_trajectory_exactly() {
    let w = world();
    for mode in 0..3 {
        let mut f = Fields::default();
        let mut flows = Flows::default();
        if mode == 1 {
            f.replace(vec![RadialSource {
                position: [5000.0; 2],
                ..radial(6000.0)
            }])
            .unwrap();
            flows
                .replace(vec![FlowSource {
                    position: [5000.0; 2],
                    ..flow(120.0)
                }])
                .unwrap();
        }
        if mode == 2 {
            f.replace(vec![RadialSource {
                channel: Channel::Magnetic,
                ..radial(6000.0)
            }])
            .unwrap();
        }
        let mut legacy = FlexibleBody::vine(100.0, 60.0, 12);
        let mut forced = legacy.clone();
        for tick in 0..360 {
            let mut p = player();
            if tick < 30 {
                p.x = 98.0;
                p.y = 74.0;
                p.vx = 80.0;
            }
            if tick == 45 {
                for c in [&mut legacy, &mut forced] {
                    c.impulse(90.0, 80.0, 30.0, 5.0);
                }
            }
            legacy.step(&w, &p, tick, 15.0);
            forced.step_with_forces(
                &w,
                &p,
                tick,
                15.0,
                ForceSources {
                    fields: &f,
                    flows: &flows,
                },
            );
            assert_eq!(bytes(&legacy), bytes(&forced), "mode={mode} tick={tick}");
        }
        assert_eq!(forced.field_queries(), 0);
        assert_eq!(forced.flow_queries(), 0);
    }
}
#[test]
fn anchored_vines_follow_both_signs_of_fields_and_local_flow() {
    let w = world();
    for kind in 0..4 {
        let mut c = FlexibleBody::vine(100.0, 60.0, 12);
        let mut f = Fields::default();
        let mut flows = Flows::default();
        if kind < 2 {
            f.replace(vec![radial(if kind == 0 { 600.0 } else { -600.0 })])
                .unwrap();
        } else {
            flows
                .replace(vec![flow(if kind == 2 { 120.0 } else { -120.0 })])
                .unwrap();
        }
        for tick in 0..720 {
            c.step_with_forces(
                &w,
                &player(),
                tick,
                0.0,
                ForceSources {
                    fields: &f,
                    flows: &flows,
                },
            );
        }
        assert_eq!(c.nodes[0].position, [100.0, 60.0]);
        assert!(c.valid());
        let dx = c.nodes.last().unwrap().position[0] - 100.0;
        assert!(
            if kind % 2 == 0 { dx > 10.0 } else { dx < -10.0 },
            "kind {kind} dx {dx}"
        );
        for pair in c.nodes.windows(2) {
            let length = (pair[1].position[0] - pair[0].position[0])
                .hypot(pair[1].position[1] - pair[0].position[1]);
            assert!(length < 3.6, "kind {kind}, length {length}");
        }
    }
}
#[test]
fn forced_nodes_do_not_cross_a_one_pixel_wall_after_constraint_projection() {
    let mut w = world();
    for y in 40..160 {
        w.set(110, y, 2);
    }
    let mut f = Fields::default();
    let flows = Flows::default();
    f.replace(vec![radial(6000.0)]).unwrap();
    let mut c = FlexibleBody::vine(100.0, 60.0, 12);
    for tick in 0..720 {
        c.step_with_forces(
            &w,
            &player(),
            tick,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
        assert!(
            c.nodes.iter().all(|n| n.position[0] < 110.0),
            "wall tunneled at tick {tick}"
        );
        assert!(c.valid());
    }
}
#[test]
fn camera_freezes_inactive_chains_and_serialization_keeps_forced_continuation() {
    let w = world();
    let mut f = Fields::default();
    let mut flows = Flows::default();
    f.replace(vec![radial(600.0)]).unwrap();
    flows.replace(vec![flow(60.0)]).unwrap();
    let mut v = Vegetation::default();
    v.chains.push(FlexibleBody::vine(100.0, 60.0, 12));
    let initial = bytes(&v.chains[0]);
    v.step_with_forces(
        &w,
        &player(),
        [1000.0; 2],
        1,
        0.0,
        ForceSources {
            fields: &f,
            flows: &flows,
        },
    );
    assert_eq!(initial, bytes(&v.chains[0]));
    assert_eq!(v.chains[0].field_queries(), 0);
    for tick in 0..240 {
        v.step_with_forces(
            &w,
            &player(),
            [0.0; 2],
            tick,
            0.0,
            ForceSources {
                fields: &f,
                flows: &flows,
            },
        );
    }
    let mut loaded: FlexibleBody = serde_json::from_slice(&bytes(&v.chains[0])).unwrap();
    assert_eq!(loaded.field_queries(), 0);
    assert!(
        !String::from_utf8(bytes(&loaded))
            .unwrap()
            .contains("forces")
    );
    for tick in 240..360 {
        for c in [&mut v.chains[0], &mut loaded] {
            c.step_with_forces(
                &w,
                &player(),
                tick,
                0.0,
                ForceSources {
                    fields: &f,
                    flows: &flows,
                },
            );
        }
        assert_eq!(bytes(&v.chains[0]), bytes(&loaded));
    }
    let mut s = Simulation::new(137);
    s.vegetation.chains.push(loaded);
    let mut snap = serde_json::to_value(Snapshot::capture(&s).unwrap()).unwrap();
    snap["vegetation"]["chains"][0]["nodes"] = serde_json::json!([]);
    let invalid: Snapshot = serde_json::from_value(snap).unwrap();
    assert!(invalid.restore().is_err());
}

#[test]
fn removed_attachment_releases_the_root_into_the_same_field_solver() {
    let mut w = world();
    let mut fields = Fields::default();
    let flows = Flows::default();
    fields
        .replace(vec![RadialSource {
            position: [180.0, 160.0],
            ..radial(600.0)
        }])
        .unwrap();
    let mut c = FlexibleBody::vine(100.0, 60.0, 12);
    for tick in 0..180 {
        c.step_with_forces(
            &w,
            &player(),
            tick,
            0.0,
            ForceSources {
                fields: &fields,
                flows: &flows,
            },
        );
    }
    assert_eq!(c.nodes[0].position, [100.0, 60.0]);
    w.set(100, 59, 0);
    for tick in 180..200 {
        c.step_with_forces(
            &w,
            &player(),
            tick,
            0.0,
            ForceSources {
                fields: &fields,
                flows: &flows,
            },
        );
    }
    assert!(!c.anchored);
    assert!(c.nodes[0].position[0] > 101.0);
    assert!(c.nodes[0].position[1] > 61.0);
    assert!(c.valid());
}
