//! STRATA weapon balance, outside physical solvers. A blast copies one validated
//! curve result; queued impulses do not retain a reference to live game data.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlastImpulseProfile {
    pub reference_radius: f32,
    pub scale_range: [f32; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledBlastImpulse(BlastImpulseProfile);
impl CompiledBlastImpulse {
    #[inline]
    pub fn scale(self, radius: f32) -> f32 {
        (radius / self.0.reference_radius).clamp(self.0.scale_range[0], self.0.scale_range[1])
    }
    pub fn data(self) -> BlastImpulseProfile {
        self.0
    }
}
impl BlastImpulseProfile {
    pub fn compile(self) -> Result<CompiledBlastImpulse> {
        ensure!(
            self.reference_radius.is_finite()
                && self.reference_radius > 0.0
                && self.reference_radius <= 4096.0
                && self
                    .scale_range
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.0 && *v <= 16.0)
                && self.scale_range[0] <= self.scale_range[1],
            "invalid weapon blast impulse curve"
        );
        Ok(CompiledBlastImpulse(self))
    }
}
impl Default for BlastImpulseProfile {
    fn default() -> Self {
        static LEGACY: OnceLock<BlastImpulseProfile> = OnceLock::new();
        *LEGACY.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../games/strata/compat/blast-impulse-v1.json"
            ))
            .expect("legacy weapon blast impulse")
        })
    }
}
