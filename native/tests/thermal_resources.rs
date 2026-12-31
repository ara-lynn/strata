use strata_native::{
    catalog,
    save::Snapshot,
    simulation::Simulation,
    terrain::AREA,
    thermal::{self, Settings},
    world::World,
};
#[test]
fn game_heat_profile_resolves_both_phases_from_the_material_catalog() {
    let settings = Settings::default();
    let curve = thermal::compiled_curve(&catalog::get(), &settings).unwrap();
    for (a, b) in curve.into_iter().zip([273.15, 2.1, 4.18, 334.0]) {
        assert!((a - b).abs() < 0.0001);
    }
    let mut invalid = settings.clone();
    invalid.solid = 3;
    assert!(thermal::compiled_curve(&catalog::get(), &invalid).is_err());
    invalid = settings.clone();
    invalid.freeze_temperature_k = 300.0;
    assert!(thermal::compiled_curve(&catalog::get(), &invalid).is_err());
    invalid = settings.clone();
    invalid.body_contact_conductance = -1.0;
    assert!(invalid.validate().is_err());
    invalid = settings;
    invalid.conductivity = f32::NAN;
    assert!(invalid.validate().is_err());
}
#[test]
fn save_retains_relative_enthalpy_ice_quantity_and_calibration() {
    let mut sim = Simulation::new(137);
    let cell = [sim.player.x as i32, sim.player.y as i32 + 25];
    assert!(sim.world.set(cell[0], cell[1], 13));
    let (key, i) = World::location(cell[0], cell[1]);
    let mut data = vec![0; AREA * 2];
    data[i] = (-42.0f32).to_bits();
    data[AREA + i] = 4096;
    sim.world.water_thermal.insert(key, data.clone());
    let snapshot = Snapshot::capture(&sim).unwrap();
    let mut value = serde_json::to_value(&snapshot).unwrap();
    let restored = snapshot.restore().unwrap();
    assert_eq!(restored.world.water_thermal.get(&key), Some(&data));
    value["thermal_mass_per_cell"] = serde_json::json!(2.0);
    assert!(
        serde_json::from_value::<Snapshot>(value)
            .unwrap()
            .restore()
            .is_err()
    );
}
#[test]
fn malformed_thermal_checkpoint_cannot_enter_the_gpu() {
    let mut data = vec![0; AREA * 2];
    assert!(thermal::validate_checkpoint(&data).is_ok());
    data[0] = f32::NAN.to_bits();
    assert!(thermal::validate_checkpoint(&data).is_err());
    data[0] = 0;
    data[AREA] = 0x80000000;
    assert!(thermal::validate_checkpoint(&data).is_err());
    assert!(thermal::validate_checkpoint(&data[..AREA]).is_err());
}
