//! Reactive liquids: sparse fixed-tick cells, GPU-water contact feedback, bounded chemistry.
//! IDs are persistent terrain bytes; streaming, undo and saves need no second particle format.
use crate::particle_contacts::SolidQuery;
use crate::{
    fire::{FireSystem, Fuel},
    physics::Physics,
    terrain::CHUNK,
    world::{Key, World},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
pub const LAVA: u8 = 18;
pub const ACID: u8 = 19;
pub const METAL: u8 = 20;
pub fn is_liquid(m: u8) -> bool {
    matches!(m, LAVA | ACID)
}
pub fn solid_material(m: u8) -> bool {
    m != 0 && !is_liquid(m)
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidParams {
    pub fall_interval: u8,
    pub fall_steps: u8,
    pub spread_interval: u8,
    pub spread_distance: u8,
    pub reaction_interval: u8,
}
impl LiquidParams {
    pub fn valid(self) -> bool {
        (1..=60).contains(&self.fall_interval)
            && (1..=8).contains(&self.fall_steps)
            && (1..=120).contains(&self.spread_interval)
            && (1..=32).contains(&self.spread_distance)
            && (1..=120).contains(&self.reaction_interval)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct WaterContact {
    pub position: [i32; 2],
    pub water_position: [i32; 2],
    pub amount: f32,
    pub tick: u64,
}
#[derive(Default)]
pub struct ReactiveLiquids {
    body_index: crate::particle_contacts::ParticleIndex,
    cells: BTreeSet<(i32, i32)>,
    known: HashSet<Key>,
    work: Vec<(i32, i32)>,
    water: HashMap<(i32, i32), WaterContact>,
    pub probes: Vec<[i32; 4]>,
    pub sources: Vec<crate::fire::FireSource>,
    pub lights: Vec<[f32; 8]>,
    pub glowing: bool,
    pub evaporated: u64,
    pub neutralized: u64,
    pub dissolved: u64,
}
impl ReactiveLiquids {
    pub fn accept(&mut self, c: WaterContact) {
        if c.amount.is_finite() && c.amount >= 0.0 {
            self.water.insert((c.position[0], c.position[1]), c);
        }
    }
    pub fn discover(&mut self, world: &mut World, camera: [f32; 2]) {
        let left = (camera[0] as i32 - 24).div_euclid(CHUNK);
        let top = (camera[1] as i32 - 24).div_euclid(CHUNK);
        let right = (camera[0] as i32 + 424).div_euclid(CHUNK);
        let bottom = (camera[1] as i32 + 324).div_euclid(CHUNK);
        let active = |k: Key| k.0 >= left && k.0 <= right && k.1 >= top && k.1 <= bottom;
        let mut evicted = false;
        self.known.retain(|k| {
            let keep = active(*k) && world.chunks.contains_key(k);
            evicted |= !keep;
            keep
        });
        // Ordinary mutations are already tracked by World::set. Re-filter all
        // fluid coordinates only when the active chunk window actually changes.
        if evicted {
            self.cells
                .retain(|&(x, y)| self.known.contains(&World::location(x, y).0));
        }
        for cy in top..=bottom {
            for cx in left..=right {
                if !self.known.contains(&(cx, cy))
                    && let Some(c) = world.chunks.get(&(cx, cy))
                {
                    for (i, &m) in c.cells.iter().enumerate() {
                        if is_liquid(m) {
                            self.cells.insert((
                                cx * CHUNK + (i % 128) as i32,
                                cy * CHUNK + (i / 128) as i32,
                            ));
                        }
                    }
                    self.known.insert((cx, cy));
                }
            }
        }
        for (x, y) in world.liquid_changes.drain(..) {
            if active(World::location(x, y).0)
                && world
                    .chunks
                    .get(&World::location(x, y).0)
                    .is_some_and(|c| is_liquid(c.cells[World::location(x, y).1]))
            {
                self.cells.insert((x, y));
            } else {
                self.cells.remove(&(x, y));
            }
        }
    }
    fn water_contact(&self, world: &World, pos: (i32, i32), tick: u64) -> Option<WaterContact> {
        if let Some(c) = self
            .water
            .get(&pos)
            .filter(|c| tick.saturating_sub(c.tick) <= 6)
        {
            return Some(*c);
        }
        let mut best = None;
        for (dx, dy) in [(0, 0), (0, -1), (-1, 0), (1, 0), (0, 1)] {
            let p = [pos.0 + dx, pos.1 + dy];
            let (k, i) = World::location(p[0], p[1]);
            let Some(c) = world.chunks.get(&k) else {
                continue;
            };
            // The CPU checkpoint is never a source of water reactions on GPU-owned chunks.
            if c.water_on_gpu {
                continue;
            }
            let amount = c.water[i];
            if amount > best.map_or(0.0, |c: WaterContact| c.amount) {
                best = Some(WaterContact {
                    position: [pos.0, pos.1],
                    water_position: p,
                    amount,
                    tick,
                });
            }
        }
        best
    }
    fn move_cell(&mut self, world: &mut World, from: (i32, i32), to: (i32, i32), m: u8) {
        if world.set(to.0, to.1, m) {
            world.set(from.0, from.1, 0);
            self.cells.remove(&from);
            if self.known.contains(&World::location(to.0, to.1).0) {
                self.cells.insert(to);
            }
        }
    }
    /// One call per fixed tick. Inactive camera chunks are frozen and serialized.
    pub fn step(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        fire: &mut FireSystem,
        pours: &mut Vec<[i32; 4]>,
        camera: [f32; 2],
        tick: u64,
    ) {
        self.discover(world, camera);
        self.probes.clear();
        self.sources.clear();
        self.lights.clear();
        self.water.retain(|_, c| tick.saturating_sub(c.tick) <= 6);
        self.work.clear();
        let count = self.cells.len();
        self.work.extend(
            self.cells
                .iter()
                .cycle()
                .skip(if count == 0 {
                    0
                } else {
                    (tick as usize).wrapping_mul(8191) % count
                })
                .take(count.min(32768))
                .copied(),
        );
        self.work
            .sort_unstable_by_key(|&(x, y)| (-y, if tick & 1 == 0 { x } else { -x }));
        let mut index = std::mem::take(&mut self.body_index);
        if !self.cells.is_empty() {
            index.rebuild_chemical(physics);
        }
        let contacts = index.contacts(physics);
        let mut cuts: HashMap<u32, Vec<(i32, i32)>> = HashMap::new();
        let mut water_used = HashSet::new();
        let mut chemistry = 0usize;
        // A separate snapshot prevents moving the same cell twice when its origin is revisited.
        for n in 0..self.work.len() {
            let (mut x, mut y) = self.work[n];
            let Some(m) = world.get(x, y).filter(|&m| is_liquid(m)) else {
                continue;
            };
            let cfg = crate::catalog::get().material(m).liquid.unwrap();
            // Filled interiors cannot flow until a boundary changes. Avoid wide
            // pressure searches and object queries for every cell of a deep pool.
            let interior = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .iter()
                .all(|&(dx, dy)| world.get(x + dx, y + dy) == Some(m));
            if interior {
                continue;
            }

            if chemistry < 48
                && pours.len() < 60
                && let Some(c) = self.water_contact(world, (x, y), tick)
                && c.amount >= 0.5
                && water_used.insert(c.water_position)
            {
                let wp = c.water_position;
                let (k, i) = World::location(wp[0], wp[1]);
                let cpu = world.chunks.get(&k).is_some_and(|c| !c.water_on_gpu);
                if m == LAVA {
                    let amount = c.amount.min(1.0);
                    if cpu {
                        let c = world.chunks.get_mut(&k).unwrap();
                        c.water[i] = (c.water[i] - amount).max(0.0);
                        c.dirty = true;
                        c.modified = true;
                    } else {
                        pours.push([wp[0], wp[1], 0, -(amount * 4096.0) as i32]);
                    }
                    world.set(x, y, 2);
                    self.evaporated += 1;
                    self.sources.push(crate::fire::FireSource {
                        position: [wp[0] as f32 + 0.5, wp[1] as f32 + 0.5, 4.0, -0.15],
                        flow: [0.0, -32.0, 0.0, 0.0],
                    });
                } else {
                    world.set(x, y, 0);
                    let (k, i) = World::location(x, y);
                    if cpu && world.chunks.get(&k).is_some_and(|c| !c.water_on_gpu) {
                        let c = world.chunks.get_mut(&k).unwrap();
                        c.water[i] = c.water[i].max(1.0);
                        c.dirty = true;
                        c.modified = true;
                    } else {
                        pours.push([x, y, 0, 4096]);
                    }
                    self.neutralized += 1;
                }
                chemistry += 1;
                self.cells.remove(&(x, y));
                self.water.remove(&(x, y));
                continue;
            }
            // Contact reactions are rate limited independently of flow. Acid is consumed.
            if chemistry < 256 && tick.is_multiple_of(cfg.reaction_interval as u64) {
                let mut consumed = false;
                for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1), (0, 0)] {
                    let p = (x + dx, y + dy);
                    let mat = world.get(p.0, p.1).unwrap_or(0);
                    if m == LAVA && matches!(mat, 8 | 12 | 14 | 15 | 17) {
                        fire.ignite(Fuel::Terrain(p.0, p.1));
                        chemistry += 1;
                    }
                    if mat == METAL || m == ACID && matches!(mat, 8 | 12 | 14 | 15) {
                        world.set(p.0, p.1, if m == LAVA { LAVA } else { 0 });
                        self.dissolved += 1;
                        chemistry += 1;
                        if m == ACID {
                            world.set(x, y, 0);
                            self.cells.remove(&(x, y));
                            consumed = true;
                        }
                        break;
                    }
                    if let Some((id, lx, ly, target_mat)) =
                        contacts.chemical_at(p.0 as f32 + 0.5, p.1 as f32 + 0.5)
                    {
                        if m == LAVA && target_mat != METAL {
                            fire.ignite(Fuel::Body(id, lx, ly));
                            chemistry += 1;
                        } else {
                            cuts.entry(id).or_default().push((lx, ly));
                            if m == ACID {
                                world.set(x, y, 0);
                                self.cells.remove(&(x, y));
                            }
                            self.dissolved += 1;
                            chemistry += 1;
                            consumed = true;
                            break;
                        }
                    }
                }
                if consumed {
                    continue;
                }
            }
            if tick.is_multiple_of(cfg.fall_interval as u64) {
                for _ in 0..cfg.fall_steps {
                    let open = |xx, yy| {
                        world.get(xx, yy) == Some(0)
                            && !contacts.point_solid(xx as f32 + 0.5, yy as f32 + 0.5)
                    };
                    let side =
                        if (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ tick as i32) & 1
                            == 0
                        {
                            -1
                        } else {
                            1
                        };
                    let mut dest = None;
                    if open(x, y + 1) {
                        dest = Some((x, y + 1));
                    } else if tick.is_multiple_of(cfg.spread_interval as u64)
                        && world.get(x, y - 1) != Some(m)
                    {
                        // Seek a lower connected cell instead of settling into a sand-like slope.
                        for sign in [side, -side] {
                            for d in 1..=cfg.spread_distance as i32 {
                                let xx = x + sign * d;
                                if world.get(xx, y) == Some(m) {
                                    continue;
                                }
                                if !open(xx, y) {
                                    break;
                                }
                                // Transfer only towards a lower free cell. Moving
                                // between equal-height surfaces merely swaps a pixel
                                // back and forth and leaves persistent stripes.
                                if open(xx, y + 1) {
                                    dest = Some((xx, y));
                                    break;
                                }
                            }
                            if dest.is_some() {
                                break;
                            }
                        }
                    }
                    if let Some(to) = dest {
                        self.move_cell(world, (x, y), to, m);
                        x = to.0;
                        y = to.1;
                    } else {
                        break;
                    }
                }
            }
        }
        self.body_index = index;
        for (id, mut c) in cuts {
            c.sort_unstable();
            c.dedup();
            physics.burn_wood(id, &c);
        }
        // Consume our own edit notifications now; only editor/game edits remain next tick.
        for (x, y) in world.liquid_changes.drain(..) {
            if self.known.contains(&World::location(x, y).0)
                && world
                    .chunks
                    .get(&World::location(x, y).0)
                    .is_some_and(|c| is_liquid(c.cells[World::location(x, y).1]))
            {
                self.cells.insert((x, y));
            } else {
                self.cells.remove(&(x, y));
            }
        }
        self.prepare(world, camera, tick);
    }
    pub fn prepare(&mut self, world: &mut World, camera: [f32; 2], tick: u64) {
        self.discover(world, camera);
        self.probes.clear();
        self.lights.clear();
        let glows = [
            crate::catalog::get().definition(LAVA).glow,
            crate::catalog::get().definition(ACID).glow,
        ];
        self.glowing = !self.cells.is_empty() && glows.iter().any(|g| g.intensity > 0.0);
        // Uniformly rotated probes prevent large pools starving small remote contacts.
        let count = self.cells.len();
        for &(x, y) in self
            .cells
            .iter()
            .cycle()
            .skip(if count == 0 {
                0
            } else {
                (tick as usize).wrapping_mul(127) % count
            })
            .take(count.min(32768))
        {
            if self.probes.len() >= 512 {
                break;
            }
            if [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
                .iter()
                .any(|&(dx, dy)| world.get(x + dx, y + dy) == Some(0))
            {
                self.probes.push([x, y, 0, 2]);
            }
        }
        let mut bins = BTreeSet::new();
        for &(x, y) in self.cells.iter().take(32768) {
            let Some(m) = world.get(x, y).filter(|&m| is_liquid(m)) else {
                continue;
            };
            let glow = glows[(m - LAVA) as usize];
            if world.get(x, y - 1) == Some(m) {
                continue;
            }
            if glow.intensity > 0.0
                && bins.insert((x.div_euclid(64), y.div_euclid(64), m))
                && self.lights.len() < 4
            {
                let c = glow.gpu();
                self.lights.push([
                    x as f32 + 0.5,
                    y as f32 - 1.0,
                    glow.radius * 6.0,
                    glow.intensity,
                    c[0],
                    c[1],
                    c[2],
                    2.0,
                ]);
            }
        }
    }
}
