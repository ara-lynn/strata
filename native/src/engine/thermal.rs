//! Optional enthalpy model. Units: kelvin, caller-defined mass/energy units.
//! No world cells, game IDs, legacy density conversion or automatic heat sources.
use super::material::Phase;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThermalUnits {
    ReferenceMassEnergyV1,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalDef {
    pub version: u32,
    pub units: ThermalUnits,
    pub reference_temperature_k: f64,
    pub phases: Vec<ThermalPhase>,
    pub transitions: Vec<PhaseBoundary>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalPhase {
    pub phase: Phase,
    pub specific_heat: f64,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseBoundary {
    pub temperature_k: f64,
    pub latent_heat: f64,
}
#[derive(Clone, Copy, Debug)]
struct Stage {
    phase: Phase,
    specific_heat: f64,
    temperature: f64,
    energy: f64,
}
#[derive(Clone, Copy, Debug)]
struct Boundary {
    temperature: f64,
    start: f64,
    end: f64,
}
#[derive(Clone, Debug)]
pub struct ThermalCurve {
    stages: Vec<Stage>,
    boundaries: Vec<Boundary>,
    minimum_specific_energy: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredThermalState")]
pub struct ThermalState {
    mass: f64,
    enthalpy: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredThermalState {
    mass: f64,
    enthalpy: f64,
}
impl TryFrom<StoredThermalState> for ThermalState {
    type Error = anyhow::Error;
    fn try_from(s: StoredThermalState) -> Result<Self> {
        Self::new(s.mass, s.enthalpy)
    }
}
impl ThermalState {
    pub fn new(mass: f64, enthalpy: f64) -> Result<Self> {
        ensure!(
            mass.is_finite() && mass > 0.0 && enthalpy.is_finite(),
            "invalid thermal mass/enthalpy"
        );
        Ok(Self { mass, enthalpy })
    }
    pub fn mass(self) -> f64 {
        self.mass
    }
    pub fn enthalpy(self) -> f64 {
        self.enthalpy
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalSample {
    pub temperature_k: f64,
    pub lower: Phase,
    pub upper: Phase,
    pub upper_fraction: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnergyExchange {
    pub accepted: f64,
    pub remaining: f64,
}
impl ThermalDef {
    pub fn compile(&self) -> Result<ThermalCurve> {
        ensure!(self.version == 1, "unsupported thermal model version");
        ensure!(
            self.units == ThermalUnits::ReferenceMassEnergyV1,
            "unsupported thermal units"
        );
        ensure!(
            self.reference_temperature_k.is_finite() && self.reference_temperature_k >= 0.0,
            "invalid reference temperature"
        );
        ensure!(
            !self.phases.is_empty()
                && self.phases.len() <= 4
                && self.transitions.len() + 1 == self.phases.len(),
            "invalid thermal phase/boundary count"
        );
        let mut stages = Vec::with_capacity(self.phases.len());
        let mut boundaries = Vec::with_capacity(self.transitions.len());
        let mut temperature = self.reference_temperature_k;
        let mut energy = 0.0;
        for (i, phase) in self.phases.iter().enumerate() {
            ensure!(
                phase.specific_heat.is_finite() && phase.specific_heat > 0.0,
                "invalid specific heat"
            );
            ensure!(
                i == 0 || self.phases[i - 1].phase.slot() < phase.phase.slot(),
                "thermal phases must be unique and ordered"
            );
            stages.push(Stage {
                phase: phase.phase,
                specific_heat: phase.specific_heat,
                temperature,
                energy,
            });
            if let Some(next) = self.transitions.get(i) {
                ensure!(
                    next.temperature_k.is_finite()
                        && next.temperature_k >= temperature
                        && (i == 0 || next.temperature_k > temperature),
                    "invalid transition temperature/order"
                );
                ensure!(
                    next.latent_heat.is_finite() && next.latent_heat > 0.0,
                    "invalid latent heat"
                );
                let start = energy + phase.specific_heat * (next.temperature_k - temperature);
                let end = start + next.latent_heat;
                ensure!(
                    start.is_finite() && end.is_finite() && end > start,
                    "thermal boundary overflow/precision loss"
                );
                boundaries.push(Boundary {
                    temperature: next.temperature_k,
                    start,
                    end,
                });
                temperature = next.temperature_k;
                energy = end;
            }
        }
        let minimum_specific_energy = -self.phases[0].specific_heat * self.reference_temperature_k;
        ensure!(
            minimum_specific_energy.is_finite(),
            "thermal zero-kelvin bound overflow"
        );
        Ok(ThermalCurve {
            stages,
            boundaries,
            minimum_specific_energy,
        })
    }
}
impl ThermalCurve {
    /// Conservative pair exchange, bounded below the smallest sensible capacity.
    /// No mutation on invalid input; latent plateaus remain in the enthalpy model.
    /// Returns signed energy received by `a`. Both curves must share energy units.
    pub fn exchange_contact(
        &self,
        a: &mut ThermalState,
        other: &Self,
        b: &mut ThermalState,
        conductance: f64,
        dt: f64,
    ) -> Result<f64> {
        ensure!(
            conductance.is_finite() && conductance >= 0.0 && dt.is_finite() && dt >= 0.0,
            "invalid thermal contact"
        );
        let difference = other.sample(*b)?.temperature_k - self.sample(*a)?.temperature_k;
        if difference == 0.0 || conductance == 0.0 || dt == 0.0 {
            return Ok(0.0);
        }
        let ca = self
            .stages
            .iter()
            .map(|s| s.specific_heat)
            .fold(f64::INFINITY, f64::min)
            * a.mass;
        let cb = other
            .stages
            .iter()
            .map(|s| s.specific_heat)
            .fold(f64::INFINITY, f64::min)
            * b.mass;
        let bound = difference.abs() * ca.min(cb) * 0.25;
        let requested = difference * conductance * dt;
        ensure!(
            bound.is_finite() && requested.is_finite(),
            "thermal contact overflow"
        );
        let q = requested.clamp(-bound, bound);
        let next_a = ThermalState::new(a.mass, a.enthalpy + q)?;
        let next_b = ThermalState::new(b.mass, b.enthalpy - q)?;
        self.sample(next_a)?;
        other.sample(next_b)?;
        // A sub-ULP transfer must not repeatedly heat only its smaller endpoint.
        if next_a.enthalpy == a.enthalpy || next_b.enthalpy == b.enthalpy {
            return Ok(0.0);
        }
        *a = next_a;
        *b = next_b;
        Ok(q)
    }
    pub fn boundary_temperature(&self, lower: Phase, upper: Phase) -> Option<f64> {
        self.stages
            .windows(2)
            .zip(&self.boundaries)
            .find_map(|(stages, b)| {
                (stages[0].phase == lower && stages[1].phase == upper).then_some(b.temperature)
            })
    }
    /// Compact two-phase GPU profile: melting K, solid/liquid cp, latent EU/MU.
    /// Enthalpy on the GPU is stored relative to the current carrier at melting K.
    pub fn solid_liquid_parameters(&self) -> Result<[f32; 4]> {
        ensure!(
            self.stages.len() == 2
                && self.stages[0].phase == Phase::Solid
                && self.stages[1].phase == Phase::Liquid,
            "GPU carrier requires solid/liquid curve"
        );
        let b = self.boundaries[0];
        let values = [
            b.temperature,
            self.stages[0].specific_heat,
            self.stages[1].specific_heat,
            b.end - b.start,
        ];
        ensure!(
            values
                .iter()
                .all(|v| (*v as f32).is_finite() && (*v as f32) > 0.0 && (*v as f32) <= 1e12),
            "GPU thermal range"
        );
        Ok(values.map(|v| v as f32))
    }
    pub fn phases(&self) -> impl ExactSizeIterator<Item = Phase> + '_ {
        self.stages.iter().map(|s| s.phase)
    }
    pub fn at_temperature(
        &self,
        mass: f64,
        phase: Phase,
        temperature_k: f64,
    ) -> Result<ThermalState> {
        ensure!(
            temperature_k.is_finite() && temperature_k >= 0.0,
            "invalid temperature"
        );
        let i = self
            .stages
            .iter()
            .position(|s| s.phase == phase)
            .ok_or_else(|| anyhow::anyhow!("phase is not in thermal model"))?;
        let stage = self.stages[i];
        ensure!(
            (i == 0 || temperature_k >= stage.temperature)
                && self
                    .boundaries
                    .get(i)
                    .is_none_or(|b| temperature_k <= b.temperature),
            "temperature outside phase range"
        );
        let state = ThermalState::new(
            mass,
            mass * (stage.energy + stage.specific_heat * (temperature_k - stage.temperature)),
        )?;
        self.sample(state)?;
        Ok(state)
    }
    pub fn sample(&self, state: ThermalState) -> Result<ThermalSample> {
        let floor = state.mass * self.minimum_specific_energy;
        let e = (state.enthalpy / state.mass).max(self.minimum_specific_energy);
        ensure!(
            floor.is_finite() && state.enthalpy >= floor && e.is_finite(),
            "enthalpy outside model range"
        );
        for (i, b) in self.boundaries.iter().enumerate() {
            let start = state.mass * b.start;
            let end = state.mass * b.end;
            ensure!(
                start.is_finite() && end.is_finite() && end > start,
                "thermal packet exceeds numeric range"
            );
            if state.enthalpy <= start {
                return self.single(i, e);
            }
            if state.enthalpy < end {
                return Ok(ThermalSample {
                    temperature_k: b.temperature,
                    lower: self.stages[i].phase,
                    upper: self.stages[i + 1].phase,
                    upper_fraction: (state.enthalpy - start) / (end - start),
                });
            }
        }
        self.single(self.stages.len() - 1, e)
    }
    fn single(&self, i: usize, e: f64) -> Result<ThermalSample> {
        let s = self.stages[i];
        let temperature_k = if i == 0 && e == self.minimum_specific_energy {
            0.0
        } else {
            s.temperature + (e - s.energy) / s.specific_heat
        };
        ensure!(
            temperature_k.is_finite() && temperature_k >= 0.0,
            "thermal temperature overflow"
        );
        Ok(ThermalSample {
            temperature_k,
            lower: s.phase,
            upper: s.phase,
            upper_fraction: 0.0,
        })
    }
    /// Atomic update. Unrepresentable or below-zero-kelvin energy is returned,
    /// never silently consumed by the caller's heat source/sink.
    pub fn apply_energy(&self, state: &mut ThermalState, requested: f64) -> Result<EnergyExchange> {
        self.sample(*state)?;
        ensure!(requested.is_finite(), "invalid heat request");
        let floor = state.mass * self.minimum_specific_energy;
        let proposed = state.enthalpy + requested;
        ensure!(
            floor.is_finite() && proposed.is_finite(),
            "thermal energy overflow"
        );
        let mut next = proposed.max(floor);
        let mut accepted = next - state.enthalpy;
        if requested > 0.0 && accepted > requested {
            next = next.next_down().max(state.enthalpy);
        }
        if requested < 0.0 && accepted < requested {
            next = next.next_up().min(state.enthalpy);
        }
        accepted = next - state.enthalpy;
        if (requested > 0.0 && accepted > requested) || (requested < 0.0 && accepted < requested) {
            return Ok(EnergyExchange {
                accepted: 0.0,
                remaining: requested,
            });
        }
        let candidate = ThermalState::new(state.mass, next)?;
        self.sample(candidate)?;
        let remaining = requested - accepted;
        ensure!(
            accepted.is_finite() && remaining.is_finite(),
            "thermal transfer overflow"
        );
        *state = candidate;
        Ok(EnergyExchange {
            accepted,
            remaining,
        })
    }
}
