//! Persistent GPU addresses for object art. Exact comparisons also catch editor
//! and destruction changes without relying on callers to increment a revision.
use crate::{fracture::Raster, physics::MAX_BODY_PIXELS};
use std::collections::HashMap;
#[derive(Default)]
pub struct BodyPixelCache {
    entries: HashMap<(u32, bool), Entry>,
    end: usize,
    pub uploads: Vec<(usize, Vec<u32>)>,
}
struct Entry {
    extended: bool,
    offset: usize,
    capacity: usize,
    cells: Vec<u8>,
    colors: Vec<u32>,
    trunk: Vec<u8>,
    grid: Vec<[f32; 2]>,
}
impl BodyPixelCache {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Reserve worst-case space for this frame before assigning any addresses.
    /// Reclaim the arena atomically, so no instance can reference an old address.
    pub fn begin_frame(&mut self, required: usize) {
        self.uploads.clear();
        if self.end.saturating_add(required) > MAX_BODY_PIXELS {
            self.clear();
        }
    }
    pub fn additional(&self, id: u32, grid: bool, len: usize) -> usize {
        if self
            .entries
            .get(&(id, grid))
            .is_some_and(|e| e.capacity >= len)
        {
            0
        } else {
            len
        }
    }
    pub fn retain_objects(&mut self, ids: &std::collections::HashSet<u32>) {
        self.entries.retain(|(id, _), _| ids.contains(id));
    }
    fn entry(&mut self, key: (u32, bool), len: usize) -> &mut Entry {
        let replace = self.entries.get(&key).is_none_or(|e| e.capacity < len);
        if replace {
            let offset = self.end;
            self.end += len;
            assert!(
                self.end <= MAX_BODY_PIXELS,
                "object GPU pixel budget exceeded"
            );
            self.entries.insert(
                key,
                Entry {
                    extended: false,
                    offset,
                    capacity: len,
                    cells: Vec::new(),
                    colors: Vec::new(),
                    trunk: Vec::new(),
                    grid: Vec::new(),
                },
            );
        }
        self.entries.get_mut(&key).unwrap()
    }
    pub fn raster(&mut self, id: u32, r: &Raster) -> usize {
        let e = self.entry((id, false), r.cells.len());
        let offset = e.offset;
        if e.cells != r.cells || e.colors != r.colors || e.trunk != r.trunk {
            e.extended = r.cells.iter().any(|m| *m >= 32);
            e.cells.clone_from(&r.cells);
            e.colors.clone_from(&r.colors);
            e.trunk.clone_from(&r.trunk);
            let pixels = r
                .cells
                .iter()
                .enumerate()
                .map(|(i, _)| r.packed_pixel(i))
                .collect();
            self.uploads.push((offset, pixels));
        }
        offset
    }
    pub fn extended(&self, id: u32) -> bool {
        self.entries.get(&(id, false)).is_some_and(|e| e.extended)
    }
    pub fn grid(&mut self, id: u32, grid: &[[f32; 2]]) -> usize {
        let e = self.entry((id, true), grid.len() * 2);
        let offset = e.offset;
        if e.grid != grid {
            e.grid.clear();
            e.grid.extend_from_slice(grid);
            self.uploads.push((
                offset,
                grid.iter().flat_map(|q| q.map(f32::to_bits)).collect(),
            ));
        }
        offset
    }
}
