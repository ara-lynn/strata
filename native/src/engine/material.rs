//! Material semantics shared by solvers. No game identities or legacy density units.
use serde::{Deserialize, Serialize};

/// Coulomb contact friction. Zero allows free sliding; independent of cohesion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceProperties {
    pub friction: f32,
}
impl Default for SurfaceProperties {
    fn default() -> Self {
        Self { friction: 0.85 }
    }
}
impl SurfaceProperties {
    pub fn valid(self) -> bool {
        self.friction.is_finite() && (0.0..=2.0).contains(&self.friction)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Solid,
    Liquid,
    Gas,
    Plasma,
}

impl Phase {
    pub const fn slot(self) -> usize {
        match self {
            Self::Solid => 0,
            Self::Liquid => 1,
            Self::Gas => 2,
            Self::Plasma => 3,
        }
    }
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
    flow_mass: f64,
}
impl ResponseMass {
    pub fn add(&mut self, mass: f64, response: FieldResponse) {
        self.mass += mass;
        self.magnetic_mass += mass * f64::from(response.magnetic);
    }
    pub fn add_profile(&mut self, mass: f64, profile: &MaterialProfile) {
        self.add(mass, profile.field_response);
        self.flow_mass += mass * f64::from(profile.flow_response.linear_drag);
    }
    pub fn reference_mass(self) -> f64 {
        self.mass
    }
    pub fn flow_response(self) -> super::flows::FlowResponse {
        super::flows::FlowResponse {
            linear_drag: if self.mass > 0.0 {
                (self.flow_mass / self.mass).clamp(0.0, 60.0) as f32
            } else {
                0.0
            },
        }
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialProfile {
    pub surface: SurfaceProperties,
    pub flow_response: super::flows::FlowResponse,
    pub phase: Phase,
    pub field_response: FieldResponse,
}
