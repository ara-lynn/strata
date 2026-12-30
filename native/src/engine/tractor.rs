//! Bounded spring acceleration in caller units. No game identity or world queries.
pub fn acceleration(
    error: [f32; 2],
    velocity: [f32; 2],
    stiffness: f32,
    damping: f32,
    limit: f32,
) -> [f32; 2] {
    let a = [
        error[0] * stiffness - velocity[0] * damping,
        error[1] * stiffness - velocity[1] * damping,
    ];
    let scale = (limit / a[0].hypot(a[1]).max(0.001)).min(1.0);
    [a[0] * scale, a[1] * scale]
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RockingProfile {
    pub delay: f32,
    pub ramp_time: f32,
    pub min_error: f32,
    pub progress_speed: f32,
    pub frequency: f32,
    pub acceleration: f32,
    pub pull_scale: f32,
    pub release_scale: f32,
    pub angular_acceleration: f32,
}
impl RockingProfile {
    pub fn valid(self) -> bool {
        [
            self.delay,
            self.ramp_time,
            self.min_error,
            self.progress_speed,
            self.frequency,
            self.acceleration,
            self.pull_scale,
            self.release_scale,
            self.angular_acceleration,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0)
            && self.delay <= 2.0
            && self.ramp_time > 0.0
            && self.ramp_time <= 2.0
            && self.min_error >= 1.0
            && self.min_error <= 32.0
            && self.progress_speed > 0.0
            && self.progress_speed <= 80.0
            && self.frequency >= 1.0
            && self.frequency <= 15.0
            && self.acceleration <= 5000.0
            && (1.0..=3.0).contains(&self.pull_scale)
            && self.angular_acceleration <= 80.0
            && (0.02..=1.0).contains(&self.release_scale)
    }
}
#[derive(Default)]
pub struct RockingState {
    blocked_for: f32,
    phase: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Assistance {
    pub active: bool,
    pub pull_scale: f32,
    pub acceleration: [f32; 2],
    pub angular_acceleration: f32,
}
impl RockingState {
    pub fn step(
        &mut self,
        p: &RockingProfile,
        error: [f32; 2],
        velocity: [f32; 2],
        dt: f32,
    ) -> Assistance {
        let idle = Assistance {
            active: false,
            pull_scale: 1.0,
            acceleration: [0.0; 2],
            angular_acceleration: 0.0,
        };
        if dt <= 0.0 {
            return idle;
        }
        let distance = error[0].hypot(error[1]);
        let axis = [
            error[0] / distance.max(0.001),
            error[1] / distance.max(0.001),
        ];
        let progress = velocity[0] * axis[0] + velocity[1] * axis[1];
        if distance > p.min_error && progress < p.progress_speed {
            self.blocked_for = (self.blocked_for + dt).min(p.delay + p.ramp_time * 2.0);
        } else {
            self.blocked_for = (self.blocked_for - dt * 3.0).max(0.0);
        }
        self.phase = (self.phase + dt * p.frequency * std::f32::consts::TAU)
            .rem_euclid(std::f32::consts::TAU);
        let ramp = ((self.blocked_for - p.delay) / p.ramp_time).clamp(0.0, 1.0);
        if ramp == 0.0 {
            return idle;
        }
        let shake = self.phase.sin() * p.acceleration * ramp;
        let u = ((self.phase.cos() + 0.2) / 0.4).clamp(0.0, 1.0);
        let pull = u * u * (3.0 - 2.0 * u);
        Assistance {
            active: true,
            // Unload the normal force for part of each cycle, otherwise
            // stronger pulling can pin the object by static friction.
            pull_scale: 1.0
                + (p.release_scale + (p.pull_scale - p.release_scale) * pull - 1.0) * ramp,
            acceleration: [-axis[1] * shake, axis[0] * shake],
            angular_acceleration: self.phase.cos() * p.angular_acceleration * ramp,
        }
    }
}
