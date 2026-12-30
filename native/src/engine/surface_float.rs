//! Transient surface support with waterlogging. The caller owns contact sampling,
//! geometry, seed variations, clock and persistent state; no game/material IDs.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub drying_rate: f32,
    pub max_wet_time: f32,
    pub hold_time_base: f32,
    pub hold_time_spread: f32,
    pub saturation_time: f32,
    pub lateral_drag: f32,
    pub max_flow_speed: f32,
    pub flow_coupling: f32,
    pub wind_coupling: f32,
    pub surface_offset: f32,
    pub bob_angular_frequency: f32,
    pub bob_amplitude: f32,
    pub surface_relaxation: f32,
    pub sink_speed: f32,
    pub soaked_sink_increment: f32,
    pub sink_seed_step: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub wet_time: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// A surface eligible for support at the current point; None may still be submerged.
    pub surface: Option<f32>,
    pub immersed: bool,
    pub flow_x: f32,
}
impl Contact {
    pub fn is_wet(self) -> bool {
        self.immersed || self.surface.is_some()
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Forcing {
    pub wind: f32,
    pub time: f32,
    pub dt: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Variations {
    pub hold_unit: f32,
    pub bob_phase: f32,
    pub sink_steps: f32,
}
impl Profile {
    pub fn valid(self) -> bool {
        [
            self.drying_rate,
            self.max_wet_time,
            self.hold_time_base,
            self.hold_time_spread,
            self.saturation_time,
            self.lateral_drag,
            self.max_flow_speed,
            self.flow_coupling,
            self.wind_coupling,
            self.surface_offset,
            self.bob_angular_frequency,
            self.bob_amplitude,
            self.surface_relaxation,
            self.sink_speed,
            self.soaked_sink_increment,
            self.sink_seed_step,
        ]
        .into_iter()
        .all(|v| v.is_finite() && v >= 0.0)
            && self.saturation_time > 0.0
            && (self.hold_time_base + self.hold_time_spread).is_finite()
    }
    #[inline]
    pub fn step(&self, s: &mut State, contact: Contact, f: Forcing, v: Variations) -> bool {
        if f.dt <= 0.0 {
            return contact.is_wet();
        }
        if !contact.is_wet() {
            s.wet_time = (s.wet_time - f.dt * self.drying_rate).max(0.0);
            return false;
        }
        s.wet_time = (s.wet_time + f.dt).min(self.max_wet_time);
        let hold = self.hold_time_base + v.hold_unit * self.hold_time_spread;
        let soak = ((s.wet_time - hold) / self.saturation_time).clamp(0.0, 1.0);
        let drag = 1.0 - (-self.lateral_drag * f.dt).exp();
        s.vx += (contact
            .flow_x
            .clamp(-self.max_flow_speed, self.max_flow_speed)
            * self.flow_coupling
            + f.wind * self.wind_coupling
            - s.vx)
            * drag;
        if let Some(surface) = contact.surface
            && soak == 0.0
        {
            let target = surface - self.surface_offset
                + (f.time * self.bob_angular_frequency + v.bob_phase).sin() * self.bob_amplitude;
            s.y += (target - s.y) * (1.0 - (-self.surface_relaxation * f.dt).exp());
            s.vy = 0.0;
        } else {
            s.vy = self.sink_speed
                + soak * self.soaked_sink_increment
                + v.sink_steps * self.sink_seed_step;
        }
        true
    }
}
