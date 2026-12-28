use strata_native::engine::{
    fields::{Channel, Fields, MAX_SOURCES, RadialSource},
    material::{FieldResponse, Phase},
};
fn source(id: u32, x: f32, channel: Channel) -> RadialSource {
    RadialSource {
        id,
        position: [x, 0.0],
        radius: 64.0,
        core_radius: 4.0,
        strength: 100.0,
        channel,
        owner: None,
    }
}
#[test]
fn smooth_finite_attraction_repulsion_and_selective_response() {
    let mut f = Fields::default();
    let s = source(1, 0.0, Channel::Magnetic);
    f.replace(vec![s]).unwrap();
    let yes = FieldResponse { magnetic: 1.0 };
    assert_eq!(
        f.acceleration([-8.0, 0.0], FieldResponse::default(), None),
        [0.0; 2]
    );
    assert_eq!(f.acceleration([0.0; 2], yes, None), [0.0; 2]);
    let a = f.acceleration([-8.0, 0.0], yes, None);
    assert!(a[0] > 90.0 && a[1] == 0.0);
    let half = f.acceleration([-8.0, 0.0], FieldResponse { magnetic: 0.5 }, None);
    assert_eq!(half, a.map(|v| v * 0.5));
    assert!(f.acceleration([0.00001, 0.0], yes, None)[0].abs() < 0.01);
    assert!(f.acceleration([63.999, 0.0], yes, None)[0].abs() < 0.00001);
    assert_eq!(f.acceleration([64.0, 0.0], yes, None), [0.0; 2]);
    f.replace(vec![RadialSource {
        strength: -s.strength,
        ..s
    }])
    .unwrap();
    assert_eq!(f.acceleration([-8.0, 0.0], yes, None), a.map(|v| -v));
}
#[test]
fn spatial_queries_match_full_reference_including_negative_bin_boundaries() {
    let sources: Vec<_> = (1..=60)
        .map(|i| RadialSource {
            position: [
                (i % 10) as f32 * 71.0 - 350.0,
                (i / 10) as f32 * 91.0 - 200.0,
            ],
            ..source(i, 0.0, Channel::Acceleration)
        })
        .collect();
    let mut f = Fields::default();
    f.replace(sources.clone()).unwrap();
    for x in -9..=9 {
        for y in -8..=8 {
            let p = [x as f32 * 32.0 - 0.001, y as f32 * 32.0 + 0.001];
            let expected = sources.iter().fold([0.0, 0.0], |mut sum, s| {
                let a = s.sample(p, FieldResponse::default(), None);
                sum[0] += a[0];
                sum[1] += a[1];
                sum
            });
            assert_eq!(f.acceleration(p, FieldResponse::default(), None), expected);
            assert!(f.candidate_count(p, FieldResponse::default()) < sources.len());
        }
    }
}
#[test]
fn stable_order_owner_exclusion_resultant_bound_and_noop_revision() {
    let mut f = Fields::default();
    let mut sources = vec![
        source(3, 5.0, Channel::Acceleration),
        source(1, 4.0, Channel::Acceleration),
        source(2, 3.0, Channel::Acceleration),
    ];
    sources[0].owner = Some(99);
    f.replace(sources.clone()).unwrap();
    let a = f.acceleration([0.0; 2], FieldResponse::default(), None);
    let revision = f.revision();
    sources.reverse();
    f.replace(sources).unwrap();
    assert_eq!(f.revision(), revision);
    assert_eq!(f.acceleration([0.0; 2], FieldResponse::default(), None), a);
    assert!(f.acceleration([0.0; 2], FieldResponse::default(), Some(99))[0] < a[0]);
    f.replace(
        (1..=10)
            .map(|id| RadialSource {
                strength: 6000.0,
                ..source(id, 8.0, Channel::Acceleration)
            })
            .collect(),
    )
    .unwrap();
    assert!((f.acceleration([0.0; 2], FieldResponse::default(), None)[0] - 6000.0).abs() < 0.001);
}
#[test]
fn invalid_or_over_budget_replacement_is_atomic() {
    let mut f = Fields::default();
    let good = source(1, 0.0, Channel::Acceleration);
    f.replace(vec![good]).unwrap();
    for bad in [
        RadialSource { id: 0, ..good },
        RadialSource {
            radius: 0.0,
            ..good
        },
        RadialSource {
            core_radius: f32::MIN_POSITIVE,
            ..good
        },
        RadialSource {
            strength: f32::NAN,
            ..good
        },
        RadialSource {
            core_radius: 65.0,
            ..good
        },
        RadialSource {
            position: [f32::INFINITY, 0.0],
            ..good
        },
    ] {
        assert!(f.replace(vec![bad]).is_err());
        assert_eq!(f.sources(), &[good]);
        assert_eq!(f.revision(), 1);
    }
    assert!(f.replace(vec![good, good]).is_err());
    assert!(
        f.replace(
            (1..=MAX_SOURCES as u32 + 1)
                .map(|id| source(id, 0.0, Channel::Acceleration))
                .collect()
        )
        .is_err()
    );
    assert!(
        f.replace(
            (1..=128)
                .map(|id| RadialSource {
                    radius: 1024.0,
                    ..source(id, id as f32 * 3000.0, Channel::Acceleration)
                })
                .collect()
        )
        .is_err()
    );
    assert_eq!(f.sources(), &[good]);
}
#[test]
fn empty_and_irrelevant_channels_skip_queries_and_phase_is_not_response() {
    let mut f = Fields::default();
    assert!(f.is_empty());
    assert_eq!(f.index_size(), (0, 0));
    f.replace(vec![source(1, 0.0, Channel::Magnetic)]).unwrap();
    assert!(!f.may_affect(FieldResponse::default()));
    assert_eq!(f.candidate_count([0.0; 2], FieldResponse::default()), 0);
    assert!(f.may_affect(FieldResponse { magnetic: 0.1 }));
    for phase in [Phase::Solid, Phase::Liquid, Phase::Gas, Phase::Plasma] {
        assert_eq!(
            serde_json::from_str::<Phase>(&serde_json::to_string(&phase).unwrap()).unwrap(),
            phase
        );
    }
    assert!(!FieldResponse { magnetic: -1.0 }.valid());
    assert!(!FieldResponse { magnetic: f32::NAN }.valid());
}

#[test]
fn composition_summary_is_mass_weighted_and_supports_incremental_removal() {
    use strata_native::engine::material::ResponseMass;
    let mut c = ResponseMass::default();
    c.add(3.0, FieldResponse { magnetic: 1.0 });
    c.add(1.0, FieldResponse::default());
    assert_eq!(c.response().magnetic, 0.75);
    c.add(-2.0, FieldResponse { magnetic: 1.0 });
    assert_eq!(c.response().magnetic, 0.5);
}

#[test]
fn coincident_sources_share_kernel_but_keep_channel_and_owner_semantics() {
    let mut fields = Fields::default();
    let sources: Vec<_> = (1..=128)
        .map(|id| RadialSource {
            strength: 10.0,
            ..source(id, 0.0, Channel::Acceleration)
        })
        .collect();
    fields.replace(sources.clone()).unwrap();
    assert_eq!(fields.sources().len(), 128);
    assert_eq!(fields.compiled_count(), 1);
    for x in [-50.0, -5.0, 0.0, 7.0, 63.0] {
        let p = [x, 1.0];
        let expected = sources
            .iter()
            .map(|s| s.sample(p, FieldResponse::default(), None)[0])
            .sum::<f32>();
        let actual = fields.acceleration(p, FieldResponse::default(), None)[0];
        assert!((expected - actual).abs() <= 0.001 + expected.abs() * 0.00001);
    }
    fields
        .replace(vec![
            source(1, 0.0, Channel::Acceleration),
            RadialSource {
                owner: Some(5),
                ..source(2, 0.0, Channel::Acceleration)
            },
            source(3, 0.0, Channel::Magnetic),
        ])
        .unwrap();
    assert_eq!(fields.compiled_count(), 3);
    let yes = FieldResponse { magnetic: 1.0 };
    let a = fields.acceleration([8.0, 0.0], yes, Some(5));
    let b = fields.acceleration([8.0, 0.0], yes, None);
    assert!(a[0].abs() < b[0].abs());
}

#[test]
fn region_rejection_respects_channel_owner_distance_and_cancellation() {
    let mut f = Fields::default();
    let s = source(1, 0.0, Channel::Magnetic);
    let response = FieldResponse { magnetic: 1.0 };
    f.replace(vec![RadialSource {
        owner: Some(7),
        ..s
    }])
    .unwrap();
    assert!(!f.intersects_circle([0.0; 2], 1.0, FieldResponse::default(), None));
    assert!(!f.intersects_circle([0.0; 2], 1.0, response, Some(7)));
    assert!(!f.intersects_circle([100.0, 0.0], 1.0, response, None));
    assert!(f.intersects_circle([65.0, 0.0], 1.0, response, None));
    f.replace(vec![
        s,
        RadialSource {
            id: 2,
            strength: -s.strength,
            ..s
        },
    ])
    .unwrap();
    assert!(!f.intersects_circle([0.0; 2], 100.0, response, None));
}
