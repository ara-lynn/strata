use strata_native::engine::{
    material::Phase,
    material_library::{MaterialDef, MaterialLibrary, PhaseTarget, SubstanceDef},
    thermal::{PhaseBoundary, ThermalDef, ThermalPhase, ThermalState, ThermalUnits},
};
fn curve_def() -> ThermalDef {
    ThermalDef {
        version: 1,
        units: ThermalUnits::ReferenceMassEnergyV1,
        reference_temperature_k: 250.0,
        phases: vec![
            ThermalPhase {
                phase: Phase::Solid,
                specific_heat: 2.0,
            },
            ThermalPhase {
                phase: Phase::Liquid,
                specific_heat: 4.0,
            },
            ThermalPhase {
                phase: Phase::Gas,
                specific_heat: 3.0,
            },
        ],
        transitions: vec![
            PhaseBoundary {
                temperature_k: 300.0,
                latent_heat: 100.0,
            },
            PhaseBoundary {
                temperature_k: 400.0,
                latent_heat: 200.0,
            },
        ],
    }
}
fn definitions() -> (Vec<SubstanceDef>, Vec<MaterialDef>) {
    let substances = vec![SubstanceDef {
        id: "sample:alpha".into(),
        phases: vec![
            PhaseTarget {
                phase: Phase::Solid,
                material: "sample:rigid".into(),
            },
            PhaseTarget {
                phase: Phase::Liquid,
                material: "sample:flow".into(),
            },
            PhaseTarget {
                phase: Phase::Gas,
                material: "sample:vapor".into(),
            },
        ],
        thermal: Some(curve_def()),
    }];
    let materials = [
        ("sample:rigid", Phase::Solid),
        ("sample:powder", Phase::Solid),
        ("sample:flow", Phase::Liquid),
        ("sample:vapor", Phase::Gas),
    ]
    .into_iter()
    .map(|(id, phase)| MaterialDef {
        id: id.into(),
        substance: "sample:alpha".into(),
        phase,
    })
    .collect();
    (substances, materials)
}
#[test]
fn synthetic_library_resolves_aliases_and_order_independently_of_game() {
    let (s, m) = definitions();
    let a = MaterialLibrary::compile(s.clone(), m.clone()).unwrap();
    let mut reversed = s;
    reversed[0].phases.reverse();
    let mut reversed_m = m;
    reversed_m.reverse();
    let b = MaterialLibrary::compile(reversed, reversed_m).unwrap();
    let substance = a.find_substance("sample:alpha").unwrap();
    let variants = a.phase_variants(substance, Phase::Solid).unwrap();
    assert_eq!(variants.len(), 2);
    for material in a.materials() {
        let x = a.find_material(&material.id).unwrap();
        let y = b.find_material(&material.id).unwrap();
        assert_eq!(x, y);
        assert_eq!(
            a.material(x).unwrap().substance,
            b.material(y).unwrap().substance
        );
    }
    let target = a
        .substance(substance)
        .unwrap()
        .phase_target(Phase::Solid)
        .unwrap();
    assert_eq!(&*a.material(target).unwrap().id, "sample:rigid");
    assert!(a.find_material("missing").is_none());
    assert!(
        a.phase_variants(substance, Phase::Plasma)
            .unwrap()
            .is_empty()
    );
}
#[test]
fn library_rejects_dangling_duplicate_and_cross_phase_references() {
    let (s, m) = definitions();
    let mut bad = m.clone();
    bad[0].substance = "unknown".into();
    assert!(MaterialLibrary::compile(s.clone(), bad).is_err());
    let mut bad = m.clone();
    bad.push(bad[0].clone());
    assert!(MaterialLibrary::compile(s.clone(), bad).is_err());
    let mut bad = s.clone();
    bad.push(bad[0].clone());
    assert!(MaterialLibrary::compile(bad, m.clone()).is_err());
    let mut bad = s.clone();
    bad[0].phases[0].material = "sample:flow".into();
    assert!(MaterialLibrary::compile(bad, m.clone()).is_err());
    let mut bad = s.clone();
    let duplicate = bad[0].phases[0].clone();
    bad[0].phases.push(duplicate);
    assert!(MaterialLibrary::compile(bad, m.clone()).is_err());
    let mut bad = m.clone();
    bad[0].phase = Phase::Plasma;
    assert!(MaterialLibrary::compile(s.clone(), bad).is_err());
    let mut bad = s;
    bad[0].thermal.as_mut().unwrap().phases.pop();
    assert!(MaterialLibrary::compile(bad, m).is_err());
}
#[test]
fn heating_spends_energy_on_latent_heat_and_cooling_reverses_it() {
    let curve = curve_def().compile().unwrap();
    let mut state = curve.at_temperature(2.0, Phase::Solid, 250.0).unwrap();
    assert_eq!(
        curve.apply_energy(&mut state, 200.0).unwrap().remaining,
        0.0
    );
    let cold = curve.sample(state).unwrap();
    assert_eq!(cold.temperature_k, 300.0);
    assert_eq!(cold.lower, Phase::Solid);
    curve.apply_energy(&mut state, 100.0).unwrap();
    let half = curve.sample(state).unwrap();
    assert_eq!(half.temperature_k, 300.0);
    assert_eq!((half.lower, half.upper), (Phase::Solid, Phase::Liquid));
    assert_eq!(half.upper_fraction, 0.5);
    curve.apply_energy(&mut state, 100.0).unwrap();
    assert_eq!(curve.sample(state).unwrap().lower, Phase::Liquid);
    curve.apply_energy(&mut state, 800.0).unwrap();
    assert_eq!(curve.sample(state).unwrap().temperature_k, 400.0);
    curve.apply_energy(&mut state, 200.0).unwrap();
    assert_eq!(curve.sample(state).unwrap().upper_fraction, 0.5);
    curve.apply_energy(&mut state, 200.0).unwrap();
    assert_eq!(curve.sample(state).unwrap().lower, Phase::Gas);
    let total = state.enthalpy();
    curve.apply_energy(&mut state, -total).unwrap();
    assert_eq!(state.enthalpy(), 0.0);
    assert_eq!(state.mass(), 2.0);
    assert_eq!(curve.sample(state).unwrap().temperature_k, 250.0);
}
#[test]
fn absolute_zero_and_rounding_leave_unaccepted_energy_with_the_caller() {
    let curve = curve_def().compile().unwrap();
    for mass in [0.1, 0.3, 1.0, 2.0, 17.3, 1024.0] {
        let mut state = curve.at_temperature(mass, Phase::Solid, 0.0).unwrap();
        let exchange = curve.apply_energy(&mut state, -10000.0).unwrap();
        assert_eq!(exchange.accepted, 0.0);
        assert_eq!(exchange.remaining, -10000.0);
        assert_eq!(curve.sample(state).unwrap().temperature_k, 0.0);
        for request in [0.1, 0.03, 1e-12, 100.0, -0.07, -100000.0] {
            let before = state.enthalpy();
            let exchange = curve.apply_energy(&mut state, request).unwrap();
            assert_eq!(state.enthalpy() - before, exchange.accepted);
            assert!(exchange.accepted.abs() <= request.abs());
            assert!(exchange.accepted == 0.0 || exchange.accepted.signum() == request.signum());
            assert!((exchange.accepted + exchange.remaining - request).abs() < 1e-9);
        }
    }
    let mut huge = ThermalState::new(1.0, 1e30).unwrap();
    let before = huge;
    let x = curve.apply_energy(&mut huge, 1e-12).unwrap();
    assert_eq!(x.accepted, 0.0);
    assert_eq!(x.remaining, 1e-12);
    assert_eq!(huge, before);
}
#[test]
fn partial_transition_round_trips_and_invalid_updates_are_atomic() {
    let curve = curve_def().compile().unwrap();
    let mut state = ThermalState::new(3.0, 450.0).unwrap();
    let saved = serde_json::to_string(&state).unwrap();
    let restored = serde_json::from_str(&saved).unwrap();
    assert_eq!(state, restored);
    assert_eq!(
        curve.sample(state).unwrap(),
        curve.sample(restored).unwrap()
    );
    let before = state;
    assert!(curve.apply_energy(&mut state, f64::NAN).is_err());
    assert_eq!(state, before);
    assert!(serde_json::from_str::<ThermalState>(r#"{"mass":0,"enthalpy":1}"#).is_err());
    assert!(
        curve
            .sample(ThermalState::new(1.0, -1000.0).unwrap())
            .is_err()
    );
    for bad in [0.0, -1.0, f64::INFINITY] {
        assert!(ThermalState::new(bad, 1.0).is_err());
    }
}
#[test]
fn thermal_schema_rejects_invalid_ranges_and_precision_collapse() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut d = curve_def();
        d.phases[0].specific_heat = bad;
        assert!(d.compile().is_err());
        let mut d = curve_def();
        d.transitions[0].latent_heat = bad;
        assert!(d.compile().is_err());
    }
    let mut d = curve_def();
    d.transitions[1].temperature_k = 299.0;
    assert!(d.compile().is_err());
    let mut d = curve_def();
    d.phases[1].phase = Phase::Solid;
    assert!(d.compile().is_err());
    let mut d = curve_def();
    d.transitions[0].latent_heat = 1e-300;
    assert!(d.compile().is_err());
}

#[test]
fn heat_budget_is_consistent_across_fixed_time_partitions() {
    let curve = curve_def().compile().unwrap();
    let mut reference: Option<(f64, f64)> = None;
    for steps in [1, 30, 60, 144] {
        let mut state = curve.at_temperature(3.0, Phase::Solid, 250.0).unwrap();
        let mut carry = 0.0;
        for _ in 0..steps {
            let x = curve
                .apply_energy(&mut state, 1351.37 / f64::from(steps) + carry)
                .unwrap();
            carry = x.remaining;
        }
        assert!((state.enthalpy() + carry - 1351.37).abs() < 1e-9);
        let sample = curve.sample(state).unwrap();
        if let Some((energy, temperature)) = reference {
            assert!((state.enthalpy() - energy).abs() < 1e-9);
            assert!((sample.temperature_k - temperature).abs() < 1e-9);
        } else {
            reference = Some((state.enthalpy(), sample.temperature_k));
        }
    }
}
#[test]
fn plasma_and_direct_sublimation_are_data_defined_phase_sequences() {
    let mut d = curve_def();
    d.phases.push(ThermalPhase {
        phase: Phase::Plasma,
        specific_heat: 1.0,
    });
    d.transitions.push(PhaseBoundary {
        temperature_k: 600.0,
        latent_heat: 500.0,
    });
    let curve = d.compile().unwrap();
    let sample = curve
        .sample(ThermalState::new(1.0, 1650.0).unwrap())
        .unwrap();
    assert_eq!((sample.lower, sample.upper), (Phase::Gas, Phase::Plasma));
    assert_eq!(sample.upper_fraction, 0.5);
    let mut d = curve_def();
    d.phases.remove(1);
    d.transitions.pop();
    assert!(d.compile().is_ok());
}

#[test]
fn thermal_versions_units_and_energy_overflow_are_rejected() {
    let mut d = curve_def();
    d.version = 2;
    assert!(d.compile().is_err());
    let mut json = serde_json::to_value(curve_def()).unwrap();
    json["units"] = "undocumented_units".into();
    assert!(serde_json::from_value::<ThermalDef>(json).is_err());
    let curve = curve_def().compile().unwrap();
    let mut state = ThermalState::new(1.0, f64::MAX).unwrap();
    let before = state;
    assert!(curve.apply_energy(&mut state, f64::MAX).is_err());
    assert_eq!(state, before);
}
