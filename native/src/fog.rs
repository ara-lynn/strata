//! Map atmosphere. Colors are display RGB; densities are independent of lighting.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FogProfile {
    pub color: [u8; 3],
    pub rear: f32,
    pub front: f32,
}
impl FogProfile {
    pub fn color_gpu(self) -> [f32; 4] {
        [
            self.color[0] as f32 / 255.0,
            self.color[1] as f32 / 255.0,
            self.color[2] as f32 / 255.0,
            self.rear.clamp(0.0, 0.95),
        ]
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FogSettings {
    pub forest: FogProfile,
    pub caves: FogProfile,
}
impl Default for FogSettings {
    fn default() -> Self {
        crate::appearance::legacy().fog.clone()
    }
}
