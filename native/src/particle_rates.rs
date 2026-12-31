//! STRATA adapter: material IDs address the engine's dense damping cache.
//! Profiles use immutable leases; rates refresh between updates, never inside a particle loop.
use crate::engine::particle_motion::RateCache;
pub struct ParticleRates {
    catalog: crate::catalog::CatalogRead,
    cache: RateCache<256>,
    revision: u64,
}
impl ParticleRates {
    pub fn new(dt: f32) -> Self {
        let catalog = crate::catalog::get();
        let cache = RateCache::new(catalog.particle_motion_table(), dt);
        Self {
            catalog,
            cache,
            revision: crate::catalog::revision(),
        }
    }
    pub fn update_dt(&mut self, dt: f32) -> bool {
        if self.revision != crate::catalog::revision() {
            self.catalog = crate::catalog::get();
            self.cache = RateCache::new(self.catalog.particle_motion_table(), dt);
            self.revision = crate::catalog::revision();
            return true;
        }
        self.cache
            .update_dt(self.catalog.particle_motion_table(), dt)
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
