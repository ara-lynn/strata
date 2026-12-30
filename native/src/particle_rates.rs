//! STRATA adapter: material IDs address the engine's dense damping cache.
//! Physical profiles are frozen at startup; no global lookup in a particle loop.
use crate::engine::particle_motion::{DampingProfile, RateCache};
pub struct ParticleRates {
    profiles: &'static [DampingProfile; 256],
    cache: RateCache<256>,
}
impl ParticleRates {
    pub fn new(dt: f32) -> Self {
        let profiles = crate::catalog::get().particle_motion_table();
        Self {
            profiles,
            cache: RateCache::new(profiles, dt),
        }
    }
    pub fn update_dt(&mut self, dt: f32) -> bool {
        self.cache.update_dt(self.profiles, dt)
    }
    #[inline]
    pub fn air(&self, mat: u8, particle_drag: f32) -> f32 {
        self.cache
            .air(usize::from(mat), (mat == 14).then_some(particle_drag))
    }
    #[inline]
    pub fn air_with_override(&self, mat: u8, particle_drag: Option<f32>) -> f32 {
        self.cache.air(usize::from(mat), particle_drag)
    }
    #[inline]
    pub fn floor(&self, mat: u8) -> f32 {
        self.cache.floor(usize::from(mat))
    }
}
