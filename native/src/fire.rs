//! Surface combustion and moving flame jets. Transport itself runs on the GPU.
use crate::{physics::Physics, simulation::Grain, world::World};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FireSource {
    pub position: [f32; 4],
    pub flow: [f32; 4],
}
#[derive(Clone, Copy, Hash, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Fuel {
    Terrain(i32, i32),
    Body(u32, i32, i32),
}
type BodyCuts = HashMap<u32, (Vec<(i32, i32)>, [f32; 2], f32)>;
struct Site {
    id: u32,
    age: f32,
    wet: bool,
    last_seen: u64,
    lifetime: f32,
    chain_age: f32,
    position: Option<[f32; 2]>,
    rain_cooling: f32,
    energy: f32,
}
struct RainCell {
    tick: u64,
    amount: f32,
}
fn rain_moisture(cells: &HashMap<(i32, i32), RainCell>, clock: u64, pos: [f32; 2]) -> f32 {
    let key = (
        (pos[0].floor() as i32).div_euclid(4),
        (pos[1].floor() as i32).div_euclid(4),
    );
    let mut damp = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            if let Some(c) = cells.get(&(key.0 + dx, key.1 + dy)) {
                let moisture = (c.amount - clock.saturating_sub(c.tick) as f32 * 0.0025).max(0.0);
                damp = damp.max(moisture * if dx == 0 && dy == 0 { 1.0 } else { 0.25 });
            }
        }
    }
    damp
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Jet {
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub distance: f32,
    pub target: Option<u32>,
}
pub struct FireSystem {
    burning: HashMap<Fuel, Site>,
    pub jets: Vec<Jet>,
    pub sources: Vec<FireSource>,
    pub probes: Vec<[i32; 4]>,
    next_id: u32,
    pub burned_units: usize,
    pub ash_units: usize,
    pub player_heat: f32,
    pub player_water: f32,
    pub head_water: f32,
    pub player_smoke: f32,
    pub(crate) ash_fraction: usize,
    pub(crate) coal_fraction: usize,
    candidates: HashMap<Fuel, u32>,
    lookup: HashMap<u32, Fuel>,
    clock: u64,
    leaf_probes: HashMap<u32, ([i32; 2], u64)>,
    wet_leaves: HashMap<(i32, i32), u64>,
    rain_wet: HashMap<(i32, i32), RainCell>,
}
impl Default for FireSystem {
    fn default() -> Self {
        Self {
            burning: HashMap::new(),
            jets: Vec::new(),
            sources: Vec::new(),
            probes: Vec::new(),
            next_id: 1,
            burned_units: 0,
            ash_units: 0,
            player_heat: 0.0,
            player_water: 0.0,
            head_water: 0.0,
            player_smoke: 0.0,
            ash_fraction: 0,
            coal_fraction: 0,
            candidates: HashMap::new(),
            lookup: HashMap::new(),
            clock: 0,
            leaf_probes: HashMap::new(),
            wet_leaves: HashMap::new(),
            rain_wet: HashMap::new(),
        }
    }
}
impl FireSystem {
    pub fn saved_sites(&self) -> Vec<(Fuel, f32)> {
        self.burning
            .iter()
            .map(|(&fuel, site)| (fuel, site.age))
            .collect()
    }
    pub fn restore_sites(&mut self, sites: Vec<(Fuel, f32)>) {
        for (fuel, age) in sites {
            self.ignite(fuel);
            if let Some(site) = self.burning.get_mut(&fuel) {
                site.age = age;
                site.lifetime = age;
                site.chain_age = age;
            }
        }
    }
    pub fn saved_energy(&self) -> Vec<(Fuel, f32)> {
        self.burning.iter().map(|(&f, s)| (f, s.energy)).collect()
    }
    pub fn restore_energy(&mut self, values: Vec<(Fuel, f32)>) {
        for (f, e) in values {
            if let Some(s) = self.burning.get_mut(&f) {
                s.energy = e.clamp(0.0, 1.0);
            }
        }
    }
    pub fn saved_chain_ages(&self) -> Vec<(Fuel, f32)> {
        self.burning
            .iter()
            .map(|(&f, s)| (f, s.chain_age))
            .collect()
    }
    pub fn restore_chain_ages(&mut self, ages: Vec<(Fuel, f32)>) {
        for (f, age) in ages {
            if let Some(s) = self.burning.get_mut(&f) {
                s.chain_age = age.max(0.0);
            }
        }
    }
    pub fn rain(&mut self, cells: &std::collections::HashSet<(i32, i32)>) {
        for &cell in cells {
            let c = self.rain_wet.entry(cell).or_insert(RainCell {
                tick: self.clock,
                amount: 0.0,
            });
            c.amount = ((c.amount - self.clock.saturating_sub(c.tick) as f32 * 0.0025).max(0.0)
                + 0.2)
                .min(1.0);
            c.tick = self.clock;
        }
    }
    fn inherited_ignition(&mut self, fuel: Fuel, age: f32, energy: f32) {
        if age >= 4.5 || self.burning.contains_key(&fuel) {
            return;
        }
        self.ignite(fuel);
        if let Some(s) = self.burning.get_mut(&fuel) {
            s.chain_age = age;
            s.energy = energy.clamp(0.0, 1.0);
        }
    }
    pub fn ignite(&mut self, fuel: Fuel) {
        if !self.burning.contains_key(&fuel) {
            // The GPU source budget is per viewport, not a lifetime/global fuel cap.
            // Retire an old suspended site only if the bounded CPU registry is full.
            if self.burning.len() >= 2048 {
                if let Some(old) = self
                    .burning
                    .iter()
                    .filter(|(_, s)| s.last_seen + 1 < self.clock)
                    .min_by_key(|(_, s)| s.last_seen)
                    .map(|(&f, _)| f)
                {
                    self.burning.remove(&old);
                } else {
                    return;
                }
            }
            let id = if let Some(id) = self.candidates.get(&fuel) {
                *id
            } else {
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                self.lookup.insert(id, fuel);
                id
            };
            self.burning.insert(
                fuel,
                Site {
                    id,
                    age: 0.0,
                    wet: false,
                    last_seen: self.clock,
                    lifetime: 0.0,
                    chain_age: 0.0,
                    position: None,
                    rain_cooling: 0.0,
                    energy: 1.0,
                },
            );
        }
    }
    pub fn feedback(&mut self, id: u32, heat: f32, water: f32, smoke: f32) {
        if id == u32::MAX {
            self.head_water = water;
            return;
        }
        if id == 0 {
            self.player_heat = heat;
            self.player_water = water;
            self.player_smoke = smoke;
            return;
        }
        if let Some(&(pos, _)) = self.leaf_probes.get(&id) {
            if water > 0.15 {
                self.wet_leaves
                    .insert((pos[0].div_euclid(4), pos[1].div_euclid(4)), self.clock);
            }
            return;
        }
        if let Some(site) = self.burning.values_mut().find(|s| s.id == id) {
            site.wet = water > 0.15;
        } else if heat > 0.16
            && water < 0.12
            && let Some(fuel) = self.lookup.get(&id).copied()
        {
            let pos = self
                .probes
                .iter()
                .find(|p| p[2] as u32 == id)
                .map(|p| [p[0] as f32, p[1] as f32]);
            if let Some(pos) = pos {
                if self
                    .jets
                    .iter()
                    .any(|j| (j.x - pos[0]).hypot(j.y - pos[1]) < 16.0)
                {
                    self.ignite(fuel);
                } else if let Some((age, energy)) = self
                    .burning
                    .values()
                    .filter_map(|s| {
                        s.position
                            .map(|p| ((p[0] - pos[0]).hypot(p[1] - pos[1]), s.chain_age, s.energy))
                    })
                    .filter(|(d, _, _)| *d < 32.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, age, energy)| (age, energy))
                {
                    self.inherited_ignition(fuel, age, energy);
                }
            }
        }
    }
    pub fn target(
        physics: &Physics,
        world: &World,
        x: f32,
        y: f32,
        allowed: Option<u32>,
    ) -> Option<Fuel> {
        let mat = world.get(x.floor() as i32, y.floor() as i32)?;
        if matches!(crate::catalog::get().behavior(mat), 8 | 12 | 14 | 15 | 17) {
            return Some(Fuel::Terrain(x.floor() as i32, y.floor() as i32));
        }
        physics
            .flammable_at(x, y, allowed)
            .map(|(id, x, y)| Fuel::Body(id, x, y))
    }
    fn position(physics: &Physics, world: &World, fuel: Fuel) -> Option<[f32; 2]> {
        match fuel {
            Fuel::Terrain(x, y) => {
                if world.get(x, y).is_some_and(|m| {
                    matches!(crate::catalog::get().behavior(m), 8 | 12 | 14 | 15 | 17)
                }) {
                    Some([x as f32 + 0.5, y as f32 + 0.5])
                } else {
                    None
                }
            }
            Fuel::Body(id, x, y) => physics.fuel_position(id, x, y),
        }
    }
    pub fn jet(&mut self, x: f32, y: f32, dx: f32, dy: f32, target: Option<u32>) {
        if self.jets.len() < 128 {
            self.jets.push(Jet {
                x: x + dx * 12.0,
                y: y + dy * 12.0,
                dx,
                dy,
                distance: 12.0,
                target,
            });
        }
    }
    pub fn step(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        grains: &mut Vec<Grain>,
        camera: [f32; 2],
        player: [f32; 2],
        dt: f32,
    ) {
        self.step_with_grass(world, physics, grains, None, camera, player, dt);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn step_with_grass(
        &mut self,
        world: &mut World,
        physics: &mut Physics,
        grains: &mut Vec<Grain>,
        grass: Option<&crate::grass::Grass>,
        camera: [f32; 2],
        player: [f32; 2],
        dt: f32,
    ) {
        self.clock = self.clock.wrapping_add(1);
        self.sources.clear();
        self.probes.clear();
        self.rain_wet.retain(|_, c| {
            self.clock.saturating_sub(c.tick) < 480
                && c.amount - self.clock.saturating_sub(c.tick) as f32 * 0.0025 > 0.0
        });
        self.leaf_probes
            .retain(|_, (_, t)| self.clock.saturating_sub(*t) < 12);
        self.wet_leaves
            .retain(|_, t| self.clock.saturating_sub(*t) < 6);
        self.probes.push([player[0] as i32, player[1] as i32, 0, 0]);
        self.probes
            .push([player[0] as i32, (player[1] - 7.0) as i32, -1, 0]);
        // Pause no fire indefinitely: old or distant sites cool without consuming
        // offscreen wood. A margin avoids popping at the viewport boundary.
        self.burning.retain(|&fuel, site| {
            site.lifetime += dt;
            site.chain_age += dt;
            site.chain_age < 10.0
                && site.lifetime < 8.0
                && Self::position(physics, world, fuel).is_some_and(|pos| {
                    pos[0] >= camera[0] - 160.0
                        && pos[0] <= camera[0] + 560.0
                        && pos[1] >= camera[1] - 160.0
                        && pos[1] <= camera[1] + 460.0
                })
        });
        let mut hits = Vec::new();
        let mut hot: HashMap<(i32, i32), Vec<[f32; 2]>> = HashMap::new();
        self.jets.retain_mut(|jet| {
            let mut alive = true;
            for _ in 0..4 {
                jet.x += jet.dx * 180.0 * dt / 4.0;
                jet.y += jet.dy * 180.0 * dt / 4.0 - 1.0 * dt;
                jet.distance += 180.0 * dt / 4.0;
                hot.entry(((jet.x / 8.0).floor() as i32, (jet.y / 8.0).floor() as i32))
                    .or_default()
                    .push([jet.x, jet.y]);
                if let Some(fuel) =
                    Self::target(physics, world, jet.x, jet.y, jet.target).or_else(|| {
                        grass
                            .and_then(|g| g.fuel_at(world, jet.x, jet.y))
                            .map(|(x, y)| Fuel::Terrain(x, y))
                    })
                {
                    hits.push(fuel);
                    alive = false;
                    break;
                }
                if world.solid(jet.x as i32, jet.y as i32) || physics.point_solid(jet.x, jet.y) {
                    if world.get(jet.x as i32, jet.y as i32) == Some(crate::snow::SNOW)
                        || physics.snow_solid(jet.x, jet.y)
                    {
                        self.sources.push(FireSource {
                            position: [jet.x, jet.y, 4.0, 0.9],
                            flow: [jet.dx * 50.0, jet.dy * 50.0, 0.0, 0.0],
                        });
                    }
                    alive = false;
                    break;
                }
            }
            if alive && jet.distance < 86.0 {
                self.sources.push(FireSource {
                    position: [jet.x, jet.y, 2.7, 0.95 - (jet.distance / 180.0)],
                    flow: [jet.dx * 100.0, jet.dy * 100.0, 0.0, 0.0],
                });
            }
            alive && jet.distance < 86.0
        });
        let heating: std::collections::HashSet<_> = hits.iter().copied().collect();
        for fuel in hits {
            self.ignite(fuel);
        }
        for &fuel in self.burning.keys() {
            if let Some(pos) = Self::position(physics, world, fuel) {
                hot.entry(((pos[0] / 8.0).floor() as i32, (pos[1] / 8.0).floor() as i32))
                    .or_default()
                    .push(pos);
            }
        }
        let ember_emitters = self.step_embers(world, grains, camera, dt);
        let mut leaf_sources = 0;
        grains.retain_mut(|g| {
            if g.mat != 14 || g.burning <= 0.0 && hot.is_empty() {
                return true;
            }
            if g.x < camera[0] - 64.0
                || g.x > camera[0] + 464.0
                || g.y < camera[1] - 64.0
                || g.y > camera[1] + 364.0
            {
                g.burning = 0.0;
                return true;
            }
            let (key, i) = World::location(g.x.floor() as i32, g.y.floor() as i32);
            let rain = rain_moisture(&self.rain_wet, self.clock, [g.x, g.y]);
            let heated = rain > 0.6 && self.jets.iter().any(|j| (j.x - g.x).hypot(j.y - g.y) < 8.0);
            let wet = world
                .chunks
                .get(&key)
                .is_some_and(|c| !c.water_on_gpu && c.water[i] > 0.15)
                || self.wet_leaves.contains_key(&(
                    (g.x.floor() as i32).div_euclid(4),
                    (g.y.floor() as i32).div_euclid(4),
                ))
                || rain > 0.6 && g.burning > 0.18 && !heated;
            if wet {
                g.burning = 0.0;
                return true;
            }
            if g.burning <= 0.0 && !hot.is_empty() {
                let (cx, cy) = ((g.x / 8.0).floor() as i32, (g.y / 8.0).floor() as i32);
                if (-1..=1).any(|dy| {
                    (-1..=1).any(|dx| {
                        hot.get(&(cx + dx, cy + dy))
                            .is_some_and(|v| v.iter().any(|p| (p[0] - g.x).hypot(p[1] - g.y) < 4.0))
                    })
                }) {
                    g.burning = dt.max(0.001);
                }
            }
            if g.burning > 0.0 {
                g.burning += dt * (1.0 - 0.4 * rain);
                if leaf_sources < 32 {
                    let id = self.next_id;
                    self.next_id = self.next_id.wrapping_add(1).max(1);
                    let pos = [g.x.floor() as i32, g.y.floor() as i32];
                    self.leaf_probes.insert(id, (pos, self.clock));
                    self.probes.push([pos[0], pos[1], id as i32, 0]);
                    self.sources.push(FireSource {
                        position: [
                            g.x,
                            g.y,
                            1.7,
                            0.65 * if heated { 1.0 } else { 1.0 - 0.6 * rain },
                        ],
                        flow: [g.vx * 0.25, g.vy * 0.25 - 9.0, 0.0, 0.0],
                    });
                    leaf_sources += 1;
                }
                if g.burning >= 0.65 {
                    self.burned_units += 1;
                    self.ash_fraction += 1;
                    if self.ash_fraction >= 24 {
                        self.ash_fraction -= 24;
                        self.ash_units += 1;
                        g.mat = 11;
                        g.color = 0;
                        g.burning = 0.0;
                        return true;
                    }
                    return false;
                }
            }
            true
        });
        let keys: Vec<_> = self.burning.keys().copied().collect();
        let mut spread = Vec::new();
        let mut emitters = ember_emitters;
        let mut scorch = Vec::new();
        let mut consume = Vec::new();
        for fuel in keys {
            let Some(pos) = Self::position(physics, world, fuel) else {
                self.burning.remove(&fuel);
                continue;
            };
            if pos[0] < camera[0] - 32.0
                || pos[0] > camera[0] + 432.0
                || pos[1] < camera[1] - 32.0
                || pos[1] > camera[1] + 332.0
            {
                continue;
            }
            if matches!(fuel,Fuel::Terrain(x,y)if world.get(x,y)==Some(17)) {
                let energy = self.burning.get(&fuel).unwrap().energy;
                if grains.len() < 24000 {
                    world.set(pos[0].floor() as i32, pos[1].floor() as i32, 0);
                    grains.push(Grain {
                        ember: 1.0,
                        burning: energy,
                        color: 0,
                        seed: 0,
                        x: pos[0],
                        y: pos[1],
                        vx: 0.0,
                        vy: -2.0,
                        mat: 17,
                    });
                }
                self.burning.remove(&fuel);
                continue;
            }
            let site = self.burning.get_mut(&fuel).unwrap();
            site.last_seen = self.clock;
            let rain = rain_moisture(&self.rain_wet, self.clock, pos);
            let heated = heating.contains(&fuel);
            site.rain_cooling = (site.rain_cooling
                + dt * (rain * 2.0 - 0.15 - if heated { 3.0 } else { 0.0 }))
            .max(0.0);
            if site.age > 0.06
                && (self.clock.is_multiple_of(6) || site.wet || site.rain_cooling > 0.35)
            {
                scorch.push(fuel);
            }
            if site.wet || site.rain_cooling > 0.35 && site.lifetime > 0.22 {
                self.burning.remove(&fuel);
                continue;
            }
            let source = match fuel {
                Fuel::Body(id, x, y) => physics.fuel_probe(id, x, y).unwrap_or(pos),
                Fuel::Terrain(_, _) => [pos[0], pos[1] - 1.2],
            };
            self.probes
                .push([source[0] as i32, source[1] as i32, site.id as i32, 0]);
            self.sources.push(FireSource {
                position: [
                    source[0],
                    source[1],
                    3.0,
                    0.95 * if heated { 1.0 } else { 1.0 - 0.7 * rain },
                ],
                flow: [0.0, -8.0, 0.0, 0.0],
            });
            site.position = Some(source);
            site.age += dt * (1.0 - 0.45 * rain);
            if site.age >= 0.25 && site.chain_age < 4.5 {
                emitters.push((fuel, source, site.chain_age, site.energy));
            }
            let leaf = matches!(fuel,Fuel::Body(id,x,y)if physics.leaf_fuel(id,x,y));
            if site.chain_age < 4.5 && site.age > if leaf { 0.18 } else { 0.6 } {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    match fuel {
                        Fuel::Terrain(x, y) => {
                            if world.get(x + dx, y + dy).is_some_and(|m| {
                                matches!(crate::catalog::get().behavior(m), 8 | 12 | 14 | 15 | 17)
                            }) {
                                spread.push((
                                    Fuel::Terrain(x + dx, y + dy),
                                    site.chain_age,
                                    site.energy,
                                ));
                            }
                        }
                        Fuel::Body(id, x, y) => {
                            if physics.fuel_position(id, x + dx, y + dy).is_some() {
                                spread.push((
                                    Fuel::Body(id, x + dx, y + dy),
                                    site.chain_age,
                                    site.energy,
                                ));
                            }
                        }
                    }
                }
            }
            let material = match fuel {
                Fuel::Terrain(x, y) => world.get(x, y).unwrap_or(8),
                Fuel::Body(..) => {
                    if leaf {
                        14
                    } else {
                        8
                    }
                }
            };
            let duration = crate::catalog::get().material(material).burn_seconds;
            // Stable local variation avoids simultaneous straight rows of fuel disappearing.
            let (seed, x, y) = match fuel {
                Fuel::Terrain(x, y) => (137, x, y),
                Fuel::Body(id, x, y) => (id, x, y),
            };
            let variation = 0.85 + (crate::noise::Noise(seed).hash(x, y) & 255) as f32 / 850.0;
            if site.age >= duration * variation {
                consume.push((fuel, pos, site.energy));
            }
        }
        if self.clock.is_multiple_of(6) {
            let occupied = self.burning.keys().copied().collect();
            spread.extend(crate::fire_spread::neighbors(
                world, physics, grass, &emitters, &occupied, self.clock,
            ));
        }
        for (fuel, age, energy) in spread {
            self.inherited_ignition(fuel, age, energy);
        }
        for fuel in scorch {
            match fuel {
                Fuel::Body(id, x, y) => physics.scorch(id, x, y),
                Fuel::Terrain(x, y) => {
                    if let Some(mat) = world.get(x, y)
                        && matches!(crate::catalog::get().behavior(mat), 8 | 12)
                    {
                        world.set_colored(x, y, mat, 0x352e25);
                    }
                }
            }
        }
        let mut body_cuts: BodyCuts = HashMap::new();
        for (fuel, pos, energy) in consume {
            self.burning.remove(&fuel);
            match fuel {
                Fuel::Terrain(x, y) => {
                    if world.get(x, y) == Some(12) {
                        world.set_colored(x, y, 10, 0x352e25);
                        self.burned_units += 1;
                        self.ash_fraction += 1;
                        self.coal_fraction += 1;
                        self.emit_coal(grains, pos, energy);
                        self.emit_ash(grains, pos);
                        continue;
                    }
                    world.set(x, y, 0);
                }
                Fuel::Body(id, x, y) => {
                    let e = body_cuts
                        .entry(id)
                        .or_insert_with(|| (Vec::new(), pos, energy));
                    e.0.push((x, y));
                    e.2 = e.2.max(energy);
                    continue;
                }
            }
            self.burned_units += 1;
            self.ash_fraction += 1;
            self.coal_fraction += 8;
            self.emit_coal(grains, pos, energy);
            if self.ash_fraction >= 24 && grains.len() < 24000 {
                self.ash_fraction -= 24;
                self.ash_units += 1;
                grains.push(Grain {
                    ember: 0.0,
                    burning: 0.0,
                    color: 0,
                    seed: 0,
                    x: pos[0],
                    y: pos[1],
                    vx: 0.0,
                    vy: -6.0,
                    mat: 11,
                });
            }
            self.sources.push(FireSource {
                position: [pos[0], pos[1] - 2.0, 3.0, 0.0],
                flow: [0.0, -12.0, 0.0, 0.0],
            });
        }
        for (id, (cuts, pos, energy)) in body_cuts {
            let leaves = cuts
                .iter()
                .filter(|&&(x, y)| physics.leaf_fuel(id, x, y))
                .count();
            let count = physics.burn_wood(id, &cuts);
            self.coal_fraction += count.saturating_sub(leaves) * 8 + leaves;
            self.emit_coal(grains, pos, energy);
            self.burned_units += count;
            self.ash_fraction += count;
            while self.ash_fraction >= 24 && grains.len() < 24000 {
                self.ash_fraction -= 24;
                self.ash_units += 1;
                grains.push(Grain {
                    ember: 0.0,
                    burning: 0.0,
                    color: 0,
                    seed: 0,
                    x: pos[0],
                    y: pos[1],
                    vx: 0.0,
                    vy: -6.0,
                    mat: 11,
                });
            }
        }
        self.sources.truncate(256);
        let mut candidates = Vec::new();
        if let Some(grass) = grass {
            for &(x, y) in grass.roots.iter().step_by((grass.roots.len() / 96).max(1)) {
                if candidates.len() >= 128 {
                    break;
                }
                let fuel = Fuel::Terrain(x, y);
                if world.get(x, y) == Some(12) && !self.burning.contains_key(&fuel) {
                    let h = crate::grass::height(x, y);
                    let pos = [x as f32, y as f32 - h * 0.6];
                    if pos[0] >= camera[0] - 24.0
                        && pos[0] <= camera[0] + 424.0
                        && pos[1] >= camera[1] - 24.0
                        && pos[1] <= camera[1] + 324.0
                    {
                        candidates.push((fuel, pos));
                    }
                }
            }
        }
        for p in &physics.props {
            if !p.destructible {
                continue;
            }
            if p.passable
                && !self.jets.iter().any(|j| j.target == Some(p.id))
                && !self
                    .burning
                    .keys()
                    .any(|f| matches!(f,Fuel::Body(id,_,_)if *id==p.id))
            {
                continue;
            }
            let b = &physics.scene.bodies[p.handle];
            let pos = b.translation() * crate::physics::PX;
            let extent = p.size[0].hypot(p.size[1]) * 0.5
                + p.skeleton.as_ref().map_or(0.0, |r| r.displacement_extent());
            if pos.x + extent < camera[0] - 24.0
                || pos.x - extent > camera[0] + 424.0
                || pos.y + extent < camera[1] - 24.0
                || pos.y - extent > camera[1] + 324.0
            {
                continue;
            }
            if let Some(r) = &p.raster {
                let stride = (r.cells.len() / 64).max(1);
                for i in (0..r.cells.len())
                    .step_by(stride)
                    .filter(|&i| r.cells[i] == 14)
                    .take(12)
                {
                    let (x, y) = ((i % r.width) as i32, (i / r.width) as i32);
                    let fuel = Fuel::Body(p.id, x, y);
                    if !self.burning.contains_key(&fuel)
                        && let Some(pos) = physics.fuel_probe(p.id, x, y)
                    {
                        candidates.push((fuel, pos));
                    }
                }
            }
            let w = p.size[0] as i32;
            let h = p.size[1] as i32;
            for (x, y) in [
                (0, h / 4),
                (0, h / 2),
                (0, h * 3 / 4),
                (w - 1, h / 4),
                (w - 1, h / 2),
                (w - 1, h * 3 / 4),
                (w / 4, 0),
                (w / 2, 0),
                (w * 3 / 4, 0),
                (w / 2, h - 1),
            ] {
                let fuel = Fuel::Body(p.id, x, y);
                if !self.burning.contains_key(&fuel)
                    && let Some(pos) = physics.fuel_probe(p.id, x, y)
                {
                    candidates.push((fuel, pos));
                }
            }
        }
        let mut current = HashMap::new();
        for (fuel, pos) in candidates {
            if self.probes.len() >= 512 {
                break;
            }
            let id = if let Some(id) = self.candidates.get(&fuel) {
                *id
            } else {
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                self.candidates.insert(fuel, id);
                self.lookup.insert(id, fuel);
                id
            };
            current.insert(fuel, id);
            self.probes
                .push([pos[0] as i32, pos[1] as i32, id as i32, 0]);
        }
        self.candidates = current;
        self.lookup.retain(|id, fuel| {
            self.burning.get(fuel).is_some_and(|site| site.id == *id)
                || self.candidates.get(fuel) == Some(id)
        });
        self.probes.truncate(512);
    }
    fn emit_ash(&mut self, grains: &mut Vec<Grain>, pos: [f32; 2]) {
        while self.ash_fraction >= 24 && grains.len() < 24000 {
            self.ash_fraction -= 24;
            self.ash_units += 1;
            grains.push(Grain {
                ember: 0.0,
                burning: 0.0,
                color: 0,
                seed: 0,
                x: pos[0],
                y: pos[1],
                vx: 0.0,
                vy: -6.0,
                mat: 11,
            });
        }
    }
    fn emit_coal(&mut self, grains: &mut Vec<Grain>, pos: [f32; 2], energy: f32) {
        while self.coal_fraction >= 96 && grains.len() < 24000 {
            self.coal_fraction -= 96;
            let spread = ((self.clock as usize + self.coal_fraction) % 17) as f32 - 8.0;
            grains.push(Grain {
                ember: 0.0,
                burning: energy * 0.7,
                color: 0,
                seed: 0,
                x: pos[0],
                y: pos[1] - 0.5,
                vx: spread,
                vy: -10.0,
                mat: 17,
            });
        }
    }
    fn step_embers(
        &mut self,
        world: &World,
        grains: &mut [Grain],
        camera: [f32; 2],
        dt: f32,
    ) -> Vec<(Fuel, [f32; 2], f32, f32)> {
        let mut emitters = Vec::new();
        let mut seen = 0usize;
        let mut count = 0;
        for g in grains.iter_mut().filter(|g| g.mat == 17) {
            if g.burning <= 0.0 && g.ember <= 0.0 && self.jets.is_empty() {
                continue;
            }
            let near = g.x >= camera[0] - 64.0
                && g.x <= camera[0] + 464.0
                && g.y >= camera[1] - 64.0
                && g.y <= camera[1] + 364.0;
            if !near {
                g.burning = (g.burning - dt * 0.02).max(0.0);
                continue;
            }
            let rain = rain_moisture(&self.rain_wet, self.clock, [g.x, g.y]);
            let (key, i) = World::location(g.x.floor() as i32, g.y.floor() as i32);
            let wet = world
                .chunks
                .get(&key)
                .is_some_and(|c| !c.water_on_gpu && c.water[i] > 0.15)
                || self.wet_leaves.contains_key(&(
                    (g.x.floor() as i32).div_euclid(4),
                    (g.y.floor() as i32).div_euclid(4),
                ));
            let heated = self
                .jets
                .iter()
                .any(|j| (j.x - g.x).abs() < 4.0 && (j.y - g.y).abs() < 4.0);
            if heated && !wet {
                g.burning = 1.0;
                if g.ember <= 0.0 {
                    g.ember = 1.0;
                }
            } else {
                g.burning = (g.burning - dt * if wet { 2.5 } else { 0.02 + rain * 0.12 }).max(0.0);
            }
            if wet || g.burning < 0.12 {
                g.ember = 0.0;
            }
            if g.ember > 0.0 && !wet {
                g.ember = (g.ember - dt / 8.0).max(0.0);
                if g.ember == 0.0 {
                    g.mat = 11;
                    g.burning = 0.0;
                    g.color = 0;
                    self.ash_units += 1;
                    self.burned_units += 1;
                    continue;
                }
            }
            if g.burning > 0.05 && count < 32 {
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                let pos = [g.x.floor() as i32, g.y.floor() as i32];
                self.leaf_probes.insert(id, (pos, self.clock));
                self.probes.push([pos[0], pos[1], id as i32, 0]);
                self.sources.push(FireSource {
                    position: [g.x, g.y, 1.7, g.burning * 0.38],
                    flow: [0.0, -3.0, 0.0, 0.0],
                });
                count += 1;
            }
            if g.burning > 0.45 && !wet {
                let item = (Fuel::Body(u32::MAX, 0, 0), [g.x, g.y], 0.0, g.burning * 0.7);
                seen += 1;
                if emitters.len() < 64 {
                    emitters.push(item);
                } else {
                    let slot = crate::noise::Noise(self.clock as u32).hash(seen as i32, 71)
                        as usize
                        % seen;
                    if slot < 64 {
                        emitters[slot] = item;
                    }
                }
            }
        }
        emitters
    }
    pub fn burning_count(&self) -> usize {
        self.burning.len()
    }
}
