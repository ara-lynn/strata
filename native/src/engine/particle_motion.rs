//! Material-independent exponential damping. Indices belong to the caller;
//! authored profiles are compiled outside particle loops and reused per timestep.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DampingProfile {
    pub air_drag: f32,
    pub floor_drag: f32,
}
impl DampingProfile {
    pub fn valid(self) -> bool {
        self.air_drag.is_finite()
            && self.air_drag >= 0.0
            && self.floor_drag.is_finite()
            && self.floor_drag >= 0.0
    }
}
#[derive(Clone, Copy)]
struct StepRates {
    air: f32,
    floor: f32,
}
/// Fixed-size table; updating an unchanged dt performs no exponentials or copies.
pub struct RateCache<const N: usize> {
    table: [StepRates; N],
    dt: f32,
}
impl<const N: usize> RateCache<N> {
    pub fn new(profiles: &[DampingProfile; N], dt: f32) -> Self {
        Self {
            table: profiles.map(|p| StepRates {
                air: 1.0 - (-p.air_drag * dt).exp(),
                floor: (-p.floor_drag * dt).exp(),
            }),
            dt,
        }
    }
    /// Profiles are immutable for this cache's lifetime. New definitions require
    /// constructing a new cache; changing dt alone does not reload authored data.
    pub fn update_dt(&mut self, profiles: &[DampingProfile; N], dt: f32) -> bool {
        if self.dt.to_bits() == dt.to_bits() {
            return false;
        }
        *self = Self::new(profiles, dt);
        true
    }
    #[inline]
    pub fn air(&self, index: usize, particle_drag: Option<f32>) -> f32 {
        match particle_drag {
            Some(drag) => 1.0 - (-drag * self.dt).exp(),
            None => self.table[index].air,
        }
    }
    #[inline]
    pub fn floor(&self, index: usize) -> f32 {
        self.table[index].floor
    }
}
