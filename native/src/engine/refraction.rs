//! Bounded instantaneous screen-space disturbance sources. No game IDs or clock.
use serde::{Deserialize, Serialize};
pub const MAX_WAKES: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub min_speed: f32,
    pub full_speed: f32,
    pub strength: f32,
    pub radius_scale: f32,
    pub radius_padding: f32,
    pub wake_seconds: f32,
    pub max_length: f32,
    pub min_size: f32,
    pub reference_size: f32,
}
impl Profile {
    pub fn valid(self) -> bool {
        [
            self.min_speed,
            self.full_speed,
            self.strength,
            self.radius_scale,
            self.radius_padding,
            self.wake_seconds,
            self.max_length,
            self.min_size,
            self.reference_size,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0)
            && self.full_speed > self.min_speed
            && self.full_speed <= 2000.0
            && self.strength <= 6.0
            && self.radius_scale <= 2.0
            && self.radius_padding <= 32.0
            && self.wake_seconds <= 0.2
            && self.max_length > 0.0
            && self.max_length <= 128.0
            && self.min_size > 0.0
            && self.min_size <= 64.0
            && self.reference_size > 0.0
            && self.reference_size <= 256.0
            && (self.radius_padding > 0.0 || self.radius_scale > 0.0)
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Wake {
    pub position: [f32; 4],
    pub flow: [f32; 4],
    pub shape: [f32; 4],
}
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub center: [f32; 2],
    pub velocity: [f32; 2],
    pub half_size: [f32; 2],
    pub rotation: [f32; 2],
    pub phase: f32,
}
pub struct Batch {
    pub wakes: [Wake; MAX_WAKES],
    pub count: usize,
    scores: [f32; MAX_WAKES],
}
impl Default for Batch {
    fn default() -> Self {
        Self {
            wakes: [Wake::default(); MAX_WAKES],
            count: 0,
            scores: [0.0; MAX_WAKES],
        }
    }
}
impl Batch {
    pub fn offer(&mut self, p: &Profile, s: Source, camera: [f32; 2], viewport: [f32; 2]) {
        if p.strength == 0.0
            || !s
                .center
                .into_iter()
                .chain(s.velocity)
                .chain(s.half_size)
                .chain(s.rotation)
                .chain([s.phase])
                .all(f32::is_finite)
            || s.half_size.iter().any(|v| *v <= 0.0 || *v > 4096.0)
            || s.half_size[0].max(s.half_size[1]) * 2.0 < p.min_size
        {
            return;
        }
        let speed = s.velocity[0].hypot(s.velocity[1]);
        if speed <= p.min_speed {
            return;
        }
        let t = ((speed - p.min_speed) / (p.full_speed - p.min_speed)).clamp(0.0, 1.0);
        let area = (s.half_size[0] * s.half_size[1] * 4.0).sqrt();
        let strength =
            (p.strength * t * t * (3.0 - 2.0 * t) * (area / p.reference_size).clamp(0.15, 2.0))
                .min(6.0);
        // Sub-half-pixel fields cannot displace a nearest-sampled scene alone.
        if strength < 0.5 {
            return;
        }
        let radius =
            p.radius_padding + s.half_size[0].max(s.half_size[1]).min(32.0) * p.radius_scale;
        let length = (speed * p.wake_seconds).min(p.max_length);
        let center = [s.center[0] - camera[0], s.center[1] - camera[1]];
        let extent = radius * 2.0 + length + s.half_size[0].hypot(s.half_size[1]);
        if (0..2).any(|a| center[a] + extent < 0.0 || center[a] - extent > viewport[a]) {
            return;
        }
        let rotation_length = s.rotation[0].hypot(s.rotation[1]);
        if rotation_length < 0.001 {
            return;
        }
        let score = strength * radius;
        let index = if self.count < MAX_WAKES {
            let i = self.count;
            self.count += 1;
            i
        } else {
            let i = (0..MAX_WAKES)
                .min_by(|&a, &b| self.scores[a].total_cmp(&self.scores[b]))
                .unwrap();
            if score <= self.scores[i] {
                return;
            }
            i
        };
        self.scores[index] = score;
        self.wakes[index] = Wake {
            position: [center[0], center[1], radius, length],
            flow: [
                s.velocity[0] / speed,
                s.velocity[1] / speed,
                strength,
                s.phase.rem_euclid(std::f32::consts::TAU),
            ],
            shape: [
                s.half_size[0] + 1.0,
                s.half_size[1] + 1.0,
                s.rotation[0] / rotation_length,
                s.rotation[1] / rotation_length,
            ],
        };
    }
}
