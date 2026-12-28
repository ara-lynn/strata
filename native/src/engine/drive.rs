//! External momentum on an axis whose base velocity is commanded by a controller.
//! No actor identities, units or contact solver are assumed.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DrivenAxis(pub f32);
impl DrivenAxis {
    pub fn is_zero(&self) -> bool {
        self.0 == 0.0
    }
    pub fn begin(&mut self, decay: f32) -> f32 {
        self.0 *= decay;
        self.0
    }
    /// Keep only the external part actually allowed by the contact solver.
    pub fn finish(&mut self, actual: f32, command: f32, applied_delta: f32) {
        let predicted = self.0 + applied_delta;
        let residual = actual - command;
        self.0 = if predicted * residual > 0.0 {
            predicted.signum() * predicted.abs().min(residual.abs())
        } else {
            0.0
        };
    }
}
