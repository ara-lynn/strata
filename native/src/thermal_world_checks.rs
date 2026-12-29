//! Isolated world-cell acceptance lab. JavaScript only presents recorded Rust frames.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;
use strata_native::{
    catalog,
    engine::material::Phase,
    material_thermal::{CellStatus, CellThermalModel, PinnedThermalCell},
    terrain::{AREA, Chunk},
    world::World,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lab {
    solid: u8,
    liquid: u8,
    mass_per_cell: f64,
    water_fill_per_cell: f32,
    initial_temperature_k: f64,
    heat_power: f64,
    cooling_power: f64,
}
#[derive(Serialize)]
struct Pixel {
    solid: bool,
    water: f32,
    fraction: f64,
    temperature: f64,
}
#[derive(Serialize)]
struct Frame {
    tick: u32,
    mass: f64,
    enthalpy: f64,
    pixels: Vec<Pixel>,
}
pub fn run(report: Option<&Path>) -> Result<()> {
    let lab: Lab =
        serde_json::from_str(include_str!("../../games/strata/demos/thermal-cell.json"))?;
    ensure!(
        lab.heat_power.is_finite()
            && lab.heat_power > 0.0
            && lab.cooling_power.is_finite()
            && lab.cooling_power > 0.0,
        "invalid lab heat sources"
    );
    let catalog = catalog::get();
    let library = catalog.material_library();
    let material = |id| {
        library
            .material(catalog.material_index(id).unwrap())
            .unwrap()
    };
    let water = material(lab.liquid);
    ensure!(
        material(lab.solid).substance == water.substance
            && material(lab.solid).phase == Phase::Solid
            && water.phase == Phase::Liquid,
        "lab substance mismatch"
    );
    let curve = library
        .substance(water.substance)
        .unwrap()
        .thermal
        .clone()
        .ok_or_else(|| anyhow::anyhow!("lab thermal model missing"))?;
    let model =
        CellThermalModel::new(curve, lab.solid, lab.mass_per_cell, lab.water_fill_per_cell)?;
    let mut world = World::new(137);
    for x in 0..2 {
        world.chunks.insert(
            (x, 0),
            Chunk {
                may_have_lava: false,
                cells: vec![0; AREA],
                background: vec![0; AREA],
                water: vec![0.0; AREA],
                anchors: vec![0; AREA],
                dirty: false,
                modified: false,
                water_on_gpu: false,
                collision_revision: [0; 16],
            },
        );
    }
    let mut cells = Vec::with_capacity(48);
    for y in 0..6 {
        for x in 0..8 {
            let position = [124 + x, 12 + y];
            ensure!(
                world.set(position[0], position[1], lab.solid),
                "lab cell missing"
            );
            cells.push(PinnedThermalCell::bind(
                &world,
                position,
                &model,
                lab.initial_temperature_k,
            )?);
        }
    }
    let initial: Vec<_> = cells.iter().map(|c| c.state()).collect();
    // Ownership refusal must return the full budget before touching CPU checkpoints.
    world.chunks.get_mut(&(0, 0)).unwrap().water_on_gpu = true;
    let refused = cells[0].exchange(&mut world, 100.0)?;
    ensure!(
        refused.status == CellStatus::GpuOwned
            && refused.energy.accepted == 0.0
            && refused.energy.remaining == 100.0
            && cells[0].state() == initial[0],
        "ownership transaction failed"
    );
    world.chunks.get_mut(&(0, 0)).unwrap().water_on_gpu = false;
    let mut frames = Vec::with_capacity(101);
    let mut heat_balance = 0.0;
    let initial_energy: f64 = initial.iter().map(|s| s.enthalpy()).sum();
    let mut plateau_seen = false;
    for tick in 0..=300 {
        if tick > 0 {
            for (i, cell) in cells.iter_mut().enumerate() {
                let requested = if tick <= 120 {
                    lab.heat_power * (1.0 + 0.3 * (i % 8) as f64 / 7.0) / 60.0
                } else {
                    -(lab.cooling_power * (1.0 + 0.2 * (i / 8) as f64 / 5.0) / 60.0)
                        .min((cell.state().enthalpy() - initial[i].enthalpy()).max(0.0))
                };
                let result = cell.exchange(&mut world, requested)?;
                ensure!(result.status == CellStatus::Applied, "lab transfer blocked");
                ensure!(
                    (result.energy.accepted + result.energy.remaining - requested).abs() < 1e-9,
                    "heat budget lost"
                );
                heat_balance += result.energy.accepted;
            }
        }
        let mass: f64 = cells.iter().map(|c| c.state().mass()).sum();
        let enthalpy: f64 = cells.iter().map(|c| c.state().enthalpy()).sum();
        ensure!(
            (mass - 48.0 * lab.mass_per_cell).abs() < 1e-9
                && (enthalpy - initial_energy - heat_balance).abs() < 1e-7,
            "lab conservation failed"
        );
        let mut pixels = Vec::with_capacity(48);
        for (i, cell) in cells.iter().enumerate() {
            let sample = cell.sample()?;
            let fraction = if sample.lower == sample.upper {
                f64::from(sample.lower == Phase::Liquid)
            } else {
                sample.upper_fraction
            };
            if fraction > 0.0 && fraction < 1.0 {
                ensure!(
                    (sample.temperature_k - 273.15).abs() < 1e-9,
                    "latent plateau missing"
                );
                plateau_seen = true;
            }
            let position = [124 + (i % 8) as i32, 12 + (i / 8) as i32];
            let (key, index) = World::location(position[0], position[1]);
            let chunk = world.chunks.get(&key).unwrap();
            let solid = chunk.cells[index] == lab.solid;
            ensure!(
                (solid && chunk.water[index] == 0.0)
                    || (chunk.cells[index] == 0 && chunk.water[index] == lab.water_fill_per_cell),
                "world carrier quantity mismatch"
            );
            pixels.push(Pixel {
                solid,
                water: chunk.water[index],
                fraction,
                temperature: sample.temperature_k - 273.15,
            });
        }
        if tick == 120 {
            ensure!(pixels.iter().all(|p| !p.solid), "not all ice melted");
        }
        if tick % 3 == 0 {
            frames.push(Frame {
                tick,
                mass,
                enthalpy,
                pixels,
            });
        }
    }
    ensure!(
        plateau_seen
            && cells
                .iter()
                .zip(&initial)
                .all(|(c, &s)| c.state() == s && c.carrier() == Phase::Solid),
        "reverse transition did not restore initial state"
    );
    if let Some(path) = report {
        let data = serde_json::to_string(&frames)?;
        let html = include_str!("thermal_world_report.html").replace("__FRAMES__", &data);
        std::fs::write(path, html)?;
        println!("THERMAL WORLD REPORT: {}", path.display());
    }
    println!(
        "THERMAL WORLD PASS: 48 real cells across x=128; 300 fixed ticks; latent plateau; mass/energy budgets; melt/freeze; GPU ownership refusal. Isolated CPU lab, no liquid transport or gameplay scheduling."
    );
    Ok(())
}
