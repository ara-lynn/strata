//! Fixed-budget transient air transport. Units: world pixels, seconds. No world IDs.
use super::{flows::FlowSample, refraction::Source};
use serde::{Deserialize, Serialize};
pub const LIMIT: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub min_speed: f32,
    pub velocity_scale: f32,
    pub max_velocity: f32,
    pub radius_padding: f32,
    pub radius_scale: f32,
    pub wake_seconds: f32,
    pub max_length: f32,
    pub min_size: f32,
    pub canopy_response: f32,
    pub entrain_acceleration: f32,
    pub entrain_budget: u32,
}
impl Profile {
    pub fn valid(self) -> bool {
        [
            self.min_speed,
            self.velocity_scale,
            self.max_velocity,
            self.radius_padding,
            self.radius_scale,
            self.wake_seconds,
            self.max_length,
            self.min_size,
            self.canopy_response,
            self.entrain_acceleration,
        ]
        .into_iter()
        .all(|v| v.is_finite() && v >= 0.0)
            && self.min_speed <= 1000.0
            && self.velocity_scale <= 1.0
            && self.max_velocity <= 400.0
            && self.radius_padding <= 32.0
            && self.radius_scale <= 2.0
            && self.wake_seconds <= 0.2
            && self.max_length <= 128.0
            && self.min_size > 0.0
            && self.min_size <= 64.0
            && self.canopy_response <= 0.1
            && self.entrain_acceleration <= 20000.0
            && self.entrain_budget <= 32
            && self.radius_padding > 0.0
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Kernel {
    /// Centre, inverse radius squared, trailing length.
    pub position: [f32; 4],
    /// Unit direction, entrained speed, transverse curl speed.
    pub velocity: [f32; 4],
    /// Projected front extent, reserved.
    pub shape: [f32; 4],
}
impl Kernel {
    pub fn sample(self, point: [f32; 2]) -> FlowSample {
        let d = [point[0] - self.position[0], point[1] - self.position[1]];
        let u = [self.velocity[0], self.velocity[1]];
        let along = d[0] * u[0] + d[1] * u[1];
        let side = -d[0] * u[1] + d[1] * u[0];
        let tip = along.clamp(-self.position[3], self.shape[0]);
        let axial = along - tip;
        let edge = 1.0 - (axial * axial + side * side) * self.position[2];
        if edge <= 0.0 {
            return FlowSample::default();
        }
        let taper = (1.0 + along.min(0.0) / (self.position[3] + 1.0)).clamp(0.0, 1.0);
        let speed = self.velocity[2] * (0.35 + 0.65 * taper);
        let cross = self.velocity[3] * edge - side * self.position[2].sqrt() * speed * 0.35;
        FlowSample {
            velocity: [u[0] * speed - u[1] * cross, u[1] * speed + u[0] * cross],
            coverage: edge * edge,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Wind {
    pub info: [f32; 4],
    pub kernels: [Kernel; LIMIT],
}
impl Wind {
    pub fn is_empty(&self) -> bool {
        self.info[0] == 0.0
    }
    pub fn sample(&self, point: [f32; 2]) -> FlowSample {
        if !point.into_iter().all(f32::is_finite) {
            return FlowSample::default();
        }
        let mut sum = [0.0; 2];
        let mut weight = 0.0;
        for k in &self.kernels[..self.info[0] as usize] {
            let s = k.sample(point);
            weight += s.coverage;
            for a in 0..2 {
                sum[a] += s.velocity[a] * s.coverage;
            }
        }
        if weight <= 0.0 {
            FlowSample::default()
        } else {
            FlowSample {
                velocity: sum.map(|v| v / weight),
                coverage: weight.min(1.0),
            }
        }
    }
    pub fn offer(&mut self, p: Profile, s: Source, camera: [f32; 2], view: [f32; 2]) {
        if p.velocity_scale == 0.0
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
        let u = s.velocity.map(|v| v / speed);
        let radius =
            p.radius_padding + s.half_size[0].max(s.half_size[1]).min(32.0) * p.radius_scale;
        let length = (speed * p.wake_seconds).min(p.max_length);
        let extent = radius + length + s.half_size[0].hypot(s.half_size[1]);
        if (0..2)
            .any(|a| s.center[a] + extent < camera[a] || s.center[a] - extent > camera[a] + view[a])
        {
            return;
        }
        let rotation = s.rotation[0].hypot(s.rotation[1]);
        if rotation < 0.001 {
            return;
        }
        let c = s.rotation[0] / rotation;
        let sn = s.rotation[1] / rotation;
        let front = (u[0] * c + u[1] * sn).abs() * s.half_size[0]
            + (-u[0] * sn + u[1] * c).abs() * s.half_size[1];
        let size = (s.half_size[0] * s.half_size[1]).sqrt() / 6.0;
        let velocity =
            ((speed - p.min_speed) * p.velocity_scale * size.clamp(0.15, 2.0)).min(p.max_velocity);
        if velocity <= 0.001 {
            return;
        }
        let k = Kernel {
            position: [s.center[0], s.center[1], 1.0 / (radius * radius), length],
            velocity: [u[0], u[1], velocity, velocity * 0.4 * s.phase.sin()],
            shape: [front, 0.0, 0.0, 0.0],
        };
        let n = self.info[0] as usize;
        let score = |v: Kernel| v.velocity[2] / v.position[2].sqrt();
        let i = if n < LIMIT {
            self.info[0] += 1.0;
            n
        } else {
            let i = (0..LIMIT)
                .min_by(|&a, &b| score(self.kernels[a]).total_cmp(&score(self.kernels[b])))
                .unwrap();
            if score(k) <= score(self.kernels[i]) {
                return;
            }
            i
        };
        self.kernels[i] = k;
    }
}
