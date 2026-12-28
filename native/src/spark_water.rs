//! Actual spark paths queried against authoritative liquid. No synchronous GPU readback.
use crate::{raycast, weapons::Spark, world::World};
use std::collections::HashSet;
pub const MAX_PROBES: usize = crate::spark_physics::MAX_SPARKS * 4;
#[derive(Default)]
pub struct SparkWater {
    pub probes: Vec<[i32; 4]>,
    next_id: u32,
    active: HashSet<u32>,
    extinguished: HashSet<u32>,
}
impl SparkWater {
    pub fn begin(&mut self, sparks: &mut [Spark]) {
        self.probes.clear();
        self.active.clear();
        for s in sparks
            .iter()
            .filter(|s| s.kind == 49 && s.life > 0.0 && s.water_id != 0)
        {
            self.active.insert(s.water_id);
        }
        for s in sparks.iter_mut().filter(|s| s.kind == 49 && s.life > 0.0) {
            if s.water_id == 0 {
                loop {
                    self.next_id = self.next_id.wrapping_add(1).max(1);
                    if self.active.insert(self.next_id) {
                        s.water_id = self.next_id;
                        break;
                    }
                }
            }
            if self.extinguished.contains(&s.water_id) {
                s.life = 0.0;
            }
        }
        self.extinguished.retain(|id| self.active.contains(id));
    }
    pub fn accept(&mut self, id: u32, hit: bool) {
        if hit && self.active.contains(&id) {
            self.extinguished.insert(id);
        }
    }
    pub fn segment(&mut self, world: &World, id: u32, from: [f32; 2], to: [f32; 2]) -> bool {
        let lo = from.map(|v| v.floor() as i32);
        let hi = to.map(|v| v.floor() as i32);
        let min = [
            lo[0].min(hi[0]).div_euclid(128),
            lo[1].min(hi[1]).div_euclid(128),
        ];
        let max = [
            lo[0].max(hi[0]).div_euclid(128),
            lo[1].max(hi[1]).div_euclid(128),
        ];
        let mut gpu = false;
        let mut cpu = false;
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                if let Some(c) = world.chunks.get(&(x, y)) {
                    if c.water_on_gpu {
                        gpu = true;
                    } else {
                        cpu = true;
                    }
                }
            }
        }
        // The normal GPU-owned path does not perform a CPU lookup for every crossed pixel.
        if cpu
            && raycast::trace(from, to, |cell| {
                let (key, i) = World::location(cell[0], cell[1]);
                world.chunks.get(&key).is_some_and(|c| {
                    !c.water_on_gpu
                        && c.water[i] > 0.04
                        && crate::engine::liquid_contact::segment_filled_cell(
                            from, to, cell, c.water[i],
                        )
                })
            })
            .is_some()
        {
            return true;
        }
        if gpu && id != 0 {
            // Quarter-pixel endpoints, signed 12-bit deltas. The regular fixed tick
            // is <24 px; split unusually long contacts without losing the path.
            let delta = [to[0] - from[0], to[1] - from[1]];
            let pieces = (delta[0].abs().max(delta[1].abs()) / 500.0).ceil().max(1.0) as usize;
            for n in 0..pieces {
                if self.probes.len() >= MAX_PROBES {
                    break;
                }
                let a = std::array::from_fn::<_, 2, _>(|j| {
                    ((from[j] + delta[j] * n as f32 / pieces as f32) * 4.0).round() as i32
                });
                let b = std::array::from_fn::<_, 2, _>(|j| {
                    ((from[j] + delta[j] * (n + 1) as f32 / pieces as f32) * 4.0).round() as i32
                });
                let dx = (b[0] - a[0]).clamp(-2048, 2047) & 4095;
                let dy = (b[1] - a[1]).clamp(-2048, 2047) & 4095;
                self.probes
                    .push([a[0], a[1], id as i32, 7 | (dx << 8) | (dy << 20)]);
            }
        }
        false
    }
}
