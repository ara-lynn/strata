//! Bounded structural checks and lossless pixel masks for geological fragments.
use crate::world::World;
use std::collections::{HashSet, VecDeque};
pub const MAX_SIDE: usize = 32;
pub const MAX_FRAGMENT: usize = 768;
#[derive(Clone, Copy, Debug)]
pub struct Voxel {
    pub x: i32,
    pub y: i32,
    pub mat: u8,
}
#[derive(Clone, Debug)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub origin: [i32; 2],
    pub cells: Vec<u8>,
    pub colors: Vec<u32>,
    /// Empty: ordinary solid. Tree masks mark only trunk pixels as actor-solid.
    pub trunk: Vec<u8>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ReleasedPixel {
    #[serde(default)]
    pub color: u32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub mat: u8,
}
pub fn cohesive(mat: u8) -> bool {
    crate::catalog::get().material(mat).cohesive
}
pub fn debris(mat: u8) -> u8 {
    crate::catalog::get().material(mat).debris
}
pub fn density(mat: u8) -> f32 {
    crate::catalog::get().material(mat).density
}
impl Raster {
    /// Bits 5–6 cache the hidden canopy axis; bit 7 is the soft collision mask.
    /// RGB and the low five material bits stay intact.
    pub fn packed_pixel(&self, i: usize) -> u32 {
        let mat = self.cells[i];
        if mat == 0 {
            return 0;
        }
        if mat >= 32 {
            return mat as u32 | (self.colors.get(i).copied().unwrap_or(0) << 8);
        }
        let soft = !self.trunk.is_empty() && self.trunk[i] == 0;
        let bridge = if mat == 8 {
            let q = [
                (i % self.width) as f32 + 0.5 - self.width as f32 * 0.5,
                (i / self.width) as f32 + 0.5 - self.height as f32 * 0.5,
            ];
            crate::branches::canopy_bridge(self, q).map_or(0, |(axis, _)| axis)
        } else {
            0
        };
        mat as u32
            | (bridge << 5)
            | (u32::from(soft) << 7)
            | (self.colors.get(i).copied().unwrap_or(0) << 8)
    }
    pub fn from_voxels(voxels: &[Voxel]) -> Option<Self> {
        Self::from_voxels_limit(voxels, MAX_SIDE)
    }
    pub fn from_full_voxels(voxels: &[Voxel]) -> Option<Self> {
        Self::from_voxels_limit(voxels, 512)
    }
    fn from_voxels_limit(voxels: &[Voxel], limit: usize) -> Option<Self> {
        let minx = voxels.iter().map(|p| p.x).min()?;
        let miny = voxels.iter().map(|p| p.y).min()?;
        let width = (voxels.iter().map(|p| p.x).max()? - minx + 1) as usize;
        let height = (voxels.iter().map(|p| p.y).max()? - miny + 1) as usize;
        if width > limit || height > limit {
            return None;
        }
        let mut cells = vec![0; width * height];
        for p in voxels {
            cells[(p.y - miny) as usize * width + (p.x - minx) as usize] = p.mat;
        }
        Some(Self {
            width,
            height,
            origin: [minx, miny],
            colors: Vec::new(),
            trunk: Vec::new(),
            cells,
        })
    }
    pub fn copy_colors_from(&mut self, source: &Self) {
        let colors = source.colors.len() == source.cells.len();
        let trunk = source.trunk.len() == source.cells.len();
        if colors {
            self.colors = vec![0; self.cells.len()];
        }
        if trunk {
            self.trunk = vec![0; self.cells.len()];
        }
        for y in 0..self.height {
            for x in 0..self.width {
                let sx = self.origin[0] + x as i32 - source.origin[0];
                let sy = self.origin[1] + y as i32 - source.origin[1];
                if sx >= 0 && sy >= 0 && sx < source.width as i32 && sy < source.height as i32 {
                    let a = y * self.width + x;
                    let b = sy as usize * source.width + sx as usize;
                    if colors {
                        self.colors[a] = source.colors[b];
                    }
                    if trunk {
                        self.trunk[a] = source.trunk[b];
                    }
                }
            }
        }
    }
    pub fn actor_solid_at(&self, x: f32, y: f32) -> bool {
        let xx = (x + self.width as f32 * 0.5).floor() as i32;
        let yy = (y + self.height as f32 * 0.5).floor() as i32;
        !matches!(self.at(x, y), 0 | 14)
            && (self.trunk.is_empty()
                || xx >= 0
                    && yy >= 0
                    && xx < self.width as i32
                    && yy < self.height as i32
                    && self.trunk[yy as usize * self.width + xx as usize] != 0)
    }
    /// Compatibility for trees from saves predating explicit trunk masks.
    pub(crate) fn normalize_trunk_mask(&mut self) {
        if !self.trunk.is_empty()
            && !self
                .cells
                .iter()
                .enumerate()
                .any(|(i, m)| matches!(m, 8 | 15) && self.trunk[i] != 0)
        {
            for (i, m) in self.cells.iter().enumerate() {
                self.trunk[i] = u8::from(matches!(m, 8 | 15));
            }
        }
    }
    pub fn infer_trunk(&mut self) {
        if !self.trunk.is_empty() {
            return;
        }
        self.trunk = vec![0; self.cells.len()];
        let mut core = Vec::new();
        for y in 2..self.height.saturating_sub(2) {
            for x in 2..self.width.saturating_sub(2) {
                if (-2..=2).all(|dy| {
                    (-2..=2).all(|dx| {
                        matches!(
                            self.cells
                                [(y as i32 + dy) as usize * self.width + (x as i32 + dx) as usize],
                            8 | 15
                        )
                    })
                }) {
                    core.push((x, y));
                }
            }
        }
        for (x, y) in core {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    self.trunk[(y as i32 + dy) as usize * self.width + (x as i32 + dx) as usize] =
                        1;
                }
            }
        }
    }
    pub fn count(&self) -> usize {
        self.cells.iter().filter(|&&m| m != 0 && m != 14).count()
    }
    pub fn mass(&self) -> f32 {
        let catalog_lease = crate::catalog::get();
        let materials = catalog_lease.material_table();
        self.cells
            .iter()
            .filter(|&&m| m != 0)
            .map(|&m| materials[m as usize].density / 256.0)
            .sum()
    }
    pub fn at(&self, x: f32, y: f32) -> u8 {
        let x = (x + self.width as f32 * 0.5).floor() as i32;
        let y = (y + self.height as f32 * 0.5).floor() as i32;
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            0
        } else {
            self.cells[y as usize * self.width + x as usize]
        }
    }
    pub fn voxels(&self) -> Vec<Voxel> {
        self.cells
            .iter()
            .enumerate()
            .filter(|&(_, m)| *m != 0)
            .map(|(i, &mat)| Voxel {
                x: self.origin[0] + (i % self.width) as i32,
                y: self.origin[1] + (i / self.width) as i32,
                mat,
            })
            .collect()
    }
    pub fn split(&self) -> Vec<Self> {
        let horizontal = self.width >= self.height;
        let dim = if horizontal { self.width } else { self.height } as i32;
        if dim < 2 {
            return vec![self.clone()];
        }
        let mut groups = [Vec::new(), Vec::new()];
        for v in self.voxels() {
            let x = v.x - self.origin[0];
            let y = v.y - self.origin[1];
            let axis = if horizontal { x } else { y };
            let along = if horizontal { y } else { x };
            let cut = (dim / 2 + (along.div_euclid(3) % 3) - 1).clamp(1, dim - 1);
            groups[usize::from(axis >= cut)].push(v);
        }
        groups
            .into_iter()
            .flat_map(components)
            .filter_map(|v| Self::from_full_voxels(&v))
            .collect()
    }
}
pub fn components(voxels: Vec<Voxel>) -> Vec<Vec<Voxel>> {
    let mut map: std::collections::HashMap<_, _> =
        voxels.into_iter().map(|p| ((p.x, p.y), p)).collect();
    let mut keys: Vec<_> = map.keys().copied().collect();
    keys.sort_unstable();
    let mut out = Vec::new();
    for key in keys {
        let Some(first) = map.remove(&key) else {
            continue;
        };
        let mut found = vec![first];
        let mut q = VecDeque::from([first]);
        while let Some(p) = q.pop_front() {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(v) = map.remove(&(p.x + dx, p.y + dy)) {
                    found.push(v);
                    q.push_back(v);
                }
            }
        }
        out.push(found);
    }
    out
}
pub fn impact_pieces(voxels: Vec<Voxel>) -> Vec<Raster> {
    let mut tiles: std::collections::BTreeMap<_, Vec<Voxel>> = std::collections::BTreeMap::new();
    for v in voxels {
        tiles
            .entry((v.x.div_euclid(16), v.y.div_euclid(16)))
            .or_default()
            .push(v);
    }
    let mut queue: VecDeque<_> = tiles
        .into_values()
        .flat_map(components)
        .map(|v| Raster::from_voxels(&v).expect("16-pixel impact tile"))
        .collect();
    let mut out = Vec::new();
    while let Some(r) = queue.pop_front() {
        if r.count() > 120 {
            let parts = r.split();
            if parts.len() > 1 {
                queue.extend(parts);
                continue;
            }
        }
        out.push(r);
    }
    out
}
/// Unknown neighbours, anchors, large bodies and the local search boundary are
/// supports. No scan expands into the whole world or detaches a complete layer.
/// A background anchor cannot suspend a single isolated unit of cohesive ground.
pub fn isolated_ground(world: &World, x: i32, y: i32) -> Option<u8> {
    let mat = world.get(x, y)?;
    if !cohesive(mat) {
        return None;
    }
    crate::engine::grid_connectivity::isolated4([x, y], |x, y| {
        world.get(x, y).map(crate::reactive_liquids::solid_material)
    })
    .then_some(mat)
}
pub fn detached(world: &World, removed: &[(i32, i32)]) -> Vec<Raster> {
    let mut seen = HashSet::new();
    let mut supported = HashSet::new();
    let mut out = Vec::new();
    let mut budget = 12000usize;
    for &(rx, ry) in removed {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let seed = (rx + dx, ry + dy);
            if seen.contains(&seed) || !world.get(seed.0, seed.1).is_some_and(cohesive) {
                continue;
            }
            if let Some(mat) = isolated_ground(world, seed.0, seed.1) {
                if budget == 0 {
                    return out;
                }
                budget -= 1;
                seen.insert(seed);
                out.push(
                    Raster::from_voxels(&[Voxel {
                        x: seed.0,
                        y: seed.1,
                        mat,
                    }])
                    .unwrap(),
                );
                continue;
            }
            let mut q = VecDeque::from([seed]);
            let mut pixels = Vec::new();
            let mut visited = vec![seed];
            let mut held = false;
            seen.insert(seed);
            while let Some((x, y)) = q.pop_front() {
                if budget == 0 {
                    return out;
                }
                budget -= 1;
                let Some(mat) = world.get(x, y) else {
                    held = true;
                    break;
                };
                if !cohesive(mat) {
                    continue;
                }
                pixels.push(Voxel { x, y, mat });
                if (x - rx).abs() > 32
                    || (y - ry).abs() > 32
                    || pixels.len() > MAX_FRAGMENT
                    || world.anchored(x, y)
                {
                    held = true;
                    break;
                }
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let next = (x + dx, y + dy);
                    if supported.contains(&next) {
                        held = true;
                        break;
                    }
                    match world.get(next.0, next.1) {
                        None => {
                            held = true;
                        }
                        Some(m) if cohesive(m) && seen.insert(next) => {
                            q.push_back(next);
                            visited.push(next);
                        }
                        _ => {}
                    }
                }
                if held {
                    break;
                }
            }
            if held {
                supported.extend(visited);
            } else if let Some(r) = Raster::from_voxels(&pixels) {
                out.push(r);
            }
        }
    }
    out
}
