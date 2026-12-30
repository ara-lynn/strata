//! Local snowfall and persistent adhesive snow caps. Terrain snow is material 21.
use crate::{
    fire::FireSource,
    noise::Noise,
    particle_contacts::SolidQuery,
    physics::{PX, Physics},
    world::World,
};
use rapier2d::prelude::Vector;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
pub const SNOW: u8 = 21;
pub const MAX_FLAKES: usize = 4096;
pub fn region(x: i32) -> bool {
    {
        let r = crate::game_data::initial().world.snow_region;
        (r[0]..r[1]).contains(&x)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Flake {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub seed: u32,
    pub life: f32,
    #[serde(default)]
    pub heat_grace: f32,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Cap {
    pub id: u32,
    pub local: [f32; 2],
    pub units: u8,
    pub last: [f32; 2],
}
#[derive(Clone, Copy)]
struct PlayerPose {
    position: [f32; 2],
    facing: bool,
}
fn player_surface(right: bool, x: usize) -> Option<i8> {
    static ATLAS: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    let atlas = ATLAS.get_or_init(crate::actor::atlas);
    (0..16)
        .find(|&y| atlas[(y + if right { 0 } else { 28 }) * crate::actor::WIDTH + x] >> 24 != 0)
        .map(|y| y as i8 - 1)
}
fn leaf_limit(id: u32, q: [f32; 2]) -> u8 {
    let n = Noise(id ^ 0x534e4352);
    let shape = n.sample(q[0] as f64 * 0.14 + 3.71, q[1] as f64 * 0.17 + 8.43) * 0.72
        + n.sample(q[0] as f64 * 0.36 + 9.13, q[1] as f64 * 0.31 + 1.29) * 0.28;
    if shape < -0.07 {
        0
    } else if shape < 0.25 {
        1
    } else if shape < 0.52 {
        2
    } else {
        3
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Snow {
    pub enabled: bool,
    pub flakes: Vec<Flake>,
    pub caps: Vec<Cap>,
    pub player_coat: Vec<[i8; 2]>,
    still: f32,
    #[serde(skip)]
    player: Option<PlayerPose>,
    seeded: BTreeSet<i32>,
    #[serde(skip)]
    heat: HashMap<(i32, i32), f32>,
    #[serde(skip)]
    index: crate::particle_contacts::ParticleIndex,
    #[serde(skip)]
    cap_lookup: HashMap<(u32, i32, i32), usize>,
    #[serde(skip)]
    cover: HashMap<(i32, i32), (u32, [f32; 2])>,
}
impl Default for Snow {
    fn default() -> Self {
        Self {
            enabled: true,
            flakes: Vec::new(),
            caps: Vec::new(),
            player_coat: Vec::new(),
            still: 0.0,
            player: None,
            seeded: BTreeSet::new(),
            heat: HashMap::new(),
            index: Default::default(),
            cap_lookup: Default::default(),
            cover: Default::default(),
        }
    }
}
impl Clone for Snow {
    fn clone(&self) -> Self {
        Self {
            enabled: self.enabled,
            flakes: self.flakes.clone(),
            caps: self.caps.clone(),
            player_coat: self.player_coat.clone(),
            still: self.still,
            seeded: self.seeded.clone(),
            ..Self::default()
        }
    }
}
impl Cap {
    pub fn point(&self, physics: &Physics) -> Option<[f32; 2]> {
        let p = physics.props.iter().find(|p| p.id == self.id)?;
        let b = physics.scene.bodies.get(p.handle)?;
        if !b.is_enabled()
            || b.rotation().angle().cos() < 0.15
            || p.skeleton.as_ref().is_some_and(|s| s.fallen)
        {
            return None;
        }
        if let Some(r) = &p.raster
            && r.at(self.local[0], self.local[1]) == 0
        {
            return None;
        }
        let q = p
            .skeleton
            .as_ref()
            .map_or(self.local, |s| s.bend(self.local));
        let q = b
            .position()
            .transform_point(Vector::new(q[0] / PX, q[1] / PX))
            * PX;
        Some([q.x, q.y])
    }
    fn pixels(&self, physics: &Physics) -> Option<[[f32; 2]; 6]> {
        let q = self.point(physics)?;
        let leaf = physics
            .props
            .iter()
            .find(|p| p.id == self.id)
            .and_then(|p| p.raster.as_ref())
            .is_some_and(|r| matches!(r.at(self.local[0], self.local[1]), 14 | 15));
        let side = if Noise(self.id)
            .hash(self.local[0] as i32, self.local[1] as i32)
            .is_multiple_of(2)
        {
            1.0
        } else {
            -1.0
        };
        let patch = [
            [0.0, -1.0],
            [side, -1.0],
            [0.0, -2.0],
            [-side, -1.0],
            [side, -2.0],
            [0.0, -3.0],
        ];
        Some(std::array::from_fn(|k| {
            if leaf {
                [q[0] + patch[k][0], q[1] + patch[k][1]]
            } else {
                [q[0], q[1] - k as f32 - 1.0]
            }
        }))
    }
}
impl Snow {
    pub fn valid(&self) -> bool {
        self.player_coat.len() <= 40
            && self.still.is_finite()
            && (0.0..=60.0).contains(&self.still)
            && self
                .player_coat
                .iter()
                .all(|q| (0..20).contains(&q[0]) && (-3..28).contains(&q[1]))
            && self.flakes.len() <= MAX_FLAKES
            && self.caps.len() <= 8192
            && self.seeded.iter().all(|&x| region(x))
            && self.flakes.iter().all(|f| {
                [f.x, f.y, f.vx, f.vy, f.life]
                    .into_iter()
                    .all(f32::is_finite)
                    && (0.0..=20.0).contains(&f.life)
                    && f.heat_grace.is_finite()
                    && (0.0..=1.0).contains(&f.heat_grace)
            })
            && self.caps.iter().all(|c| {
                c.id > 0
                    && (1..=6).contains(&c.units)
                    && c.local.into_iter().chain(c.last).all(f32::is_finite)
                    && c.local.iter().all(|v| v.abs() <= 512.0)
            })
    }
    fn eject(&mut self, f: Flake, grains: &mut Vec<crate::simulation::Grain>) -> bool {
        if self.flakes.len() < MAX_FLAKES {
            self.flakes.push(f);
            true
        } else if grains.len() < 24000 {
            grains.push(crate::simulation::Grain {
                x: f.x,
                y: f.y,
                vx: f.vx,
                vy: f.vy,
                mat: SNOW,
                color: 0,
                seed: f.seed,
                ember: 0.0,
                burning: 0.0,
            });
            true
        } else {
            false
        }
    }
    /// Snapshot snow positions before the explosion destroys or splits its supporting tree.
    pub fn blast(
        &mut self,
        physics: &Physics,
        centre: [f32; 2],
        radius: f32,
        grains: &mut Vec<crate::simulation::Grain>,
    ) {
        if radius <= 0.0 {
            return;
        }
        let shaken: BTreeSet<_> = physics
            .props
            .iter()
            .filter(|p| p.kind == crate::physics::BodyKind::Tree)
            .filter(|p| {
                let b = &physics.scene.bodies[p.handle];
                let c = b.translation() * PX;
                ((centre[0] - c.x).abs() - p.size[0] * 0.5)
                    .max(0.0)
                    .hypot(((centre[1] - c.y).abs() - p.size[1] * 0.5).max(0.0))
                    < radius + 10.0
            })
            .map(|p| p.id)
            .collect();
        let mut i = 0;
        while i < self.caps.len() {
            let cap = self.caps[i].clone();
            let point = cap.point(physics).unwrap_or(cap.last);
            let delta = [point[0] - centre[0], point[1] - centre[1]];
            let d = delta[0].hypot(delta[1]).max(1.0);
            let n = Noise(cap.id ^ 0x534e424c);
            let seed = n.hash(cap.local[0] as i32, cap.local[1] as i32);
            if d > radius * 3.0 && (!shaken.contains(&cap.id) || !seed.is_multiple_of(4)) {
                i += 1;
                continue;
            }
            let strength = (1.0 - d / (radius * 3.0)).max(0.16);
            let speed = (110.0 + radius * 2.5).min(260.0) * strength;
            let mut emitted = 0;
            for k in 0..cap.units {
                let h = n.hash(k as i32, seed as i32);
                let f = Flake {
                    x: point[0] + (h % 11) as f32 * 0.06 - 0.3,
                    y: point[1] - k as f32 - 1.0,
                    vx: delta[0] / d * speed + ((h >> 8) % 21) as f32 - 10.0,
                    vy: delta[1] / d * speed - 24.0 * strength,
                    seed: h,
                    life: 18.0,
                    heat_grace: 0.35,
                };
                if self.eject(f, grains) {
                    emitted += 1;
                } else {
                    break;
                }
            }
            self.caps[i].units -= emitted;
            if self.caps[i].units == 0 {
                self.caps.swap_remove(i);
            } else {
                i += 1;
            }
        }
        self.cap_lookup.clear();
        self.cover.clear();
    }
    pub fn set_player(&mut self, player: Option<&crate::simulation::Player>, right: bool) {
        let Some(p) = player else {
            self.player = None;
            return;
        };
        let moved = p.vx.abs() > 1.0
            || p.vy.abs() > 3.0
            || !p.grounded
            || self.player.is_some_and(|old| {
                (p.x - old.position[0]).hypot(p.y - old.position[1]) > 0.2 || old.facing != right
            });
        if moved {
            self.still = 0.0;
            for (i, q) in self.player_coat.drain(..).enumerate() {
                if self.flakes.len() < MAX_FLAKES {
                    self.flakes.push(Flake {
                        x: p.x - 10.0 + q[0] as f32 + 0.5,
                        y: p.y - 5.0 + q[1] as f32,
                        vx: p.vx * 0.6 + if i.is_multiple_of(2) { 18.0 } else { -18.0 },
                        vy: -12.0 - (i % 7) as f32,
                        seed: 7919u32.wrapping_mul(i as u32 + 1),
                        life: 12.0,
                        heat_grace: 0.0,
                    });
                }
            }
        } else {
            self.still = (self.still + 1.0 / 60.0).min(60.0);
        }
        self.player = Some(PlayerPose {
            position: [p.x, p.y],
            facing: right,
        });
    }
    fn collect_player(&mut self, from: [f32; 2], to: [f32; 2]) -> bool {
        if self.still < 0.5 || self.player_coat.len() >= 40 {
            return false;
        }
        let Some(p) = self.player else {
            return false;
        };
        let x = (to[0] - p.position[0] + 10.0).floor() as i8;
        if !(2..18).contains(&x) {
            return false;
        }
        let Some(base) = player_surface(p.facing, x as usize) else {
            return false;
        };
        let depth = self.player_coat.iter().filter(|q| q[0] == x).count() as i8;
        let surface = p.position[1] - 5.0 + base as f32 - depth as f32 + 0.5;
        if from[1] > surface + 0.8 || to[1] < surface {
            return false;
        }
        // Two fine grains per silhouette column, never a tall column on the head.
        let target = (x - 2..=x + 2)
            .filter(|&xx| (2..18).contains(&xx))
            .filter_map(|xx| {
                let base = player_surface(p.facing, xx as usize)?;
                let depth = self.player_coat.iter().filter(|q| q[0] == xx).count() as i8;
                (depth < 2).then_some((base - depth - (xx - x).abs(), [xx, base - depth]))
            })
            .max_by_key(|v| v.0)
            .map(|v| v.1);
        if let Some(q) = target {
            self.player_coat.push(q);
            true
        } else {
            false
        }
    }
    pub fn player_pixels(
        &self,
        player: &crate::simulation::Player,
        camera: [f32; 2],
        out: &mut Vec<[f32; 4]>,
    ) {
        for q in &self.player_coat {
            let x = player.x - 10.0 + q[0] as f32;
            let y = player.y - 5.0 + q[1] as f32;
            if x >= camera[0] && x < camera[0] + 400.0 && y >= camera[1] && y < camera[1] + 300.0 {
                out.push([x, y, SNOW as f32, 0.0]);
            }
        }
    }
    pub fn prepare_heat(&mut self, sources: &[FireSource]) {
        self.heat.clear();
        for s in sources.iter().filter(|s| s.position[3] > 0.1) {
            let [x, y, r, _] = s.position;
            let radius = (r + 7.0).clamp(5.0, 22.0);
            for yy in ((y - radius) / 8.0).floor() as i32..=((y + radius) / 8.0).floor() as i32 {
                for xx in ((x - radius) / 8.0).floor() as i32..=((x + radius) / 8.0).floor() as i32
                {
                    if (xx as f32 * 8.0 + 4.0 - x).hypot(yy as f32 * 8.0 + 4.0 - y) <= radius + 5.7
                    {
                        *self.heat.entry((xx, yy)).or_insert(0.0) = 1.0;
                    }
                }
            }
        }
    }
    pub fn hot(&self, x: f32, y: f32) -> bool {
        self.heat
            .contains_key(&((x / 8.0).floor() as i32, (y / 8.0).floor() as i32))
    }
    pub fn melt_cell(
        &self,
        world: &mut World,
        x: i32,
        y: i32,
        tick: u64,
        pours: &mut Vec<[i32; 4]>,
    ) -> bool {
        if pours.len() < 64
            && self.hot(x as f32, y as f32)
            && Noise(tick as u32 / 6).hash(x, y).is_multiple_of(5)
            && world.get(x, y) == Some(SNOW)
        {
            world.set(x, y, 0);
            pours.push([x, y, 0, 256]);
            return true;
        }
        false
    }
    pub fn stick(&mut self, id: u32, local: [f32; 2], point: [f32; 2]) -> bool {
        // Keep one attachment per art-pixel column instead of merging neighbours.
        if let Some(c) = self.caps.iter_mut().find(|c| {
            c.id == id
                && c.local[0].floor() == local[0].floor()
                && c.local[1].floor() == local[1].floor()
        }) {
            if c.units < 6 {
                c.units += 1;
                return true;
            }
            return false;
        }
        if self.caps.len() >= 8192 {
            return false;
        }
        self.cap_lookup.insert(
            (id, local[0].floor() as i32, local[1].floor() as i32),
            self.caps.len(),
        );
        self.caps.push(Cap {
            id,
            local,
            units: 1,
            last: point,
        });
        true
    }
    /// One-cell deposits use gravity and a short lateral search on every support.
    pub fn deposit_ground(&self, world: &mut World, physics: &Physics, point: [f32; 2]) -> bool {
        let mut best = None;
        let mut score = f32::NEG_INFINITY;
        let contacts = self.index.contacts(physics);
        let mut origin = point;
        for _ in 0..16 {
            if !world.solid(origin[0].floor() as i32, origin[1].floor() as i32) {
                break;
            }
            origin[1] -= 1.0;
        }
        origin[1] -= 0.5;
        for dx in -6i32..=6 {
            let x = point[0].floor() as i32 + dx;
            for y in point[1].floor() as i32 - 7..=point[1].floor() as i32 + 7 {
                if world.get(x, y) != Some(0)
                    || !world
                        .get(x, y + 1)
                        .is_some_and(crate::reactive_liquids::solid_material)
                {
                    continue;
                }
                if contacts.cell_overlap(x, y)
                    || contacts.snow_at(x as f32 + 0.5, y as f32 + 0.5).is_some()
                {
                    continue;
                }
                // Powder can roll downhill, but cannot cross a vertical wall.
                if crate::raycast::trace(origin, [x as f32 + 0.5, y as f32 + 0.1], |q| {
                    world.solid(q[0], q[1])
                })
                .is_some()
                {
                    continue;
                }
                let value = y as f32 - dx.abs() as f32 * 0.16;
                if value > score {
                    score = value;
                    best = Some((x, y));
                }
                break;
            }
        }
        best.is_some_and(|(x, y)| world.set(x, y, SNOW))
    }
    pub fn deposit_body(&mut self, physics: &Physics, id: u32, point: [f32; 2]) -> bool {
        if self.cap_lookup.len() != self.caps.len() {
            self.cap_lookup.clear();
            for (i, c) in self.caps.iter().enumerate() {
                self.cap_lookup.insert(
                    (c.id, c.local[0].floor() as i32, c.local[1].floor() as i32),
                    i,
                );
            }
        }
        let contacts = self.index.contacts(physics);
        let Some(prop) = physics.props.iter().find(|p| p.id == id) else {
            return false;
        };
        if prop.skeleton.as_ref().is_some_and(|s| s.fallen) {
            return false;
        }
        let mut best = None;
        let mut score = f32::NEG_INFINITY;
        for dx in -6i32..=6 {
            let x = point[0] + dx as f32;
            let upper = if prop.kind == crate::physics::BodyKind::Tree {
                -1
            } else {
                -8
            };
            for dy in upper..=8 {
                let y = point[1] + dy as f32;
                let Some(q) = physics.snow_at_prop(prop, x, y) else {
                    continue;
                };
                let local = [
                    (q[0] + prop.size[0] * 0.5).floor() + 0.5 - prop.size[0] * 0.5,
                    (q[1] + prop.size[1] * 0.5).floor() + 0.5 - prop.size[1] * 0.5,
                ];
                let key = (id, local[0].floor() as i32, local[1].floor() as i32);
                let depth = self
                    .cap_lookup
                    .get(&key)
                    .and_then(|&i| self.caps.get(i))
                    .map_or(0, |c| c.units);
                let foliage = prop
                    .raster
                    .as_ref()
                    .is_some_and(|r| matches!(r.at(local[0], local[1]), 14 | 15));
                let limit = if foliage { leaf_limit(id, local) } else { 6 };
                if depth >= limit {
                    if foliage {
                        continue;
                    } else {
                        break;
                    }
                }
                let candidate = Cap {
                    id,
                    local,
                    units: 1,
                    last: [x, y],
                };
                let Some(base) = candidate.point(physics) else {
                    break;
                };
                let height = if foliage {
                    (depth as f32 / 2.0).ceil()
                } else {
                    depth as f32
                };
                let top = base[1] - height;
                // Never choose a deposit embedded in an overhanging part of the same crown.
                if let Some((other, _)) = contacts.snow_at(base[0], top - 1.0)
                    && other != id
                {
                    break;
                }
                let value = top - dx.abs() as f32 * 0.16
                    + if foliage {
                        Noise(id ^ 0x534e4352)
                            .sample(local[0] as f64 * 0.14 + 3.71, local[1] as f64 * 0.17 + 8.43)
                            as f32
                            * 2.0
                    } else {
                        0.0
                    };
                if value > score {
                    score = value;
                    best = Some((local, base));
                }
                break;
            }
        }
        best.is_some_and(|(q, p)| self.stick(id, q, p))
    }
    /// Thin solid snow on solid props shares their body. Soft/passable leaves stay passable.
    pub fn sync_physics(&self, physics: &mut Physics) {
        let mut strips = Vec::new();
        for c in &self.caps {
            let Some(p) = physics.props.iter().find(|p| p.id == c.id && !p.passable) else {
                continue;
            };
            let Some(point) = c.point(physics) else {
                continue;
            };
            if !physics.prop_solid(p, point[0], point[1], true) {
                continue;
            }
            strips.push((
                c.id,
                [
                    c.local[0] - 0.5,
                    c.local[1] - 0.5 - c.units as f32,
                    1.0,
                    c.units as f32,
                ],
            ));
        }
        strips.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1[1].total_cmp(&b.1[1]))
                .then(a.1[3].total_cmp(&b.1[3]))
                .then(a.1[0].total_cmp(&b.1[0]))
        });
        let mut merged: Vec<(u32, [f32; 4])> = Vec::new();
        for (id, r) in strips {
            if let Some((pid, last)) = merged.last_mut()
                && *pid == id
                && (last[0] + last[2] - r[0]).abs() < 0.01
                && last[1] == r[1]
                && last[3] == r[3]
            {
                last[2] += r[2];
            } else {
                merged.push((id, r));
            }
        }
        physics.set_snow_cover(&merged);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        world: &mut World,
        physics: &Physics,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        sources: &[FireSource],
        pours: &mut Vec<[i32; 4]>,
    ) {
        self.step_with_water(
            world,
            physics,
            camera,
            tick,
            wind,
            sources,
            pours,
            &mut Default::default(),
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub fn step_with_water(
        &mut self,
        world: &mut World,
        physics: &Physics,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        sources: &[FireSource],
        pours: &mut Vec<[i32; 4]>,
        water: &mut crate::water_contacts::WaterContacts,
    ) {
        let water_possible = water.region_possible(world, camera);
        self.prepare_heat(sources);
        if water_possible
            && tick.is_multiple_of(6)
            && let Some(p) = self.player
        {
            let mut i = 0;
            while i < self.player_coat.len() {
                let q = self.player_coat[i];
                let cell = [
                    (p.position[0] - 10.0 + q[0] as f32).floor() as i32,
                    (p.position[1] - 5.0 + q[1] as f32).floor() as i32,
                ];
                if water.melt_surface(world, cell, tick, pours) {
                    self.player_coat.swap_remove(i);
                } else {
                    i += 1;
                }
            }
        }

        if tick.is_multiple_of(6)
            && pours.len() < 64
            && let Some(p) = self.player
            && let Some(i) = self.player_coat.iter().position(|q| {
                self.hot(
                    p.position[0] - 10.0 + q[0] as f32,
                    p.position[1] - 5.0 + q[1] as f32,
                )
            })
        {
            let q = self.player_coat.swap_remove(i);
            pours.push([
                (p.position[0] - 10.0 + q[0] as f32).floor() as i32,
                (p.position[1] - 5.0 + q[1] as f32).floor() as i32,
                0,
                256,
            ]);
        }
        let game = crate::game_data::initial();
        let recipe = &game.weather.profile.snow;
        let [start, end] = game.world.snow_region;
        let emitting = self.enabled && recipe.enabled;
        if !((camera[0] as i32 + 416) >= start && (camera[0] as i32) < end && emitting)
            && self.flakes.is_empty()
            && self.caps.is_empty()
        {
            return;
        }
        self.index.rebuild_chemical(physics);
        // Seed a shallow blanket once, only when each surface column is resident.
        let n = Noise(world.terrain.seed ^ recipe.noise_salt);
        if emitting {
            for x in (camera[0] as i32 - 16).max(start)..(camera[0] as i32 + 416).min(end) {
                let y = world.terrain.surface(x);
                if self.seeded.contains(&x)
                    || y < camera[1] as i32
                    || y > camera[1] as i32 + 300
                    || world.get(x, y).is_none()
                    || world
                        .get(x, y - i32::from(recipe.blanket_depth[1]))
                        .is_none()
                {
                    continue;
                }
                self.seeded.insert(x);
                if world.solid(x, y) {
                    let [min, max] = recipe.blanket_depth;
                    for d in 1..=i32::from(min) + (n.hash(x, 0) % u32::from(max - min + 1)) as i32 {
                        if world.get(x, y - d) == Some(0)
                            && !self.index.contacts(physics).cell_overlap(x, y - d)
                            && self
                                .index
                                .contacts(physics)
                                .snow_at(x as f32 + 0.5, (y - d) as f32 + 0.5)
                                .is_none()
                        {
                            world.set(x, y - d, SNOW);
                        } else {
                            break;
                        }
                    }
                }
            }
            if self.flakes.len() < recipe.spawn_limit {
                for i in 0..recipe.attempts_per_tick as i32 {
                    let h = n.hash(tick as i32, i);
                    let x = camera[0] - 16.0 + (h % 432) as f32;
                    if (start..end).contains(&(x as i32))
                        && camera[1] < (world.terrain.surface(x as i32) - 3) as f32
                        && world.get(x as i32, camera[1] as i32 - 3) == Some(0)
                    {
                        self.flakes.push(Flake {
                            x,
                            y: camera[1] - 3.0,
                            vx: wind * recipe.initial_wind_scale,
                            vy: recipe.initial_fall_speed + (h % recipe.speed_variants) as f32,
                            seed: h,
                            life: recipe.lifetime,
                            heat_grace: 0.0,
                        });
                    }
                }
            }
        }
        let mut i = 0;
        while i < self.caps.len() {
            let cap = &self.caps[i];
            let current = cap.point(physics);
            let position = current.unwrap_or(cap.last);
            if position[0] < camera[0] - 64.0
                || position[0] > camera[0] + 464.0
                || position[1] < camera[1] - 64.0
                || position[1] > camera[1] + 364.0
            {
                i += 1;
                continue;
            }
            let Some(point) = current else {
                if !physics.props.iter().any(|p| p.id == cap.id) && physics.has_prop(cap.id) {
                    i += 1;
                    continue;
                }
                // Drain unsupported cover without losing snow when the flake budget is full.
                let cap = self.caps[i].clone();
                let emitted =
                    (MAX_FLAKES.saturating_sub(self.flakes.len())).min(cap.units as usize);
                for k in 0..emitted {
                    self.flakes.push(Flake {
                        x: cap.last[0],
                        y: cap.last[1] - k as f32,
                        vx: wind * 0.2,
                        vy: 25.0,
                        seed: cap.id.wrapping_add(k as u32),
                        life: 12.0,
                        heat_grace: 0.0,
                    });
                }
                self.caps[i].units -= emitted as u8;
                if self.caps[i].units == 0 {
                    self.caps.swap_remove(i);
                } else {
                    i += 1;
                }
                continue;
            };
            let limit = physics
                .props
                .iter()
                .find(|p| p.id == cap.id)
                .and_then(|p| p.raster.as_ref())
                .filter(|r| matches!(r.at(cap.local[0], cap.local[1]), 14 | 15))
                .map_or(6, |_| leaf_limit(cap.id, cap.local));
            if cap.units > limit {
                let excess = cap.units - limit;
                let id = cap.id;
                self.caps[i].units = limit;
                for k in 0..excess {
                    if self.flakes.len() < MAX_FLAKES {
                        self.flakes.push(Flake {
                            x: point[0] + k as f32 * 0.6,
                            y: point[1] - k as f32 - 1.0,
                            vx: wind * 0.2,
                            vy: 8.0,
                            seed: id.wrapping_add(k as u32 * 7919),
                            life: 12.0,
                            heat_grace: 0.0,
                        });
                    }
                }
                if limit == 0 {
                    self.caps.swap_remove(i);
                    continue;
                }
            }
            if water_possible
                && tick.is_multiple_of(6)
                && water.melt_surface(world, point.map(|v| v.floor() as i32), tick, pours)
            {
                self.caps[i].units -= 1;
                if self.caps[i].units == 0 {
                    self.caps.swap_remove(i);
                } else {
                    i += 1;
                }
                continue;
            }
            let hot = self.hot(point[0], point[1]);
            self.caps[i].last = point;
            if tick.is_multiple_of(6) && hot && pours.len() < 64 {
                pours.push([point[0].floor() as i32, point[1].floor() as i32 - 2, 0, 256]);
                self.caps[i].units -= 1;
                if self.caps[i].units == 0 {
                    self.caps.swap_remove(i);
                    continue;
                }
            }
            i += 1;
        }
        self.cap_lookup.clear();
        for (i, c) in self.caps.iter().enumerate() {
            self.cap_lookup.insert(
                (c.id, c.local[0].floor() as i32, c.local[1].floor() as i32),
                i,
            );
        }
        if tick.is_multiple_of(3) {
            let count = self.caps.len();
            let candidates: Vec<_> = self
                .caps
                .iter()
                .enumerate()
                .cycle()
                .skip((tick as usize * 64) % count.max(1))
                .take(count)
                .filter(|(_, c)| {
                    c.units > 1 && c.last[0] >= camera[0] - 16.0 && c.last[0] < camera[0] + 416.0
                })
                .take(64)
                .map(|(i, c)| (i, c.id, c.last))
                .collect();
            for (i, id, point) in candidates {
                self.caps[i].units -= 1;
                if !self.deposit_body(physics, id, point) {
                    self.caps[i].units += 1;
                }
            }
        }
        self.cover.clear();
        for c in &self.caps {
            if let Some(q) = c.point(physics) {
                if q[0] < camera[0] - 32.0
                    || q[0] > camera[0] + 432.0
                    || q[1] < camera[1] - 32.0
                    || q[1] > camera[1] + 332.0
                {
                    continue;
                }
                if let Some(points) = c.pixels(physics) {
                    for point in points.into_iter().take(c.units as usize) {
                        self.cover.insert(
                            (point[0].floor() as i32, point[1].floor() as i32),
                            (c.id, c.local),
                        );
                    }
                }
            }
        }
        let mut flakes = std::mem::take(&mut self.flakes);
        flakes.retain_mut(|f| {
            f.life -= 1.0 / 60.0;
            f.heat_grace = (f.heat_grace - 1.0 / 60.0).max(0.0);
            if f.life <= 0.0
                || f.x < camera[0] - 64.0
                || f.x > camera[0] + 464.0
                || f.y > camera[1] + 330.0
                || (f.heat_grace == 0.0 && self.hot(f.x, f.y))
            {
                return false;
            }
            f.vy = (f.vy + 0.7).min(36.0);
            f.vx += (wind * 0.65 + ((tick as f32 * 0.045) + (f.seed % 97) as f32).sin() * 9.0
                - f.vx)
                * 0.04;
            if water_possible {
                water.prefetch_motion(world, [f.x, f.y], [f.vx, f.vy], tick);
            }
            let steps = ((f.vx.abs() + f.vy) / 60.0).ceil().max(1.0) as usize;
            for _ in 0..steps {
                let x = f.x + f.vx / (60.0 * steps as f32);
                let y = f.y + f.vy / (60.0 * steps as f32);
                if world.get(x.floor() as i32, y.floor() as i32).is_none() {
                    return true;
                }
                if water_possible {
                    match water.melt_point(world, [x, y], tick, pours) {
                        crate::water_contacts::Melt::Melted => return false,
                        crate::water_contacts::Melt::Pending => return true,
                        crate::water_contacts::Melt::Dry => (),
                    }
                }
                if self.collect_player([f.x, f.y], [x, y]) {
                    return false;
                }
                let snow_hit = self
                    .cover
                    .get(&(x.floor() as i32, y.floor() as i32))
                    .copied();
                let hit = snow_hit.or_else(|| self.index.contacts(physics).snow_at(x, y));
                if let Some((id, local)) = hit {
                    if f.heat_grace > 0.0
                        && physics.props.iter().any(|p| {
                            p.id == id && (p.kind == crate::physics::BodyKind::Tree || p.passable)
                        })
                    {
                        f.x = x;
                        f.y = y;
                        continue;
                    }
                    let leaf = physics
                        .props
                        .iter()
                        .find(|p| p.id == id)
                        .and_then(|p| p.raster.as_ref())
                        .is_some_and(|r| matches!(r.at(local[0], local[1]), 14 | 15));
                    // Porous leaf clusters let some powder reach inner branches and lower foliage.
                    if leaf
                        && !Noise(f.seed)
                            .hash(local[0].floor() as i32, local[1].floor() as i32)
                            .is_multiple_of(4)
                    {
                        f.x = x;
                        f.y = y;
                        continue;
                    }
                    let fallen = physics
                        .props
                        .iter()
                        .find(|p| p.id == id)
                        .is_some_and(|p| p.skeleton.as_ref().is_some_and(|s| s.fallen));
                    if fallen
                        && crate::granular::deposit(
                            world,
                            &self.index.contacts(physics),
                            [f.x, f.y],
                            SNOW,
                            tick,
                        )
                    {
                        return false;
                    }
                    let upright = physics.props.iter().find(|p| p.id == id).is_some_and(|p| {
                        physics.scene.bodies[p.handle].rotation().angle().cos() >= 0.15
                    });
                    if upright && self.deposit_body(physics, id, [x, y]) {
                        return false;
                    }
                    // Saturated caps shed excess powder toward an edge.
                    f.x += if f.vx.abs() > 1.0 {
                        f.vx.signum() * 1.2
                    } else if f.seed.is_multiple_of(2) {
                        1.2
                    } else {
                        -1.2
                    };
                    return true;
                }
                if world.solid(x.floor() as i32, y.floor() as i32) {
                    if self.deposit_ground(world, physics, [f.x, f.y]) {
                        return false;
                    }
                    f.x += if f.seed.is_multiple_of(2) { 1.0 } else { -1.0 };
                    return true;
                }
                f.x = x;
                f.y = y;
            }
            true
        });
        self.flakes = flakes;
    }
    pub fn pixels(&self, physics: &Physics, camera: [f32; 2], out: &mut Vec<[f32; 4]>) {
        self.motion_pixels(physics, camera, |data, _| out.push(data));
    }
    pub fn motion_pixels(
        &self,
        physics: &Physics,
        camera: [f32; 2],
        mut emit: impl FnMut([f32; 4], [f32; 2]),
    ) {
        let visible = |p: [f32; 2]| {
            p[0] >= camera[0]
                && p[0] < camera[0] + 400.0
                && p[1] >= camera[1]
                && p[1] < camera[1] + 300.0
        };
        for f in &self.flakes {
            if visible([f.x, f.y]) {
                emit([f.x, f.y, SNOW as f32, 0.0], [f.vx, f.vy]);
                if f.seed % 3 == 0 {
                    emit([f.x + 1.0, f.y, SNOW as f32, 0.0], [f.vx, f.vy]);
                }
            }
        }
        for c in &self.caps {
            if let Some(q) = c.point(physics) {
                if !visible(q) {
                    continue;
                }
                if let Some(points) = c.pixels(physics) {
                    for p in points.into_iter().take(c.units as usize) {
                        if visible(p) {
                            emit([p[0], p[1], SNOW as f32, c.id as f32], [0.0; 2]);
                        }
                    }
                }
            }
        }
    }
}
