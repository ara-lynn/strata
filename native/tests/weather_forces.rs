use strata_native::{
    engine::{
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::{FlowSource, Flows},
    },
    rain_surface::{NO_STOP, decode_sweep},
    weather::{Drop, Weather},
    world::World,
};
fn scene(vy: f32) -> (World, Weather) {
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
    let drop: Drop =
        serde_json::from_value(serde_json::json!({"x":200.5,"y":80.5,"vx":0.0,"vy":vy,"life":3.0}))
            .unwrap();
    (
        w,
        Weather {
            enabled: false,
            drops: vec![drop],
            ..Default::default()
        },
    )
}
fn flow(v: [f32; 2], pos: [f32; 2]) -> Flows {
    let mut f = Flows::default();
    f.replace(vec![FlowSource {
        id: 1,
        position: pos,
        radius: 512.0,
        velocity: v,
        influence: 1.0,
        owner: None,
    }])
    .unwrap();
    f
}
fn field(strength: f32, channel: Channel, pos: [f32; 2]) -> Fields {
    let mut f = Fields::default();
    f.replace(vec![RadialSource {
        id: 1,
        position: pos,
        radius: 512.0,
        core_radius: 4.0,
        strength,
        channel,
        owner: None,
    }])
    .unwrap();
    f
}
fn step(w: &World, r: &mut Weather, f: &Fields, u: &Flows, t: u64, p: &mut Vec<[i32; 4]>) {
    r.step_with_forces(
        w,
        |_, _| false,
        [0.0; 2],
        (t, 0.0),
        p,
        Some(ForceSources {
            fields: f,
            flows: u,
        }),
    );
}
#[test]
fn wind_steers_fast_rain_and_slow_drips_in_both_directions() {
    for vy in [8.0, 180.0] {
        for sign in [-1.0, 1.0] {
            let (w, mut r) = scene(vy);
            let f = Fields::default();
            let u = flow([sign * 120.0, 0.0], [200.0, 80.0]);
            for t in 1..=30 {
                step(&w, &mut r, &f, &u, t, &mut vec![]);
            }
            assert_eq!(r.drops.len(), 1);
            assert!((r.drops[0].x - 200.5) * sign > 20.0);
            assert_eq!(r.surface.force_queries, [0, 1]);
            assert!(!r.wet_cells.is_empty());
        }
    }
}
#[test]
fn radial_acceleration_attracts_repels_and_can_lift_a_drop() {
    for strength in [-6000.0, 6000.0] {
        let (w, mut r) = scene(8.0);
        let f = field(strength, Channel::Acceleration, [350.0, 80.5]);
        let u = Flows::default();
        for t in 1..=15 {
            step(&w, &mut r, &f, &u, t, &mut vec![]);
        }
        assert!((r.drops[0].x - 200.5) * strength > 0.0);
    }
    let (w, mut r) = scene(8.0);
    let f = field(6000.0, Channel::Acceleration, [200.5, 10.0]);
    for t in 1..=10 {
        step(&w, &mut r, &f, &Flows::default(), t, &mut vec![]);
    }
    assert!(r.drops[0].y < 80.5);
}
#[test]
fn remote_and_irrelevant_sources_preserve_legacy_rain_bit_for_bit() {
    for (magnetic, pos) in [(true, [200.0, 80.0]), (false, [4000.0, 80.0])] {
        let (w, mut r) = scene(180.0);
        let mut control = r.clone();
        let f = field(
            6000.0,
            if magnetic {
                Channel::Magnetic
            } else {
                Channel::Acceleration
            },
            pos,
        );
        let u = flow([120.0, 0.0], [4000.0, 80.0]);
        for t in 1..=30 {
            step(&w, &mut r, &f, &u, t, &mut vec![]);
            control.step(&w, [0.0; 2], t, 0.0, &mut vec![]);
            assert_eq!(
                serde_json::to_value(&r).unwrap(),
                serde_json::to_value(&control).unwrap()
            );
            assert_eq!(r.surface.force_queries, [0, 0]);
        }
    }
}
#[test]
fn diagonal_sweep_hits_a_thin_wall_and_injects_exactly_one_drop() {
    let (mut w, mut r) = scene(180.0);
    for y in 0..300 {
        w.set(210, y, 2);
    }
    let f = Fields::default();
    let u = flow([2000.0, 0.0], [200.0, 80.0]);
    let mut p = vec![];
    for t in 1..=20 {
        step(&w, &mut r, &f, &u, t, &mut p);
    }
    assert!(r.drops.is_empty());
    assert_eq!(p.len(), 1);
    assert_eq!(p[0][3], 256);
    assert!(p[0][0] < 210);
}
#[test]
fn water_surface_receives_one_drop_from_an_altered_trajectory() {
    let (mut w, mut r) = scene(220.0);
    for x in 0..512 {
        let (k, i) = World::location(x, 90);
        w.chunks.get_mut(&k).unwrap().water[i] = 1.0;
    }
    let f = Fields::default();
    let u = flow([120.0, 0.0], [200.0, 80.0]);
    let mut p = vec![];
    for t in 1..=10 {
        step(&w, &mut r, &f, &u, t, &mut p);
    }
    assert!(r.drops.is_empty());
    assert_eq!(p.len(), 1);
    assert_eq!(p[0][1], 90);
    assert_eq!(p[0][3], 256);
    assert_eq!(r.surface.impacts, 1);
}
#[test]
fn gpu_forecast_waits_on_direction_change_and_never_uses_cpu_water() {
    let (mut w, mut r) = scene(180.0);
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
        c.water.fill(1.0);
    }
    let f = Fields::default();
    let mut u = flow([2000.0, 0.0], [200.0, 80.0]);
    let mut p = vec![];
    step(&w, &mut r, &f, &u, 1, &mut p);
    assert_eq!(r.drops[0].x, 200.5);
    assert!(p.is_empty());
    let request = r.surface.probes[0];
    assert_eq!(request[3] & 255, 9);
    r.surface
        .feedback_sweep(request, false, [0.0; 2], NO_STOP, 1);
    step(&w, &mut r, &f, &u, 2, &mut p);
    assert!(r.drops[0].x > 200.5);
    assert!(p.is_empty());
    let before = r.drops[0].x;
    u = flow([-2000.0, 0.0], [200.0, 80.0]);
    step(&w, &mut r, &f, &u, 3, &mut p);
    assert_eq!(r.drops[0].x, before);
    assert_eq!(r.surface.forecast_waits, 1);
    let request = r.surface.probes[0];
    let [a, b] = decode_sweep(request);
    assert!(b[0] < a[0]);
    r.surface
        .feedback_sweep(request, false, [0.0; 2], NO_STOP, 3);
    step(&w, &mut r, &f, &u, 4, &mut p);
    assert!(r.drops[0].x < before);
    assert!(p.is_empty());
}

#[test]
fn forced_motion_survives_serialization_without_serializing_gpu_forecasts() {
    let (w, mut r) = scene(8.0);
    let f = Fields::default();
    let u = flow([120.0, 0.0], [200.0, 80.0]);
    for t in 1..=10 {
        step(&w, &mut r, &f, &u, t, &mut vec![]);
    }
    let value = serde_json::to_value(&r).unwrap();
    assert_eq!(value["drops"][0]["forced"], true);
    assert!(value.get("surface").is_none());
    let mut loaded: Weather = serde_json::from_value(value).unwrap();
    loaded.reset_transient();
    for t in 11..=30 {
        step(&w, &mut r, &f, &u, t, &mut vec![]);
        step(&w, &mut loaded, &f, &u, t, &mut vec![]);
    }
    assert_eq!(
        serde_json::to_value(&r).unwrap(),
        serde_json::to_value(&loaded).unwrap()
    );
}

#[test]
fn entering_a_gpu_owned_chunk_requests_authority_before_crossing() {
    let (mut w, mut r) = scene(0.0);
    r.drops[0] = serde_json::from_value(
        serde_json::json!({"x":127.5,"y":80.5,"vx":240.0,"vy":0.0,"life":3.0,"forced":true}),
    )
    .unwrap();
    w.chunks.get_mut(&(1, 0)).unwrap().water_on_gpu = true;
    let f = Fields::default();
    let u = Flows::default();
    let mut p = vec![];
    step(&w, &mut r, &f, &u, 1, &mut p);
    assert_eq!(r.drops[0].x, 127.5);
    assert_eq!(r.surface.probes.len(), 1);
    let request = r.surface.probes[0];
    let stop = strata_native::rain_surface::encode_stop(request, [129, 80]);
    r.surface
        .feedback_sweep(request, true, [129.5, 80.0], stop, 1);
    step(&w, &mut r, &f, &u, 2, &mut p);
    assert!(r.drops.is_empty());
    assert_eq!(p, vec![[129, 80, 0, 256]]);
}
