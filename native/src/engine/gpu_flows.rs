//! Local flow adapter for the shared world-locked GPU field cache.
use super::{
    flow_tiles::{FlowTiles, ROWS},
    flows::Flows,
    gpu_field_cache::{CacheUpdate, GpuFieldCache},
};
use std::ops::{Deref, DerefMut};
pub struct GpuFlows {
    cache: GpuFieldCache,
    tiles: FlowTiles,
}
impl Deref for GpuFlows {
    type Target = GpuFieldCache;
    fn deref(&self) -> &Self::Target {
        &self.cache
    }
}
impl DerefMut for GpuFlows {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.cache
    }
}
impl GpuFlows {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            cache: GpuFieldCache::new(
                device,
                include_str!("flow.wgsl"),
                ROWS,
                "world-locked local flow",
            ),
            tiles: Default::default(),
        }
    }
    pub fn reset(&mut self) {
        self.tiles.invalidate();
        self.cache.reset();
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, flows: &Flows, origin: [i32; 2]) {
        let changed = self.tiles.prepare(flows, origin);
        self.cache.prepare(
            queue,
            CacheUpdate {
                table: changed.then_some(self.tiles.table.as_slice()),
                bins: self.tiles.origin,
                origin,
                revision: flows.revision(),
                active: self.tiles.active,
            },
        );
    }
}
