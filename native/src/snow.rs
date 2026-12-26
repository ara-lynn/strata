//! Local snowfall and persistent adhesive snow caps. Terrain snow is material 21.
use crate::{
    fire::FireSource,
    noise::Noise,
    physics::{PX, Physics},
    world::World,
};
use rapier2d::prelude::Vector;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
pub const SNOW: u8 = 21;
pub const START: i32 = 768;
pub const END: i32 = 1536;
pub fn region(x: i32) -> bool {
    (START..END).contains(&x)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Flake {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub seed: u32,
    pub life: f32,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Cap {
    pub id: u32,
    pub local: [f32; 2],
    pub units: u8,
    pub last: [f32; 2],
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Snow {
    pub enabled: bool,
    pub flakes: Vec<Flake>,
    pub caps: Vec<Cap>,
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
            seeded: self.seeded.clone(),
            ..Self::default()
        }
    }
}
impl Cap {
    pub fn point(&self, physics: &Physics) -> Option<[f32; 2]> {
        let p = physics.props.iter().find(|p| p.id == self.id)?;
        let b = physics.scene.bodies.get(p.handle)?;
        if !b.is_enabled() || b.rotation().angle().cos() < 0.15 {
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
}
impl Snow {
    pub fn valid(&self) -> bool {
        self.flakes.len() <= 900
            && self.caps.len() <= 8192
            && self.seeded.iter().all(|&x| region(x))
            && self.flakes.iter().all(|f| {
                [f.x, f.y, f.vx, f.vy, f.life]
                    .into_iter()
                    .all(f32::is_finite)
                    && (0.0..=20.0).contains(&f.life)
            })
            && self.caps.iter().all(|c| {
                c.id > 0
                    && (1..=6).contains(&c.units)
                    && c.local.into_iter().chain(c.last).all(f32::is_finite)
                    && c.local.iter().all(|v| v.abs() <= 512.0)
            })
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
                if contacts.snow_at(x as f32 + 0.5, y as f32 + 0.5).is_some() {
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
                if depth >= 6 {
                    break;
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
                let top = base[1] - depth as f32;
                // Never choose a deposit embedded in an overhanging part of the same crown.
                if let Some((other, _)) = contacts.snow_at(base[0], top - 1.0)
                    && other != id
                {
                    break;
                }
                let value = top - dx.abs() as f32 * 0.16;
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
        self.prepare_heat(sources);
        if !((camera[0] as i32 + 416) >= START && (camera[0] as i32) < END && self.enabled)
            && self.flakes.is_empty()
            && self.caps.is_empty()
        {
            return;
        }
        self.index.rebuild_chemical(physics);
        // Seed a shallow blanket once, only when each surface column is resident.
        let n = Noise(world.terrain.seed ^ 0x534e4f57);
        if self.enabled {
            for x in (camera[0] as i32 - 16).max(START)..(camera[0] as i32 + 416).min(END) {
                let y = world.terrain.surface(x);
                if self.seeded.contains(&x)
                    || y < camera[1] as i32
                    || y > camera[1] as i32 + 300
                    || world.get(x, y).is_none()
                    || world.get(x, y - 4).is_none()
                {
                    continue;
                }
                self.seeded.insert(x);
                if world.solid(x, y) {
                    for d in 1..=2 + (n.hash(x, 0) % 3) as i32 {
                        if world.get(x, y - d) == Some(0)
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
            if self.flakes.len() < 897 {
                for i in 0..3 {
                    let h = n.hash(tick as i32, i);
                    let x = camera[0] - 16.0 + (h % 432) as f32;
                    if region(x as i32)
                        && camera[1] < (world.terrain.surface(x as i32) - 3) as f32
                        && world.get(x as i32, camera[1] as i32 - 3) == Some(0)
                    {
                        self.flakes.push(Flake {
                            x,
                            y: camera[1] - 3.0,
                            vx: wind * 0.6,
                            vy: 18.0 + (h % 19) as f32,
                            seed: h,
                            life: 18.0,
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
                let cap = self.caps.swap_remove(i);
                for k in 0..cap.units {
                    if self.flakes.len() < 900 {
                        self.flakes.push(Flake {
                            x: cap.last[0],
                            y: cap.last[1] - k as f32,
                            vx: wind * 0.2,
                            vy: 25.0,
                            seed: cap.id.wrapping_add(k as u32),
                            life: 12.0,
                        });
                    }
                }
                continue;
            };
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
                for depth in 1..=c.units {
                    self.cover.insert(
                        (q[0].floor() as i32, (q[1] - depth as f32).floor() as i32),
                        (c.id, c.local),
                    );
                }
            }
        }
        let mut flakes = std::mem::take(&mut self.flakes);
        flakes.retain_mut(|f| {
            f.life -= 1.0 / 60.0;
            if f.life <= 0.0
                || f.x < camera[0] - 64.0
                || f.x > camera[0] + 464.0
                || f.y > camera[1] + 330.0
                || self.hot(f.x, f.y)
            {
                return false;
            }
            f.vx += (wind * 0.65 + ((tick as f32 * 0.045) + (f.seed % 97) as f32).sin() * 9.0
                - f.vx)
                * 0.04;
            let steps = ((f.vx.abs() + f.vy) / 60.0).ceil().max(1.0) as usize;
            for _ in 0..steps {
                let x = f.x + f.vx / (60.0 * steps as f32);
                let y = f.y + f.vy / (60.0 * steps as f32);
                if world.get(x.floor() as i32, y.floor() as i32).is_none() {
                    return true;
                }
                let snow_hit = self
                    .cover
                    .get(&(x.floor() as i32, y.floor() as i32))
                    .copied();
                let hit = snow_hit.or_else(|| self.index.contacts(physics).snow_at(x, y));
                if let Some((id, local)) = hit {
                    let leaf = physics
                        .props
                        .iter()
                        .find(|p| p.id == id)
                        .and_then(|p| p.raster.as_ref())
                        .is_some_and(|r| matches!(r.at(local[0], local[1]), 14 | 15));
                    // Porous leaf clusters let some powder reach inner branches and lower foliage.
                    if leaf
                        && !Noise(f.seed)
                            .hash(
                                (x.floor() as i32).div_euclid(8),
                                (y.floor() as i32).div_euclid(10),
                            )
                            .is_multiple_of(4)
                    {
                        f.x = x;
                        f.y = y;
                        continue;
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
        let visible = |p: [f32; 2]| {
            p[0] >= camera[0]
                && p[0] < camera[0] + 400.0
                && p[1] >= camera[1]
                && p[1] < camera[1] + 300.0
        };
        for f in &self.flakes {
            if visible([f.x, f.y]) {
                out.push([f.x, f.y, SNOW as f32, 0.0]);
                if f.seed % 3 == 0 {
                    out.push([f.x + 1.0, f.y, SNOW as f32, 0.0]);
                }
            }
        }
        for c in &self.caps {
            if let Some(q) = c.point(physics) {
                if !visible(q) {
                    continue;
                }
                for k in 1..=c.units {
                    let p = [q[0], q[1] - k as f32];
                    if visible(p) {
                        out.push([p[0], p[1], SNOW as f32, c.id as f32]);
                    }
                }
            }
        }
    }
}
