//! Local velocity volumes with implicit, non-overshooting linear resistance.
use super::field_index::FieldIndex;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FlowResponse {
    pub linear_drag: f32,
}
impl FlowResponse {
    pub fn valid(self) -> bool {
        self.linear_drag.is_finite() && (0.0..=60.0).contains(&self.linear_drag)
    }
}
fn full() -> f32 {
    1.0
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowSource {
    pub id: u32,
    pub position: [f32; 2],
    pub radius: f32,
    pub velocity: [f32; 2],
    #[serde(default = "full")]
    pub influence: f32,
    #[serde(default)]
    pub owner: Option<u32>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowSample {
    pub velocity: [f32; 2],
    pub coverage: f32,
}
impl FlowSample {
    /// k_dt is compiled once per material/tick. No exponent or allocation per particle.
    pub fn delta_velocity(self, v: [f32; 2], k_dt: f32) -> [f32; 2] {
        let t = k_dt * self.coverage;
        let blend = t / (1.0 + t);
        [
            (self.velocity[0] - v[0]) * blend,
            (self.velocity[1] - v[1]) * blend,
        ]
    }
}
#[derive(Clone, Copy)]
pub struct FlowKernel {
    pub position: [f32; 2],
    pub inv_radius2: f32,
    pub weight: f32,
    pub weighted_velocity: [f32; 2],
    pub owner: Option<u32>,
}
#[derive(Default)]
pub struct Flows {
    sources: Vec<FlowSource>,
    kernels: Vec<FlowKernel>,
    index: FieldIndex,
    revision: u64,
    content_stamp: u64,
}
impl Flows {
    pub fn is_empty(&self) -> bool {
        self.kernels.is_empty()
    }
    pub fn sources(&self) -> &[FlowSource] {
        &self.sources
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Portable cache context, compiled on edits; not a security fingerprint.
    pub fn content_stamp(&self) -> u64 {
        self.content_stamp
    }

    pub fn compiled_count(&self) -> usize {
        self.kernels.len()
    }
    pub fn kernels(&self) -> &[FlowKernel] {
        &self.kernels
    }
    pub fn replace(&mut self, mut sources: Vec<FlowSource>) -> Result<()> {
        ensure!(sources.len() <= 128, "too many flow sources");
        sources.sort_unstable_by_key(|s| s.id);
        let mut ids = HashSet::new();
        let mut map = HashMap::new();
        let mut kernels: Vec<FlowKernel> = Vec::new();
        let mut bounds = Vec::new();
        for s in &sources {
            ensure!(
                s.id != 0
                    && ids.insert(s.id)
                    && s.position.iter().all(|x| x.is_finite() && x.abs() <= 1e6)
                    && s.radius.is_finite()
                    && (0.01..=1024.0).contains(&s.radius)
                    && s.velocity.iter().all(|v| v.is_finite())
                    && s.velocity[0].hypot(s.velocity[1]) <= 2000.0
                    && s.influence.is_finite()
                    && (0.0..=1.0).contains(&s.influence),
                "invalid/duplicate flow source"
            );
            if s.influence == 0.0 {
                continue;
            }
            let key = (s.position.map(f32::to_bits), s.radius.to_bits(), s.owner);
            let i = *map.entry(key).or_insert_with(|| {
                kernels.push(FlowKernel {
                    position: s.position,
                    inv_radius2: 1.0 / (s.radius * s.radius),
                    weight: 0.0,
                    weighted_velocity: [0.0; 2],
                    owner: s.owner,
                });
                bounds.push((s.position, s.radius));
                kernels.len() - 1
            });
            kernels[i].weight += s.influence;
            for axis in 0..2 {
                kernels[i].weighted_velocity[axis] += s.velocity[axis] * s.influence;
            }
        }
        let index = FieldIndex::build(bounds, 16384)?;
        if sources != self.sources {
            self.content_stamp = if sources.is_empty() {
                0
            } else {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                sources.len().hash(&mut h);
                for s in &sources {
                    s.id.hash(&mut h);
                    s.position.map(f32::to_bits).hash(&mut h);
                    s.radius.to_bits().hash(&mut h);
                    s.velocity.map(f32::to_bits).hash(&mut h);
                    s.influence.to_bits().hash(&mut h);
                    s.owner.hash(&mut h);
                }
                h.finish()
            };
            self.sources = sources;
            self.kernels = kernels;
            self.index = index;
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }
    pub fn sample(&self, p: [f32; 2], target: Option<u32>) -> FlowSample {
        if self.is_empty() || !p.iter().all(|x| x.is_finite()) {
            return FlowSample::default();
        }
        let mut sum = [0.0; 2];
        let mut weight = 0.0;
        for &i in self.index.at(p) {
            let k = self.kernels[i];
            if k.owner.is_some() && k.owner == target {
                continue;
            }
            let d = [p[0] - k.position[0], p[1] - k.position[1]];
            let edge = 1.0 - (d[0] * d[0] + d[1] * d[1]) * k.inv_radius2;
            if edge <= 0.0 {
                continue;
            }
            let w = edge * edge;
            weight += w * k.weight;
            sum[0] += w * k.weighted_velocity[0];
            sum[1] += w * k.weighted_velocity[1];
        }
        if weight > 0.0 {
            FlowSample {
                velocity: [sum[0] / weight, sum[1] / weight],
                coverage: weight.min(1.0),
            }
        } else {
            FlowSample::default()
        }
    }
    /// Conservative object-level rejection before sampling its joints. No allocation.
    pub fn intersects_circle(&self, p: [f32; 2], radius: f32, target: Option<u32>) -> bool {
        self.sources.iter().any(|k| {
            if k.influence == 0.0 || (k.owner.is_some() && k.owner == target) {
                return false;
            }
            let dx = p[0] - k.position[0];
            let dy = p[1] - k.position[1];
            dx * dx + dy * dy <= (radius + k.radius) * (radius + k.radius)
        })
    }
}
