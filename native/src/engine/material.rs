//! Material semantics shared by solvers. No game identities or legacy density units.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Solid,
    Liquid,
    Gas,
    Plasma,
}

/// Dimensionless response to the initial selective attraction channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FieldResponse {
    pub magnetic: f32,
}
impl FieldResponse {
    pub fn valid(self) -> bool {
        self.magnetic.is_finite() && (0.0..=16.0).contains(&self.magnetic)
    }
}

/// Compact composition summary, built with geometry and updated on material edits.
/// No particle list or raster scan is needed by a force query.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResponseMass {
    mass: f64,
    magnetic_mass: f64,
}
impl ResponseMass {
    pub fn add(&mut self, mass: f64, response: FieldResponse) {
        self.mass += mass;
        self.magnetic_mass += mass * f64::from(response.magnetic);
    }
    pub fn response(self) -> FieldResponse {
        FieldResponse {
            magnetic: if self.mass > 0.0 {
                (self.magnetic_mass / self.mass).clamp(0.0, 16.0) as f32
            } else {
                0.0
            },
        }
    }
}

/// Separate dense metadata table: do not widen legacy hot-loop material parameters.
#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialProfile {
    pub phase: Phase,
    pub field_response: FieldResponse,
}
