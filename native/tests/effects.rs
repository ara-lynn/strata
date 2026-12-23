use strata_native::effects::Effects;
#[test]
fn flashes_decay_cull_and_keep_the_light_budget_bounded() {
    let mut e = Effects::default();
    e.muzzle([40.0, 40.0]);
    let first = e.lights([0.0, 0.0])[0][3];
    e.step(0.025);
    assert!(e.lights([0.0, 0.0])[0][3] < first);
    assert!(e.lights([1000.0, 1000.0]).is_empty());
    e.step(0.1);
    assert!(e.flashes.is_empty());
    for _ in 0..80 {
        e.impact([40.0, 40.0], 20.0);
    }
    assert_eq!(e.flashes.len(), 32);
    assert_eq!(e.lights([0.0, 0.0]).len(), 6);
    e.step(1.0);
    assert!(e.flashes.is_empty());
    assert_eq!(e.smoke_sources().count(), 0);
}
#[test]
fn explosion_smoke_is_cold_and_does_not_ignite_material() {
    let mut e = Effects::default();
    e.impact([30.0, 40.0], 20.0);
    let s = e.smoke_sources().next().unwrap();
    assert_eq!(s.position[3], 0.0);
    assert!(s.flow[1] < 0.0);
}
