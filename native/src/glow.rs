//! Emissive appearance, independent of the physical material and light simulation.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Glow {
    pub intensity: f32,
    pub color: [u8; 3],
    pub radius: f32,
}
impl Default for Glow {
    fn default() -> Self {
        Self {
            intensity: 0.0,
            color: [255; 3],
            radius: 10.0,
        }
    }
}
impl Glow {
    pub fn fire() -> Self {
        Self {
            intensity: 1.6,
            radius: 12.0,
            ..Self::default()
        }
    }
    pub fn valid(self) -> bool {
        self.intensity.is_finite()
            && (0.0..=8.0).contains(&self.intensity)
            && self.radius.is_finite()
            && (1.0..=16.0).contains(&self.radius)
    }
    pub fn radiance(self) -> [f32; 3] {
        self.color.map(|v| {
            let c = v as f32 / 255.0;
            let linear = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
            linear * self.intensity
        })
    }
    pub fn gpu(self) -> [f32; 4] {
        [
            self.color[0] as f32 / 255.0,
            self.color[1] as f32 / 255.0,
            self.color[2] as f32 / 255.0,
            self.intensity,
        ]
    }
}
