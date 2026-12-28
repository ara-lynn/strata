use strata_native::{
    engine::{
        fields::{Channel, Fields, RadialSource},
        flows::{FlowSource, Flows},
    },
    insects::{FlightForces, Insects, Kind},
    particle_contacts::SolidQuery,
    save::Snapshot,
    simulation::Simulation,
    world::World,
};
struct Air;
impl SolidQuery for Air {
    fn point_solid(&self, _: f32, _: f32) -> bool {
        false
    }
}
fn scene(kind: Kind) -> (World, Insects) {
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
    let mut bugs = Insects::default();
    bugs.spawn(kind, [200.0, 150.0]);
    (w, bugs)
}
fn flow(velocity: [f32; 2], position: [f32; 2]) -> Flows {
    let mut f = Flows::default();
    f.replace(vec![FlowSource {
        id: 1,
        position,
        radius: 512.0,
        velocity,
        influence: 1.0,
        owner: None,
    }])
    .unwrap();
    f
}
fn field(strength: f32, channel: Channel, position: [f32; 2]) -> Fields {
    let mut f = Fields::default();
    f.replace(vec![RadialSource {
        id: 1,
        position,
        radius: 512.0,
        core_radius: 4.0,
        strength,
        channel,
        owner: None,
    }])
    .unwrap();
    f
}
fn step(b: &mut Insects, w: &World, fields: &Fields, flows: &Flows) {
    b.step_with_forces(
        w,
        &Air,
        None,
        [0.0; 2],
        (0.0, 1.0 / 60.0),
        Some(FlightForces { fields, flows }),
    );
}
#[test]
fn flow_carries_both_species_in_both_directions_beyond_self_flight_speed() {
    let fields = Fields::default();
    for kind in [Kind::Fly, Kind::Firefly] {
        for sign in [-1.0, 1.0] {
            let (w, mut b) = scene(kind);
            let flows = flow([sign * 120.0, 0.0], [200.0, 150.0]);
            for _ in 0..90 {
                step(&mut b, &w, &fields, &flows);
            }
            let e = &b.entities[0];
            assert!(
                (e.position[0] - 200.0) * sign > 45.0,
                "{kind:?} {sign}: {:?}",
                e.position
            );
            assert!(e.field_drive[0].0 * sign > 40.0);
            assert!(
                e.velocity[0].abs() > strata_native::catalog::get().insects.species(kind).speed
            );
            assert_eq!(b.force_queries, [0, 1]);
        }
    }
}
#[test]
fn radial_sources_attract_repel_and_nonmagnetic_insects_ignore_magnets() {
    let flows = Flows::default();
    for kind in [Kind::Fly, Kind::Firefly] {
        for strength in [-600.0, 600.0] {
            let (w, mut b) = scene(kind);
            let fields = field(strength, Channel::Acceleration, [350.0, 150.0]);
            for _ in 0..60 {
                step(&mut b, &w, &fields, &flows);
            }
            assert!((b.entities[0].position[0] - 200.0) * strength > 0.0);
            assert_eq!(b.force_queries, [1, 0]);
        }
    }
    let (w, mut b) = scene(Kind::Fly);
    let mut baseline = b.clone();
    let magnetic = field(6000.0, Channel::Magnetic, [250.0, 150.0]);
    for _ in 0..60 {
        step(&mut b, &w, &magnetic, &flows);
        baseline.step(&w, &Air, None, [0.0; 2], 0.0, 1.0 / 60.0);
        assert_eq!(
            serde_json::to_value(&b).unwrap(),
            serde_json::to_value(&baseline).unwrap()
        );
        assert_eq!(b.force_queries, [0, 0]);
    }
}
#[test]
fn empty_and_remote_registries_preserve_legacy_trajectory_and_offscreen_freezes() {
    let (w, mut b) = scene(Kind::Firefly);
    let mut baseline = b.clone();
    let fields = field(6000.0, Channel::Acceleration, [4000.0, 150.0]);
    let flows = flow([120.0, 0.0], [4000.0, 150.0]);
    for _ in 0..120 {
        step(&mut b, &w, &fields, &flows);
        baseline.step(&w, &Air, None, [0.0; 2], 0.0, 1.0 / 60.0);
        assert_eq!(
            serde_json::to_value(&b).unwrap(),
            serde_json::to_value(&baseline).unwrap()
        );
        assert_eq!(b.force_queries, [0, 0]);
    }
    let fields = field(6000.0, Channel::Acceleration, [200.0, 150.0]);
    let flows = flow([120.0, 0.0], [200.0, 150.0]);
    let before = serde_json::to_value(&b).unwrap();
    for _ in 0..60 {
        b.step_with_forces(
            &w,
            &Air,
            None,
            [4000.0, 0.0],
            (0.0, 1.0 / 60.0),
            Some(FlightForces {
                fields: &fields,
                flows: &flows,
            }),
        );
        assert_eq!(b.force_queries, [0, 0]);
    }
    assert_eq!(serde_json::to_value(&b).unwrap(), before);
}
#[test]
fn collisions_cancel_normal_carry_without_turning_wind_into_vertical_speed() {
    struct Wall;
    impl SolidQuery for Wall {
        fn point_solid(&self, x: f32, _: f32) -> bool {
            (220.0..221.0).contains(&x)
        }
    }
    let (w, mut b) = scene(Kind::Fly);
    let fields = Fields::default();
    let flows = flow([2000.0, 0.0], [200.0, 150.0]);
    let mut hit = false;
    for _ in 0..120 {
        b.step_with_forces(
            &w,
            &Wall,
            None,
            [0.0; 2],
            (0.0, 1.0 / 60.0),
            Some(FlightForces {
                fields: &fields,
                flows: &flows,
            }),
        );
        let e = &b.entities[0];
        assert!(e.position[0] < 220.0);
        assert!(e.field_drive[0].0.abs() <= 240.0);
        // Drag can oppose the insect's own vertical flight, but must not
        // rotate the 240px/s horizontal carry into a vertical launch.
        assert!(e.field_drive[1].0.abs() <= 42.0);
        if (e.position[0] - 219.75).abs() < 0.001 {
            hit = true;
            assert_eq!(e.field_drive[0].0, 0.0);
        }
    }
    assert!(hit);
}
#[test]
fn removing_sources_damps_external_momentum_and_zero_dt_preserves_state() {
    let (w, mut b) = scene(Kind::Fly);
    let fields = Fields::default();
    let flows = flow([120.0, 0.0], [200.0, 150.0]);
    for _ in 0..30 {
        step(&mut b, &w, &fields, &flows);
    }
    assert!(b.entities[0].field_drive[0].0 > 20.0);
    let before = serde_json::to_value(&b).unwrap();
    b.step_with_forces(
        &w,
        &Air,
        None,
        [0.0; 2],
        (0.0, 0.0),
        Some(FlightForces {
            fields: &fields,
            flows: &flows,
        }),
    );
    assert_eq!(serde_json::to_value(&b).unwrap(), before);
    let empty = Flows::default();
    for _ in 0..300 {
        step(&mut b, &w, &fields, &empty);
    }
    assert_eq!(b.entities[0].field_drive[0].0, 0.0);
}
#[test]
fn external_velocity_roundtrips_and_old_saves_default_zero() {
    let (w, mut b) = scene(Kind::Firefly);
    let fields = Fields::default();
    let flows = flow([100.0, -20.0], [200.0, 150.0]);
    for _ in 0..20 {
        step(&mut b, &w, &fields, &flows);
    }
    let mut sim = Simulation::new(137);
    sim.world = w;
    sim.insects = b.clone();
    let mut loaded = Snapshot::capture(&sim).unwrap().restore().unwrap().insects;
    for _ in 0..60 {
        step(&mut b, &sim.world, &fields, &flows);
        step(&mut loaded, &sim.world, &fields, &flows);
    }
    assert_eq!(
        serde_json::to_value(&b).unwrap(),
        serde_json::to_value(&loaded).unwrap()
    );
    let mut json = serde_json::to_value(&b).unwrap();
    json["entities"][0]
        .as_object_mut()
        .unwrap()
        .remove("field_drive");
    let old: Insects = serde_json::from_value(json.clone()).unwrap();
    assert!(old.entities[0].field_drive.iter().all(|v| v.is_zero()));
    json["entities"][0]["field_drive"] = serde_json::json!([1e30, 0.0]);
    assert!(!serde_json::from_value::<Insects>(json).unwrap().valid());
}
#[test]
fn species_responses_are_validated_and_old_catalogs_remain_opted_out() {
    use strata_native::insects::Species;
    let old: Species = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(old.flow_response.linear_drag, 0.0);
    for v in [
        serde_json::json!({"flow_response":{"linear_drag":61}}),
        serde_json::json!({"field_response":{"magnetic":17}}),
    ] {
        assert!(!serde_json::from_value::<Species>(v).unwrap().valid());
    }
}

#[test]
fn combined_radial_and_flow_act_once_after_the_flight_command() {
    let (w, mut b) = scene(Kind::Fly);
    let mut control = b.clone();
    let fields = field(600.0, Channel::Acceleration, [350.0, 160.0]);
    let flows = flow([120.0, -10.0], [200.0, 150.0]);
    let point = b.entities[0].position;
    control.step(&w, &Air, None, [0.0; 2], 0.0, 1.0 / 60.0);
    let command = control.entities[0].velocity;
    let a = fields.acceleration(point, Default::default(), None);
    let predicted = std::array::from_fn(|i| command[i] + a[i] / 60.0);
    let medium = flows.sample(point, None);
    let delta = medium.delta_velocity(
        predicted,
        strata_native::catalog::get()
            .insects
            .fly
            .flow_response
            .linear_drag
            / 60.0,
    );
    step(&mut b, &w, &fields, &flows);
    for i in 0..2 {
        assert!((b.entities[0].velocity[i] - (predicted[i] + delta[i])).abs() < 0.0001);
        assert!(
            (b.entities[0].position[i] - (point[i] + b.entities[0].velocity[i] / 60.0)).abs()
                < 0.0001
        );
    }
    assert_eq!(b.force_queries, [1, 1]);
}
