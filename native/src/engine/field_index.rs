//! Shared bounded spatial index for local numerical fields.
use anyhow::{Result, ensure};
use std::collections::HashMap;
const BIN: f32 = 128.0;
#[derive(Default)]
pub struct FieldIndex {
    bins: HashMap<(i32, i32), Vec<usize>>,
    entries: usize,
}
fn key(p: [f32; 2]) -> (i32, i32) {
    ((p[0] / BIN).floor() as i32, (p[1] / BIN).floor() as i32)
}
impl FieldIndex {
    pub fn build(bounds: impl IntoIterator<Item = ([f32; 2], f32)>, budget: usize) -> Result<Self> {
        let mut out = Self::default();
        for (index, (p, r)) in bounds.into_iter().enumerate() {
            let a = key(p.map(|x| x - r));
            let b = key(p.map(|x| x + r));
            out.entries += ((b.0 - a.0 + 1) * (b.1 - a.1 + 1)) as usize;
            ensure!(out.entries <= budget, "field spatial index budget exceeded");
            for y in a.1..=b.1 {
                for x in a.0..=b.0 {
                    out.bins.entry((x, y)).or_default().push(index);
                }
            }
        }
        Ok(out)
    }
    pub fn at(&self, p: [f32; 2]) -> &[usize] {
        self.bins.get(&key(p)).map_or(&[], Vec::as_slice)
    }
    pub fn size(&self) -> (usize, usize) {
        (self.bins.len(), self.entries)
    }
}
