//! Headless demonstration of the compiled library and optional thermal kernel.
use anyhow::{Result, ensure};
use strata_native::{catalog, engine::material::Phase};
pub fn run() -> Result<()> {
    let catalog = catalog::get();
    let library = catalog.material_library();
    let water = library
        .material(catalog.material_index(255).unwrap())
        .unwrap();
    let substance = library.substance(water.substance).unwrap();
    let curve = substance
        .thermal
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("water thermal profile missing"))?;
    let mut state = curve.at_temperature(2.0, Phase::Solid, 253.15)?;
    curve.apply_energy(&mut state, 84.0)?;
    curve.apply_energy(&mut state, 334.0)?;
    let sample = curve.sample(state)?;
    ensure!(
        (sample.temperature_k - 273.15).abs() < 1e-9 && (sample.upper_fraction - 0.5).abs() < 1e-9,
        "latent heat not respected"
    );
    println!(
        "MATERIAL THERMAL: mass={} MU, temperature={:.2} K, liquid fraction={:.3}",
        state.mass(),
        sample.temperature_k,
        sample.upper_fraction
    );
    let saved = serde_json::to_vec(&state)?;
    let restored = serde_json::from_slice(&saved)?;
    ensure!(
        state == restored,
        "thermal partial state did not round-trip"
    );
    curve.apply_energy(&mut state, 334.0)?;
    curve.apply_energy(&mut state, 167.2)?;
    ensure!(
        (curve.sample(state)?.temperature_k - 293.15).abs() < 1e-9,
        "liquid did not heat"
    );
    let cooling = state.enthalpy() + 84.0;
    curve.apply_energy(&mut state, -cooling)?;
    ensure!(
        (curve.sample(state)?.temperature_k - 253.15).abs() < 1e-9 && state.mass() == 2.0,
        "reverse transition failed"
    );
    for id in [13, 21] {
        ensure!(
            library
                .material(catalog.material_index(id).unwrap())
                .unwrap()
                .substance
                == water.substance,
            "water phase alias mismatch"
        );
    }
    println!(
        "MATERIAL MODEL PASS: {} substances / {} profiles, ice/snow/water aliases, latent plateau, heating/cooling, partial-state save, immutable hot tables; world thermal adapter not enabled",
        library.substances().len(),
        library.materials().len()
    );
    Ok(())
}
