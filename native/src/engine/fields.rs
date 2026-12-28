//! Bounded spatial fields. Caller supplies consistent position/acceleration units.
//! This initial model supplies external acceleration; contacts/integration own forces.
use super::material::FieldResponse;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MAX_SOURCES: usize = 128;
const BIN: f32 = 128.0;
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
    bins: HashMap<(i32, i32), Vec<usize>>,
    revision: u64,
    acceleration_channel: bool,
    magnetic_channel: bool,
}
fn bin(point: [f32; 2]) -> (i32, i32) {
    (
        (point[0] / BIN).floor() as i32,
        (point[1] / BIN).floor() as i32,
    )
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
    pub fn compiled_count(&self) -> usize {
        self.compiled.len()
    }
    pub fn index_size(&self) -> (usize, usize) {
        (self.bins.len(), self.bins.values().map(Vec::len).sum())
    }
    pub fn candidate_count(&self, point: [f32; 2], response: FieldResponse) -> usize {
        if !self.may_affect(response) {
            return 0;
        }
        self.bins.get(&bin(point)).map_or(0, Vec::len)
    }
    pub fn revision(&self) -> u64 {
        self.revision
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
        let mut bins: HashMap<_, Vec<usize>> = HashMap::new();
        let mut entries = 0;
        for (index, source) in compiled.iter().enumerate() {
            let lo = bin(source.position.map(|p| p - source.radius));
            let hi = bin(source.position.map(|p| p + source.radius));
            entries += ((hi.0 - lo.0 + 1) * (hi.1 - lo.1 + 1)) as usize;
            ensure!(
                entries <= MAX_ENTRIES,
                "field spatial index budget exceeded"
            );
            for y in lo.1..=hi.1 {
                for x in lo.0..=hi.0 {
                    bins.entry((x, y)).or_default().push(index);
                }
            }
        }
        if self.sources != sources {
            self.acceleration_channel = sources
                .iter()
                .any(|s| s.channel == Channel::Acceleration && s.strength != 0.0);
            self.magnetic_channel = sources
                .iter()
                .any(|s| s.channel == Channel::Magnetic && s.strength != 0.0);
            self.sources = sources;
            self.compiled = compiled;
            self.bins = bins;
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
        if let Some(candidates) = self.bins.get(&bin(point)) {
            for &i in candidates {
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
