use strata_native::effects::Effects;

fn record(e: &Effects, hash: &mut u64) {
    let flashes: Vec<_> = e
        .flashes
        .iter()
        .map(|f| (f.position, f.radius, f.color, f.energy, f.life))
        .collect();
    let waves: Vec<_> = e
        .shockwaves
        .iter()
        .map(|w| (w.position, w.radius, w.age, w.duration, w.strength))
        .collect();
    let smoke: Vec<_> = e.smoke_sources().map(|s| (s.position, s.flow)).collect();
    for b in serde_json::to_vec(&(
        flashes,
        waves,
        smoke,
        e.lights([0.0; 2]),
        e.lights([300.0, 0.0]),
    ))
    .unwrap()
    {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
}
fn signature() -> u64 {
    let mut e = Effects::default();
    let mut hash = 0xcbf29ce484222325u64;
    for radius in [0.0, 6.0, 6.0001, 22.0, 44.0, 100.0] {
        e.impact([40.0, 50.0], radius);
        record(&e, &mut hash);
    }
    for i in 0..80 {
        e.muzzle([i as f32 * 11.0, 70.0]);
        e.impact([50.0 + i as f32, 80.0], 22.0);
    }
    record(&e, &mut hash);
    for tick in 0..180 {
        if tick % 3 == 0 {
            e.muzzle([40.0 + tick as f32, 40.0]);
        }
        if tick % 7 == 0 {
            e.impact(
                [300.0 - tick as f32, 120.0],
                if tick % 2 == 0 { 4.0 } else { 44.0 },
            );
        }
        e.step(1.0 / 60.0);
        record(&e, &mut hash);
    }
    hash
}
#[test]
fn presets_preserve_lights_waves_smoke_culling_and_lifetime() {
    assert_eq!(signature(), 9725983331408995257);
}
#[test]
#[ignore = "manual isolated CPU timing"]
fn effect_tick_cost() {
    let mut times = Vec::new();
    for run in 0..9 {
        let mut e = Effects::default();
        let start = std::time::Instant::now();
        for tick in 0..20000 {
            if tick % 3 == 0 {
                e.muzzle([40.0, 40.0]);
            }
            if tick % 5 == 0 {
                e.impact([80.0, 80.0], 22.0);
            }
            e.step(1.0 / 60.0);
            std::hint::black_box(e.lights([0.0; 2]));
            for s in e.smoke_sources() {
                std::hint::black_box(s.position);
            }
        }
        if run > 0 {
            times.push(start.elapsed().as_secs_f64() * 1e6 / 20000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "EFFECT CPU opt1 us/tick median={:.4}, worst={:.4}",
        times[times.len() / 2],
        times.last().unwrap()
    );
}

#[test]
fn validated_reload_affects_new_emissions_without_retiming_live_effects() {
    use strata_native::effect_data::legacy;
    let mut a = Effects::default();
    a.set_presets(legacy());
    let mut reference = Effects::default();
    reference.set_presets(legacy());
    for e in [&mut a, &mut reference] {
        e.muzzle([40.0, 40.0]);
        e.impact([60.0, 60.0], 22.0);
    }
    let mut next = *legacy().data();
    next.muzzle.radius = 91.0;
    next.muzzle.flash.color = [0.2, 0.5, 1.0];
    next.muzzle.flash.duration = 0.8;
    next.impact.wave.duration = 0.9;
    next.impact.smoke.velocity = [8.0, -50.0];
    a.set_presets(next.compile().unwrap());
    for e in [&mut a, &mut reference] {
        e.step(0.01);
    }
    let mut ah = 0;
    let mut rh = 0;
    record(&a, &mut ah);
    record(&reference, &mut rh);
    assert_eq!(ah, rh, "existing effects changed after reload");
    a.muzzle([100.0, 100.0]);
    let f = a.flashes.last().unwrap();
    assert_eq!((f.radius, f.color, f.life), (91.0, [0.2, 0.5, 1.0], 0.8));
    a.impact([120.0, 100.0], 22.0);
    assert_eq!(a.shockwaves.last().unwrap().duration, 0.9);
    let smoke: Vec<_> = a.smoke_sources().collect();
    assert_eq!(smoke[0].flow, [0.0, -24.0, 0.0, 0.0]);
    assert_eq!(smoke.last().unwrap().flow, [8.0, -50.0, 0.0, 0.0]);
}
#[test]
fn invalid_effect_data_is_rejected_before_runtime() {
    use strata_native::effect_data::{EffectPresets, legacy};
    let edits: [fn(&mut EffectPresets); 7] = [
        |p| p.version = 2,
        |p| p.muzzle.flash.duration = 0.0,
        |p| p.muzzle.flash.color[0] = f32::NAN,
        |p| p.impact.wave.radius_range = [50.0, 20.0],
        |p| p.impact.wave.strength_range = [8.0, 1.0],
        |p| p.impact.smoke.velocity[0] = f32::INFINITY,
        |p| p.impact.large_radius_scale = -1.0,
    ];
    for edit in edits {
        let mut p = *legacy().data();
        edit(&mut p);
        assert!(p.compile().is_err());
    }
    assert!(EffectPresets::parse("{\"version\":1}").is_err());
}
