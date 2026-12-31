//! Coarse environment classification and persistent overrides; no game materials or colors.
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, VecDeque},
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Region {
    #[default]
    Auto,
    Outside,
    Cave,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Regions {
    pub cells: BTreeMap<u32, Region>,
    pub feather: u16,
    #[serde(skip)]
    pub revision: u64,
}
impl Default for Regions {
    fn default() -> Self {
        Self {
            cells: BTreeMap::new(),
            feather: 32,
            revision: 0,
        }
    }
}
impl Regions {
    pub fn get(&self, key: u32) -> Region {
        self.cells.get(&key).copied().unwrap_or_default()
    }
    pub fn set(&mut self, key: u32, value: Region) -> bool {
        if self.get(key) == value {
            return false;
        }
        if value == Region::Auto {
            self.cells.remove(&key);
        } else {
            self.cells.insert(key, value);
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn set_feather(&mut self, value: u16) -> bool {
        let value = value.clamp(16, 96);
        if value == self.feather {
            return false;
        }
        self.feather = value;
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn valid(&self, len: u32) -> bool {
        (16..=96).contains(&self.feather)
            && self
                .cells
                .iter()
                .all(|(&k, &v)| k < len && v != Region::Auto)
    }
}
fn neighbours(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let x = i % w;
    let y = i / w;
    [
        (x > 0).then_some(i.wrapping_sub(1)),
        (x + 1 < w).then_some(i + 1),
        (y > 0).then_some(i.wrapping_sub(w)),
        (y + 1 < h).then_some(i + w),
    ]
    .into_iter()
    .flatten()
}
/// Sky-connected covered paths accumulate cost; a narrow portal never floods a whole cave outdoors.
/// All geometry and distances are in coarse cells supplied by the caller (16 world pixels here).
pub fn classify(w: usize, h: usize, solid: &[bool], sky: &[bool]) -> Vec<u8> {
    assert_eq!(solid.len(), w * h);
    assert_eq!(sky.len(), w * h);
    let mut clearance = vec![u16::MAX; w * h];
    let mut queue = VecDeque::new();
    for (i, &b) in solid.iter().enumerate() {
        if b {
            clearance[i] = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        for j in neighbours(i, w, h) {
            if clearance[j] > clearance[i].saturating_add(1) {
                clearance[j] = clearance[i] + 1;
                queue.push_back(j);
            }
        }
    }
    let mut dist = vec![u32::MAX; w * h];
    let mut heap = BinaryHeap::new();
    for i in 0..w * h {
        if sky[i] && !solid[i] {
            dist[i] = 0;
            heap.push(Reverse((0u32, i)));
        }
    }
    while let Some(Reverse((d, i))) = heap.pop() {
        if d != dist[i] {
            continue;
        }
        for j in neighbours(i, w, h) {
            if solid[j] {
                continue;
            }
            let c = (clearance[j] as u32).min(16) * 16 + 8;
            let cost = (16 * 32 * 32 * 16 / (c * c)).clamp(16, 768);
            let next = d + cost;
            if next < dist[j] {
                dist[j] = next;
                heap.push(Reverse((next, j)));
            }
        }
    }
    let mut result = vec![255; w * h];
    queue.clear();
    let mut filled = vec![false; w * h];
    for i in 0..w * h {
        if !solid[i] {
            let t = ((dist[i] as f32 / 16.0 - 32.0) / 128.0).clamp(0.0, 1.0);
            result[i] = (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8;
            filled[i] = true;
            queue.push_back(i);
        }
    }
    // Solid cuts inherit the surrounding environment; their own opacity is not a cave label.
    while let Some(i) = queue.pop_front() {
        for j in neighbours(i, w, h) {
            if !filled[j] {
                filled[j] = true;
                result[j] = result[i];
                queue.push_back(j);
            }
        }
    }
    result
}
pub fn smooth(w: usize, h: usize, values: &mut [u8], radius: usize) {
    let radius = radius.clamp(1, 6);
    let mut tmp = vec![0; values.len()];
    for _ in 0..2 {
        for y in 0..h {
            for x in 0..w {
                let a = x.saturating_sub(radius);
                let b = (x + radius + 1).min(w);
                tmp[y * w + x] = (values[y * w + a..y * w + b]
                    .iter()
                    .map(|v| *v as u32)
                    .sum::<u32>()
                    / (b - a) as u32) as u8;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let a = y.saturating_sub(radius);
                let b = (y + radius + 1).min(h);
                values[y * w + x] =
                    ((a..b).map(|yy| tmp[yy * w + x] as u32).sum::<u32>() / (b - a) as u32) as u8;
            }
        }
    }
}
