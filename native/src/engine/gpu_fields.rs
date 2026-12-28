//! Radial basis adapter for the shared world-locked GPU field cache.
use super::{
    field_tiles::{FieldTiles, ROWS},
    fields::Fields,
    gpu_field_cache::{CacheUpdate, GpuFieldCache},
};
use std::ops::{Deref, DerefMut};
pub struct GpuFields {
    cache: GpuFieldCache,
    tiles: FieldTiles,
}
impl Deref for GpuFields {
    type Target = GpuFieldCache;
    fn deref(&self) -> &Self::Target {
        &self.cache
    }
}
impl DerefMut for GpuFields {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.cache
    }
}
impl GpuFields {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            cache: GpuFieldCache::new(
                device,
                include_str!("field.wgsl"),
                ROWS,
                "world-locked radial basis",
            ),
            tiles: Default::default(),
        }
    }
    pub fn reset(&mut self) {
        self.tiles.invalidate();
        self.cache.reset();
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, fields: &Fields, origin: [i32; 2]) {
        let changed = self.tiles.prepare(fields, origin);
        self.cache.prepare(
            queue,
            CacheUpdate {
                table: changed.then_some(self.tiles.table.as_slice()),
                bins: self.tiles.origin,
                origin,
                revision: fields.revision(),
                active: self.tiles.active,
            },
        );
    }
}
