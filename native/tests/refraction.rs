use strata_native::{
    effect_data::{EffectPresets, legacy},
    engine::refraction::{Batch, MAX_WAKES, Profile, Source, Wake},
};
fn profile() -> Profile {
    legacy().data().motion_air
}
fn source(speed: f32) -> Source {
    Source {
        center: [150.0, 140.0],
        velocity: [speed, 0.0],
        half_size: [8.0, 8.0],
        rotation: [1.0, 0.0],
        phase: 1.0,
    }
}
fn offer(b: &mut Batch, p: &Profile, s: Source) {
    b.offer(p, s, [0.0; 2], [400.0, 300.0]);
}
#[test]
fn idle_small_disabled_and_distant_sources_do_not_cost_a_shader_entry() {
    let p = profile();
    let mut b = Batch::default();
    for speed in [0.0, 30.0, p.min_speed] {
        offer(&mut b, &p, source(speed));
    }
    assert_eq!(b.count, 0);
    let mut s = source(800.0);
    s.half_size = [0.5; 2];
    offer(&mut b, &p, s);
    assert_eq!(b.count, 0);
    let mut s = source(800.0);
    s.center = [5000.0; 2];
    offer(&mut b, &p, s);
    assert_eq!(b.count, 0);
    let mut p = p;
    p.strength = 0.0;
    offer(&mut b, &p, source(800.0));
    assert_eq!(b.count, 0);
}
#[test]
fn pressure_scales_with_speed_size_and_remains_bounded() {
    let p = profile();
    let mut a = Batch::default();
    let mut b = Batch::default();
    offer(&mut a, &p, source(250.0));
    offer(&mut b, &p, source(520.0));
    assert!(b.wakes[0].flow[2] > a.wakes[0].flow[2]);
    assert!(b.wakes[0].position[3] > a.wakes[0].position[3]);
    let mut s = source(2000.0);
    s.half_size = [100.0; 2];
    offer(&mut b, &p, s);
    assert!(b.wakes[1].flow[2] <= 6.0);
    assert!(b.wakes[1].position[3] <= p.max_length);
    assert_eq!(std::mem::size_of::<Wake>(), 48);
    assert!((b.wakes[0].flow[0] - 1.0).abs() < 0.0001);
}
#[test]
fn budget_keeps_strongest_candidates_deterministically_without_overflow() {
    let p = profile();
    let mut a = Batch::default();
    let mut b = Batch::default();
    for n in 0..100 {
        let mut s = source(200.0 + n as f32 * 6.0);
        s.center[0] = 100.0 + n as f32;
        offer(&mut a, &p, s);
        offer(&mut b, &p, s);
    }
    assert_eq!(a.count, MAX_WAKES);
    assert_eq!(a.wakes, b.wakes);
    assert!(a.wakes.iter().all(|w| w.flow[2] > 0.0));
}
#[test]
fn camera_offset_changes_only_screen_position_and_invalid_inputs_are_ignored() {
    let p = profile();
    let mut a = Batch::default();
    let mut b = Batch::default();
    offer(&mut a, &p, source(520.0));
    b.offer(&p, source(520.0), [40.0, 20.0], [400.0, 300.0]);
    assert_eq!(a.wakes[0].position[0] - 40.0, b.wakes[0].position[0]);
    assert_eq!(a.wakes[0].flow, b.wakes[0].flow);
    let mut bad = source(f32::NAN);
    offer(&mut b, &p, bad);
    bad = source(520.0);
    bad.rotation = [0.0; 2];
    offer(&mut b, &p, bad);
    assert_eq!(b.count, 1);
}
#[test]
fn game_recipe_is_optional_complete_validated_and_can_be_disabled() {
    let text = include_str!("../../games/strata/effects.json");
    let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
    v.as_object_mut().unwrap().remove("motion_air");
    assert_eq!(
        EffectPresets::parse(&v.to_string())
            .unwrap()
            .data()
            .motion_air,
        profile()
    );
    v["motion_air"] = serde_json::json!({"strength":3});
    assert!(EffectPresets::parse(&v.to_string()).is_err());
    v["motion_air"] = serde_json::to_value(profile()).unwrap();
    v["motion_air"]["full_speed"] = 100.into();
    assert!(EffectPresets::parse(&v.to_string()).is_err());
    v["motion_air"] = serde_json::to_value(profile()).unwrap();
    v["motion_air"]["strength"] = 0.into();
    assert!(EffectPresets::parse(&v.to_string()).is_ok());
    let mut p = profile();
    p.radius_padding = 0.0;
    p.radius_scale = 0.0;
    assert!(!p.valid());
}
