//! First world adapter: a pinned thermal carrier in an isolated, CPU-owned cell.
//! Not scheduled by Simulation: transport and GPU acknowledgements must precede
//! enabling this adapter in a moving world. No state is allocated for other cells.
use crate::{
    engine::{
        material::Phase,
        thermal::{EnergyExchange, ThermalCurve, ThermalSample, ThermalState},
    },
    world::World,
};
use anyhow::{Result, ensure};

/// Explicit calibration, independent of legacy density or snow melt ratios.
pub struct CellThermalModel {
    curve: ThermalCurve,
    solid: u8,
    mass: f64,
    liquid_fill: f32,
}
impl CellThermalModel {
    pub fn new(curve: ThermalCurve, solid: u8, mass: f64, liquid_fill: f32) -> Result<Self> {
        ensure!(
            solid != 0 && crate::reactive_liquids::solid_material(solid),
            "invalid solid carrier"
        );
        ensure!(mass.is_finite() && mass > 0.0, "invalid carrier mass");
        ensure!(
            liquid_fill.is_finite()
                && liquid_fill > 0.0
                && liquid_fill <= 1.0
                && (liquid_fill * 4096.0).fract() == 0.0,
            "unrepresentable liquid quantity"
        );
        ensure!(
            curve.phases().eq([Phase::Solid, Phase::Liquid]),
            "cell adapter requires solid/liquid phases"
        );
        Ok(Self {
            curve,
            solid,
            mass,
            liquid_fill,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellStatus {
    Applied,
    Unavailable,
    GpuOwned,
    CarrierChanged,
}
#[derive(Clone, Copy, Debug)]
pub struct CellExchange {
    pub energy: EnergyExchange,
    pub status: CellStatus,
}
/// One component per explicitly activated carrier, with a borrowed compiled model.
/// The caller must keep this as the sole component for that cell and must not run
/// material transport in its domain. This type is not a streaming identity/lease.
/// A partially transformed mixture retains its carrier until transition completion;
/// its latent fraction is held here, not duplicated as free liquid in the world.
pub struct PinnedThermalCell<'a> {
    model: &'a CellThermalModel,
    cell: [i32; 2],
    state: ThermalState,
    carrier: Phase,
}
impl<'a> PinnedThermalCell<'a> {
    pub fn bind(
        world: &World,
        cell: [i32; 2],
        model: &'a CellThermalModel,
        temperature_k: f64,
    ) -> Result<Self> {
        ensure!(
            (0..crate::terrain::WIDTH).contains(&cell[0])
                && (0..crate::terrain::HEIGHT).contains(&cell[1]),
            "carrier outside world"
        );
        let (key, index) = World::location(cell[0], cell[1]);
        ensure!(world.get(cell[0], cell[1]).is_some(), "unavailable carrier");
        let chunk = world
            .chunks
            .get(&key)
            .ok_or_else(|| anyhow::anyhow!("unavailable carrier"))?;
        ensure!(!chunk.water_on_gpu, "GPU owns carrier");
        let carrier = if chunk.cells[index] == model.solid && chunk.water[index] == 0.0 {
            Phase::Solid
        } else {
            ensure!(
                chunk.cells[index] == 0 && chunk.water[index] == model.liquid_fill,
                "carrier quantity mismatch"
            );
            Phase::Liquid
        };
        let state = model
            .curve
            .at_temperature(model.mass, carrier, temperature_k)?;
        Ok(Self {
            model,
            cell,
            state,
            carrier,
        })
    }
    pub fn state(&self) -> ThermalState {
        self.state
    }
    pub fn sample(&self) -> Result<ThermalSample> {
        self.model.curve.sample(self.state)
    }
    pub fn carrier(&self) -> Phase {
        self.carrier
    }

    /// Validate ownership and reserve the same cell before committing either side.
    /// All error/blocked paths retain the original energy and original world.
    pub fn exchange(&mut self, world: &mut World, requested: f64) -> Result<CellExchange> {
        ensure!(requested.is_finite(), "invalid heat request");
        let blocked = |status| CellExchange {
            energy: EnergyExchange {
                accepted: 0.0,
                remaining: requested,
            },
            status,
        };
        let (key, index) = World::location(self.cell[0], self.cell[1]);
        let Some(chunk) = world.chunks.get(&key) else {
            return Ok(blocked(CellStatus::Unavailable));
        };
        if chunk.water_on_gpu {
            return Ok(blocked(CellStatus::GpuOwned));
        }
        let expected = match self.carrier {
            Phase::Solid => chunk.cells[index] == self.model.solid && chunk.water[index] == 0.0,
            Phase::Liquid => {
                chunk.cells[index] == 0 && chunk.water[index] == self.model.liquid_fill
            }
            _ => unreachable!(),
        };
        if !expected {
            return Ok(blocked(CellStatus::CarrierChanged));
        }
        let mut candidate = self.state;
        let energy = self.model.curve.apply_energy(&mut candidate, requested)?;
        let sample = self.model.curve.sample(candidate)?;
        let next = if sample.lower == sample.upper {
            sample.lower
        } else {
            self.carrier
        };
        if next != self.carrier {
            // No callbacks, streaming or other mutation between validation and commit.
            let material = if next == Phase::Solid {
                self.model.solid
            } else {
                0
            };
            if !world.set(self.cell[0], self.cell[1], material) {
                return Ok(blocked(CellStatus::Unavailable));
            }
            let chunk = world.chunks.get_mut(&key).expect("reserved loaded cell");
            chunk.water[index] = if next == Phase::Liquid {
                self.model.liquid_fill
            } else {
                0.0
            };
            chunk.dirty = true;
            chunk.modified = true;
            self.carrier = next;
        }
        self.state = candidate;
        Ok(CellExchange {
            energy,
            status: CellStatus::Applied,
        })
    }
}
