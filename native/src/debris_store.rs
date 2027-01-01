//! Chunk-owned dormant debris. Only moving bodies and viewport grains spend live budgets.
use crate::{
    fracture::{Raster, ReleasedPixel, Voxel, components},
    physics::{BodyKind, MAX_BODIES, PX, Physics},
    simulation::Grain,
    world::{Key, World},
};
use rapier2d::prelude::*;
use std::collections::HashMap;
#[derive(Default)]
pub struct DebrisStore {
    pub rocks: HashMap<Key, Vec<Raster>>,
    pub grains: HashMap<Key, Vec<Grain>>,
}
fn key(x: f32, y: f32) -> Key {
    (
        (x.floor() as i32).div_euclid(128),
        (y.floor() as i32).div_euclid(128),
    )
}
fn near(r: &Raster, point: [f32; 2], radius: f32) -> bool {
    point[0] + radius >= r.origin[0] as f32
        && point[1] + radius >= r.origin[1] as f32
        && point[0] - radius <= (r.origin[0] + r.width as i32) as f32
        && point[1] - radius <= (r.origin[1] + r.height as i32) as f32
}
fn own(r: &Raster, x: i32, y: i32) -> bool {
    let x = x - r.origin[0];
    let y = y - r.origin[1];
    x >= 0
        && y >= 0
        && x < r.width as i32
        && y < r.height as i32
        && r.cells[y as usize * r.width + x as usize] != 0
}
fn supported(r: &Raster, world: &World) -> bool {
    r.voxels()
        .iter()
        .any(|v| !own(r, v.x, v.y + 1) && world.solid(v.x, v.y + 1))
}
fn surviving(r: &Raster, world: &World) -> Vec<Voxel> {
    r.voxels()
        .into_iter()
        .filter(|v| {
            let i = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
            world.get(v.x, v.y) == Some(v.mat)
                && world.color(v.x, v.y) == r.colors.get(i).copied().unwrap_or(0)
        })
        .collect()
}
/// Inverse sample into a dense world mask, then correct the small area rounding
/// error at the outer boundary. Palette values and the number of cells are exact.
fn world_raster(r: &Raster, pose: &Pose, world: &World) -> Option<Raster> {
    let half = Vector::new(r.width as f32, r.height as f32) * 0.5 / PX;
    let corners = [[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]]
        .map(|s| pose.transform_point(Vector::new(half.x * s[0], half.y * s[1])) * PX);
    let minx = corners.iter().map(|p| p.x.floor() as i32).min()?;
    let maxx = corners.iter().map(|p| p.x.ceil() as i32).max()?;
    let miny = corners.iter().map(|p| p.y.floor() as i32).min()?;
    let maxy = corners.iter().map(|p| p.y.ceil() as i32).max()?;
    if maxx - minx > 500 || maxy - miny > 500 {
        return None;
    }
    let mut values: HashMap<(i32, i32), (u8, u32)> = HashMap::new();
    for y in miny..maxy {
        for x in minx..maxx {
            if world.get(x, y) != Some(0) {
                continue;
            }
            let local =
                pose.inverse_transform_point(Vector::new(x as f32 + 0.5, y as f32 + 0.5) / PX) * PX;
            let mat = r.at(local.x, local.y);
            if mat == 0 || mat == 14 {
                continue;
            }
            let xx = (local.x + r.width as f32 * 0.5).floor() as usize;
            let yy = (local.y + r.height as f32 * 0.5).floor() as usize;
            values.insert(
                (x, y),
                (mat, r.colors.get(yy * r.width + xx).copied().unwrap_or(0)),
            );
        }
    }
    let target = r.count();
    if values.is_empty() {
        return None;
    }
    // Deterministic boundary correction avoids duplicate forward-splatted cells.
    for _ in 0..8 {
        if values.len() == target {
            break;
        }
        let mut boundary = Vec::new();
        for (&(x, y), &color) in &values {
            for (dx, dy) in [(0, -1), (-1, 0), (1, 0), (0, 1)] {
                let q = (x + dx, y + dy);
                if !values.contains_key(&q) && world.get(q.0, q.1) == Some(0) {
                    boundary.push((q, (x, y), color));
                }
            }
        }
        boundary.sort_unstable_by_key(|&(q, p, _)| (q.1, q.0, p.1, p.0));
        if values.len() < target {
            for (q, _, color) in boundary {
                values.entry(q).or_insert(color);
                if values.len() == target {
                    break;
                }
            }
        } else {
            for (_, p, _) in boundary {
                values.remove(&p);
                if values.len() == target {
                    break;
                }
            }
        }
    }
    if values.len() != target {
        return None;
    }
    let voxels: Vec<_> = values
        .iter()
        .map(|(&(x, y), &(mat, _))| Voxel { x, y, mat })
        .collect();
    let mut baked = Raster::from_full_voxels(&voxels)?;
    baked.colors = vec![0; baked.cells.len()];
    for ((x, y), (_, color)) in values {
        baked.colors
            [(y - baked.origin[1]) as usize * baked.width + (x - baked.origin[0]) as usize] = color;
    }
    Some(baked)
}
impl Physics {
    /// Return slots by baking resting rock into chunk cells. Under pressure only,
    /// older moving fragments may become loose gravel; intact rocks are excluded.
    pub fn compact_rocks(&mut self, world: &mut World, reserve: usize, pressure: bool) -> usize {
        let held = self.held_prop_id();
        let mut freed = 0;
        let mut i = 0;
        while i < self.props.len() && freed < 8 {
            if pressure && self.props.len() + reserve <= MAX_BODIES {
                break;
            }
            let p = &self.props[i];
            let b = &self.scene.bodies[p.handle];
            let mineral = pressure
                && matches!(p.kind, BodyKind::TerrainChunk | BodyKind::Rock)
                && p.raster
                    .as_ref()
                    .is_some_and(|r| r.cells.iter().all(|m| matches!(*m, 0 | 2)));
            let eligible = p.physics_enabled
                && p.destructible
                && (p.kind == BodyKind::StoneFragment || mineral)
                && held != Some(p.id)
                && p.fracture_cooldown <= 0.0;
            let resting = b.is_sleeping()
                || (!b.is_enabled())
                || (b.linvel().length() * PX < 1.5 && b.angvel().abs() < 0.04);
            if !eligible || !pressure && !resting {
                i += 1;
                continue;
            }
            let baked = if resting {
                p.raster
                    .as_ref()
                    .and_then(|r| world_raster(r, b.position(), world))
            } else {
                None
            };
            if let Some(r) = baked {
                for v in r.voxels() {
                    let j = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
                    world.set_colored(v.x, v.y, v.mat, r.colors[j]);
                }
                let bucket = key(r.origin[0] as f32, r.origin[1] as f32);
                self.debris_store.rocks.entry(bucket).or_default().push(r);
            } else if pressure {
                let Some(r) = p.raster.as_ref() else {
                    i += 1;
                    continue;
                };
                let pose = *b.position();
                let velocity = b.linvel();
                let omega = b.angvel();
                let com = b.center_of_mass();
                for v in r.voxels() {
                    let local = Vector::new(
                        (v.x - r.origin[0]) as f32 + 0.5 - r.width as f32 * 0.5,
                        (v.y - r.origin[1]) as f32 + 0.5 - r.height as f32 * 0.5,
                    ) / PX;
                    let pos = pose.transform_point(local);
                    let d = pos - com;
                    let speed = (velocity + Vector::new(-d.y, d.x) * omega) * PX;
                    let j = (v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize;
                    self.released_pixels.push(ReleasedPixel {
                        x: pos.x * PX,
                        y: pos.y * PX,
                        vx: speed.x,
                        vy: speed.y,
                        mat: crate::fracture::debris(v.mat),
                        color: r.colors.get(j).copied().unwrap_or(0),
                    });
                }
            } else {
                i += 1;
                continue;
            }
            let p = self.props.swap_remove(i);
            self.scene.remove_body(p.handle);
            freed += 1;
        }
        freed
    }
    pub fn wake_rocks(&mut self, world: &mut World, point: [f32; 2], radius: f32, force: bool) {
        let centre = key(point[0], point[1]);
        let reach = (radius / 128.0).ceil() as i32 + 4;
        let buckets: Vec<_> = self
            .debris_store
            .rocks
            .keys()
            .copied()
            .filter(|k| (k.0 - centre.0).abs() <= reach && (k.1 - centre.1).abs() <= reach)
            .collect();
        let old_changes = world.structural_changes.len();
        let mut processed = 0;
        for key in buckets {
            let Some(records) = self.debris_store.rocks.remove(&key) else {
                continue;
            };
            let mut keep = Vec::new();
            for r in records {
                if !near(&r, point, radius) {
                    keep.push(r);
                    continue;
                }
                let voxels = surviving(&r, world);
                if voxels.is_empty() {
                    continue;
                }
                if processed >= if force { 64 } else { 32 }
                    || !force && voxels.len() == r.count() && supported(&r, world)
                {
                    keep.push(r);
                    continue;
                }
                processed += 1;
                let groups = components(voxels);
                if self.props.len() + groups.len() > MAX_BODIES - 16 {
                    for group in groups {
                        for v in group {
                            world.set(v.x, v.y, crate::fracture::debris(v.mat));
                        }
                    }
                    continue;
                }
                for group in groups {
                    let mut next = Raster::from_full_voxels(&group).unwrap();
                    next.copy_colors_from(&r);
                    for v in &group {
                        world.set(v.x, v.y, 0);
                    }
                    if let Some(id) = self.spawn_raster(next.clone()) {
                        let p = self.props.iter_mut().find(|p| p.id == id).unwrap();
                        p.kind = BodyKind::StoneFragment;
                        p.fracture_cooldown = if force { 0.0 } else { 0.25 };
                    } else {
                        for v in group {
                            world.set(v.x, v.y, crate::fracture::debris(v.mat));
                        }
                    }
                }
            }
            if !keep.is_empty() {
                self.debris_store.rocks.insert(key, keep);
            }
        }
        world.structural_changes.truncate(old_changes);
    }
    pub fn flush_debris(&mut self, grains: &mut Vec<Grain>, tick: u64, seed: u32) {
        let released = std::mem::take(&mut self.released_pixels);
        for (i, p) in released.into_iter().enumerate() {
            let seed = crate::noise::Noise(seed ^ tick as u32)
                .hash((p.x * 19.0) as i32 ^ i as i32, (p.y * 37.0) as i32)
                .max(1);
            let rand =
                |salt| crate::noise::Noise(seed).hash(salt, 29) as f32 / u32::MAX as f32 - 0.5;
            let leaf = p.mat == 14;
            let g = Grain {
                ember: 0.0,
                burning: 0.0,
                color: p.color,
                seed,
                x: p.x + if leaf { rand(1) * 0.9 } else { 0.0 },
                y: p.y + if leaf { rand(2) * 0.9 } else { 0.0 },
                vx: p.vx + if leaf { rand(3) * 45.0 } else { 0.0 },
                vy: p.vy + if leaf { rand(4) * 32.0 } else { 0.0 },
                mat: p.mat,
            };
            if grains.len() < 24000 {
                grains.push(g);
            } else {
                self.debris_store
                    .grains
                    .entry(key(g.x, g.y))
                    .or_default()
                    .push(g);
            }
        }
    }
    pub fn stream_grains(&mut self, grains: &mut Vec<Grain>, camera: [f32; 2]) {
        let active = |g: &Grain| {
            g.x >= camera[0] - 128.0
                && g.x <= camera[0] + 528.0
                && g.y >= camera[1] - 128.0
                && g.y <= camera[1] + 428.0
        };
        let mut i = 0;
        while i < grains.len() {
            if active(&grains[i]) {
                i += 1;
            } else {
                let g = grains.swap_remove(i);
                self.debris_store
                    .grains
                    .entry(key(g.x, g.y))
                    .or_default()
                    .push(g);
            }
        }
        let keys: Vec<_> = self
            .debris_store
            .grains
            .keys()
            .copied()
            .filter(|&(x, y)| {
                x * 128 + 128 >= camera[0] as i32 - 128
                    && x * 128 <= camera[0] as i32 + 528
                    && y * 128 + 128 >= camera[1] as i32 - 128
                    && y * 128 <= camera[1] as i32 + 428
            })
            .collect();
        for key in keys {
            let Some(stored) = self.debris_store.grains.get_mut(&key) else {
                continue;
            };
            let mut keep = Vec::new();
            for g in stored.drain(..) {
                if active(&g) && grains.len() < 24000 {
                    grains.push(g);
                } else {
                    keep.push(g);
                }
            }
            *stored = keep;
            if stored.is_empty() {
                self.debris_store.grains.remove(&key);
            }
        }
    }
    pub fn compact_grains(&self, world: &mut World, grains: &mut Vec<Grain>) {
        let mut i = 0;
        let mut count = 0;
        while i < grains.len() && count < 1024 {
            let g = &grains[i];
            if matches!(g.mat, 3 | 4 | 5 | 7 | 11) && g.vx.abs() < 8.0 && g.vy.abs() < 8.0 {
                let x = g.x.floor() as i32;
                let y = g.y.floor() as i32;
                if world.get(x, y) == Some(0)
                    && world
                        .get(x, y + 1)
                        .is_some_and(crate::reactive_liquids::solid_material)
                    && !self.point_solid(g.x, g.y)
                    && crate::granular::downhill(world, self, x, y, g.mat, false, 1).is_none()
                {
                    world.set(x, y, g.mat);
                    grains.swap_remove(i);
                    count += 1;
                    continue;
                }
            }
            i += 1;
        }
    }
}
