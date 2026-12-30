//! Seeded harmonic motion independent of materials, assets or a game clock.
//! The caller supplies normalized random samples and time in seconds.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variation {
    pub base: f32,
    pub spread: f32,
}
impl Variation {
    #[inline]
    pub fn sample(self, unit: f32) -> f32 {
        self.base + unit * self.spread
    }
    pub fn max(self) -> f32 {
        self.base + self.spread
    }
    pub fn valid(self) -> bool {
        self.base.is_finite()
            && self.base >= 0.0
            && self.spread.is_finite()
            && self.spread >= 0.0
            && self.max().is_finite()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlutterProfile {
    pub air_drag: Variation,
    pub lateral_angular_frequency: Variation,
    pub lateral_air_speed: Variation,
    pub vertical_angular_frequency: Variation,
    pub vertical_acceleration: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlutterSample {
    pub air_drag: f32,
    pub lateral_air_velocity: f32,
    pub vertical_delta_velocity: f32,
}
impl FlutterProfile {
    pub fn valid(self) -> bool {
        self.air_drag.valid()
            && self.lateral_angular_frequency.valid()
            && self.lateral_air_speed.valid()
            && self.vertical_angular_frequency.valid()
            && self.vertical_acceleration.is_finite()
            && self.vertical_acceleration >= 0.0
    }
    #[inline]
    pub fn sample(&self, time: f32, dt: f32, random: [f32; 5]) -> FlutterSample {
        let phase = random[1] * std::f32::consts::TAU;
        FlutterSample {
            air_drag: self.air_drag.sample(random[0]),
            lateral_air_velocity: (time * self.lateral_angular_frequency.sample(random[2]) + phase)
                .sin()
                * self.lateral_air_speed.sample(random[3]),
            vertical_delta_velocity: (time * self.vertical_angular_frequency.sample(random[4])
                + phase)
                .cos()
                * self.vertical_acceleration
                * dt,
        }
    }
}
