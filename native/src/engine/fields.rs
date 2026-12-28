//! Bounded spatial fields. Caller supplies consistent position/acceleration units.
//! This initial model supplies external acceleration; contacts/integration own forces.
use super::material::FieldResponse;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Borrowed forcing registries shared by lightweight solver adapters.
#[derive(Clone, Copy)]
pub struct ForceSources<'a> {
    pub fields: &'a Fields,
    pub flows: &'a super::flows::Flows,
}

pub const MAX_SOURCES: usize = 128;
const MAX_ENTRIES: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Acceleration,
    Magnetic,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadialSource {
    pub id: u32,
    pub position: [f32; 2],
    pub radius: f32,
    pub core_radius: f32,
    /// Positive attracts, negative repels. Magnitude is acceleration at unit response.
    pub strength: f32,
    pub channel: Channel,
    /// Exclusion only: this first model is world-fixed, not attached to the owner.
    #[serde(default)]
    pub owner: Option<u32>,
}
impl RadialSource {
    fn valid(self) -> bool {
        self.id != 0
            && self
                .position
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
            && self.radius.is_finite()
            && (0.01..=1024.0).contains(&self.radius)
            && self.core_radius.is_finite()
            && self.core_radius >= 0.01
            && self.core_radius <= self.radius
            && self.strength.is_finite()
            && self.strength.abs() <= 6000.0
    }
    pub fn sample(self, point: [f32; 2], response: FieldResponse, target: Option<u32>) -> [f32; 2] {
        if self.owner.is_some() && self.owner == target {
            return [0.0; 2];
        }
        let coupling = match self.channel {
            Channel::Acceleration => 1.0,
            Channel::Magnetic => response.magnetic,
        };
        if coupling == 0.0 || self.strength == 0.0 {
            return [0.0; 2];
        }
        let d = [self.position[0] - point[0], self.position[1] - point[1]];
        let r2 = d[0] * d[0] + d[1] * d[1];
        if r2 >= self.radius * self.radius || !r2.is_finite() {
            return [0.0; 2];
        }
        let edge = 1.0 - r2 / (self.radius * self.radius);
        let scale = coupling * self.strength * edge * edge / r2.sqrt().max(self.core_radius);
        [d[0] * scale, d[1] * scale]
    }
}

#[derive(Default)]
pub struct Fields {
    sources: Vec<RadialSource>,
    compiled: Vec<RadialSource>,
    index: super::field_index::FieldIndex,
    revision: u64,
    content_stamp: u64,
    acceleration_channel: bool,
    magnetic_channel: bool,
}
impl Fields {
    pub fn sources(&self) -> &[RadialSource] {
        &self.sources
    }
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
    /// Reject a whole registry before hashing a spatial bin when all channels are irrelevant.
    pub fn may_affect(&self, response: FieldResponse) -> bool {
        self.acceleration_channel || (self.magnetic_channel && response.magnetic != 0.0)
    }
    /// Conservative broad phase for an active solver region; no bin lookup per cell
    /// when every source is distant, cancelled, excluded, or of an unrelated channel.
    pub fn intersects_circle(
        &self,
        center: [f32; 2],
        radius: f32,
        response: FieldResponse,
        target: Option<u32>,
    ) -> bool {
        self.may_affect(response)
            && self.compiled.iter().any(|s| {
                if (s.owner.is_some() && s.owner == target)
                    || (s.channel == Channel::Magnetic && response.magnetic == 0.0)
                {
                    return false;
                }
                let d = [s.position[0] - center[0], s.position[1] - center[1]];
                let reach = s.radius + radius;
                d[0] * d[0] + d[1] * d[1] <= reach * reach
            })
    }
    pub fn kernels(&self) -> &[RadialSource] {
        &self.compiled
    }
    pub fn compiled_count(&self) -> usize {
        self.compiled.len()
    }
    pub fn index_size(&self) -> (usize, usize) {
        self.index.size()
    }
    pub fn candidate_count(&self, point: [f32; 2], response: FieldResponse) -> usize {
        if !self.may_affect(response) {
            return 0;
        }
        self.index.at(point).len()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Portable cache context, compiled on edits; not a security fingerprint.
    pub fn content_stamp(&self) -> u64 {
        self.content_stamp
    }

    /// Validation/index construction precedes publication. Failure keeps the old registry.
    pub fn replace(&mut self, mut sources: Vec<RadialSource>) -> Result<()> {
        ensure!(sources.len() <= MAX_SOURCES, "too many field sources");
        sources.sort_unstable_by_key(|s| s.id);
        let mut ids = HashSet::new();
        let mut kernels = HashMap::new();
        let mut compiled: Vec<RadialSource> = Vec::new();
        // Coincident linear fields share a kernel. Compile once, not per particle.
        // Channel and owner exclusion are part of the key; unlike fields never merge.
        for source in &sources {
            ensure!(
                source.valid() && ids.insert(source.id),
                "invalid/duplicate field source"
            );
            let key = (
                source.position.map(f32::to_bits),
                source.radius.to_bits(),
                source.core_radius.to_bits(),
                source.channel as u8,
                source.owner,
            );
            let index = *kernels.entry(key).or_insert_with(|| {
                compiled.push(RadialSource {
                    strength: 0.0,
                    ..*source
                });
                compiled.len() - 1
            });
            compiled[index].strength += source.strength;
        }
        compiled.retain(|s| s.strength != 0.0);
        let index = super::field_index::FieldIndex::build(
            compiled.iter().map(|s| (s.position, s.radius)),
            MAX_ENTRIES,
        )?;
        if self.sources != sources {
            self.acceleration_channel = sources
                .iter()
                .any(|s| s.channel == Channel::Acceleration && s.strength != 0.0);
            self.magnetic_channel = sources
                .iter()
                .any(|s| s.channel == Channel::Magnetic && s.strength != 0.0);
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
                    s.core_radius.to_bits().hash(&mut h);
                    s.strength.to_bits().hash(&mut h);
                    (s.channel as u8).hash(&mut h);
                    s.owner.hash(&mut h);
                }
                h.finish()
            };
            self.sources = sources;
            self.compiled = compiled;
            self.index = index;
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }
    /// Allocation-free query, stable source order. Empty registry is an O(1) fast path.
    pub fn acceleration(
        &self,
        point: [f32; 2],
        response: FieldResponse,
        target: Option<u32>,
    ) -> [f32; 2] {
        let mut sum = [0.0f32; 2];
        if !self.may_affect(response) || !point.iter().all(|v| v.is_finite()) {
            return sum;
        }
        {
            for &i in self.index.at(point) {
                let a = self.compiled[i].sample(point, response, target);
                sum[0] += a[0];
                sum[1] += a[1];
            }
        }
        // One bound on the resultant, never a source-order dependent per-item clamp.
        let length = sum[0].hypot(sum[1]);
        if length > 6000.0 {
            sum[0] *= 6000.0 / length;
            sum[1] *= 6000.0 / length;
        }
        sum
    }
}
