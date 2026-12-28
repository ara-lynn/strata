//! Relative medium motion with a deadband for stable supported loads.
//! Units, response rates and tolerances belong to the calling adapter.
#[derive(Clone, Copy, Debug)]
pub struct MediumSample {
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    pub fraction: f32,
    pub tick: u64,
}
impl MediumSample {
    pub fn valid(self) -> bool {
        self.position.iter().all(|v| v.is_finite())
            && self.velocity.iter().all(|v| v.is_finite())
            && self.fraction.is_finite()
            && (0.0..=1.0).contains(&self.fraction)
    }
    pub fn at(
        self,
        position: [f32; 2],
        tick: u64,
        max_age: u64,
        range: f32,
    ) -> super::flows::FlowSample {
        if self.valid()
            && tick >= self.tick
            && tick - self.tick <= max_age
            && (self.position[0] - position[0]).abs() + (self.position[1] - position[1]).abs()
                <= range
        {
            super::flows::FlowSample {
                velocity: self.velocity,
                coverage: self.fraction.min(1.0),
            }
        } else {
            Default::default()
        }
    }
}
#[derive(Clone, Copy, Default)]
pub struct LoadTracker {
    accepted: [f32; 2],
}
impl LoadTracker {
    pub fn observe(&mut self, load: [f32; 2], tolerance: [f32; 2]) -> bool {
        if (0..2).any(|i| (load[i] - self.accepted[i]).abs() > tolerance[i]) {
            self.accepted = load;
            true
        } else {
            false
        }
    }
}
#[derive(Clone, Copy, Default)]
pub struct MediumDrag {
    velocity: [f32; 2],
}
impl MediumDrag {
    /// Compare against the last accepted target, so small changes can accumulate.
    /// Returns true when the external load changes, not on every observation.
    pub fn observe(&mut self, mut velocity: [f32; 2], tolerance: f32) -> bool {
        if !velocity.iter().all(|v| v.is_finite()) {
            return false;
        }
        for v in &mut velocity {
            if v.abs() <= tolerance {
                *v = 0.0;
            }
        }
        if (0..2).any(|i| (velocity[i] - self.velocity[i]).abs() > tolerance) {
            self.velocity = velocity;
            true
        } else {
            false
        }
    }
    /// Retention is supplied by the existing integrator; zero medium motion
    /// preserves its original damping instead of adding another drag force.
    pub fn relax(self, velocity: [f32; 2], retention: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            velocity[i] * retention[i] + self.velocity[i] * (1.0 - retention[i])
        })
    }
}
