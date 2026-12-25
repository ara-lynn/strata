use strata_native::effects::Effects;
#[test]
fn explosions_emit_bounded_finite_waves_but_bullets_do_not() {
    let mut effects = Effects::default();
    effects.impact([10.0, 20.0], 3.0);
    assert!(effects.shockwaves.is_empty());
    effects.muzzle([0.0; 2]);
    assert!(effects.shockwaves.is_empty());
    for i in 0..20 {
        effects.impact([i as f32, 20.0], 22.0);
    }
    assert_eq!(effects.shockwaves.len(), 8);
    assert_eq!(effects.shockwaves[0].position[0], 12.0);
    effects.step(0.0);
    assert_eq!(effects.shockwaves[0].age, 0.0);
    effects.step(0.1);
    assert!(
        effects
            .shockwaves
            .iter()
            .all(|w| w.age == 0.1 && w.radius > 0.0)
    );
    effects.step(0.5);
    assert!(effects.shockwaves.is_empty());
}
