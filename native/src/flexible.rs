//! Reusable Verlet chains: vines now, ropes can use the same nodes and constraints.
pub use crate::engine::chain::Node;
use crate::engine::{
    chain::{ForceSamples, constrain, constrain_bounded},
    chain_rest::RestState,
    fields::ForceSources,
};
use crate::{
    noise::Noise,
    simulation::Player,
    terrain::CHUNK,
    world::{Key, World},
};
use std::collections::HashSet;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FlexibleBody {
    #[serde(default, skip_serializing_if = "RestState::idle")]
    rest: RestState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rest_tiles: Vec<RestTile>,
    #[serde(skip)]
    live_tiles: Vec<(usize, u64)>,
    #[serde(skip)]
    simulated_steps: u64,
    #[serde(skip)]
    sleeping_steps: u64,
    #[serde(skip)]
    forces: ForceSamples,
    pub nodes: Vec<Node>,
    pub anchored: bool,
    #[serde(default, skip_serializing_if = "legacy_passes")]
    constraint_passes: u8,
    life: f32,
    #[serde(default)]
    tint: u8,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Vegetation {
    pub chains: Vec<FlexibleBody>,
    visited: HashSet<Key>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct RestTile {
    tile: [i32; 2],
    stamp: u64,
}
fn tile_info(world: &World, tile: [i32; 2]) -> Option<(usize, u64)> {
    world
        .chunks
        .get(&(tile[0].div_euclid(4), tile[1].div_euclid(4)))
        .map(|c| {
            (
                std::ptr::from_ref(c) as usize,
                c.collision_revision[(tile[1].rem_euclid(4) * 4 + tile[0].rem_euclid(4)) as usize],
            )
        })
}
fn tile_stamp(world: &World, tile: [i32; 2]) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let c = world
        .chunks
        .get(&(tile[0].div_euclid(4), tile[1].div_euclid(4)))?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let x = tile[0].rem_euclid(4) as usize * 32;
    let y = tile[1].rem_euclid(4) as usize * 32;
    for row in 0..32 {
        let mut bits = 0u32;
        for col in 0..32 {
            bits |= u32::from(crate::reactive_liquids::solid_material(
                c.cells[(y + row) * 128 + x + col],
            )) << col;
        }
        bits.hash(&mut h);
    }
    Some(h.finish())
}
fn legacy_passes(p: &u8) -> bool {
    *p <= 5
}
impl FlexibleBody {
    pub fn vine(x: f32, y: f32, length: usize) -> Self {
        Self {
            rest: Default::default(),
            rest_tiles: Vec::new(),
            live_tiles: Vec::new(),
            simulated_steps: 0,
            sleeping_steps: 0,
            forces: Default::default(),
            nodes: (0..=length)
                .map(|i| {
                    let p = [x, y + i as f32 * 3.0];
                    Node::at(p)
                })
                .collect(),
            anchored: true,
            constraint_passes: 5,
            life: 10.0,
            tint: (Noise(0x7a31).hash(x as i32, y as i32) % 3) as u8,
        }
    }
    pub fn impulse(&mut self, x: f32, y: f32, radius: f32, strength: f32) {
        let mut touched = false;
        for node in self.nodes.iter_mut().skip(usize::from(self.anchored)) {
            let d = [node.position[0] - x, node.position[1] - y];
            let distance = d[0].hypot(d[1]).max(1.0);
            if distance < radius {
                let power = (1.0 - distance / radius) * strength;
                touched |= power != 0.0 && (d[0] != 0.0 || d[1] != 0.0);
                node.previous[0] -= d[0] / distance * power;
                node.previous[1] -= d[1] / distance * power;
            }
        }
        if touched {
            self.rest.wake();
        }
    }
    pub fn is_sleeping(&self) -> bool {
        self.rest.sleeping()
    }
    pub fn simulated_steps(&self) -> u64 {
        self.simulated_steps
    }
    pub fn sleeping_steps(&self) -> u64 {
        self.sleeping_steps
    }
    fn dependencies_match(&mut self, world: &World) -> bool {
        if self.rest_tiles.is_empty() {
            return false;
        }
        if self.live_tiles.len() != self.rest_tiles.len() {
            self.live_tiles.clear();
            for t in &self.rest_tiles {
                let Some(info) = tile_info(world, t.tile) else {
                    return false;
                };
                if tile_stamp(world, t.tile) != Some(t.stamp) {
                    return false;
                }
                self.live_tiles.push(info);
            }
            return true;
        }
        for (t, live) in self.rest_tiles.iter().zip(&mut self.live_tiles) {
            let Some(info) = tile_info(world, t.tile) else {
                return false;
            };
            if info.1 != live.1 {
                return false;
            }
            if info.0 != live.0 {
                if tile_stamp(world, t.tile) != Some(t.stamp) {
                    return false;
                }
                *live = info;
            }
        }
        true
    }
    fn capture_dependencies(&mut self, world: &World) -> bool {
        self.rest_tiles.clear();
        self.live_tiles.clear();
        let min = std::array::from_fn::<_, 2, _>(|a| {
            self.nodes
                .iter()
                .map(|n| n.position[a])
                .fold(f32::INFINITY, f32::min)
        });
        let max = std::array::from_fn::<_, 2, _>(|a| {
            self.nodes
                .iter()
                .map(|n| n.position[a])
                .fold(f32::NEG_INFINITY, f32::max)
        });
        let lo = min.map(|x| ((x - 2.0).floor() as i32).div_euclid(32));
        let hi = max.map(|x| ((x + 2.0).ceil() as i32).div_euclid(32));
        if (i64::from(hi[0]) - i64::from(lo[0]) + 1) * (i64::from(hi[1]) - i64::from(lo[1]) + 1)
            > 64
        {
            return false;
        }
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let tile = [x, y];
                let Some(info) = tile_info(world, tile) else {
                    return false;
                };
                let Some(stamp) = tile_stamp(world, tile) else {
                    return false;
                };
                self.rest_tiles.push(RestTile { tile, stamp });
                self.live_tiles.push(info);
            }
        }
        true
    }
    pub fn step(&mut self, world: &World, player: &Player, tick: u64, wind: f32) {
        self.advance(world, player, tick, wind, None, true);
    }
    pub fn step_with_forces(
        &mut self,
        world: &World,
        player: &Player,
        tick: u64,
        wind: f32,
        sources: ForceSources<'_>,
    ) {
        self.advance(world, player, tick, wind, Some(sources), true);
    }
    /// Finite diagnostics use the identical numerical solver without rest skipping.
    #[doc(hidden)]
    pub fn step_reference(
        &mut self,
        world: &World,
        player: &Player,
        tick: u64,
        wind: f32,
        sources: ForceSources<'_>,
    ) {
        self.advance(world, player, tick, wind, Some(sources), false);
    }
    pub fn field_queries(&self) -> u64 {
        self.forces.field_queries
    }
    pub fn flow_queries(&self) -> u64 {
        self.forces.flow_queries
    }
    pub fn valid(&self) -> bool {
        !self.nodes.is_empty()
            && self.constraint_passes <= 32
            && self.life.is_finite()
            && self.nodes.iter().all(Node::valid)
            && self.rest.valid(&self.nodes)
            && self.rest_tiles.len() <= 64
            && (!self.rest.tracking() || !self.rest_tiles.is_empty())
    }
    fn advance(
        &mut self,
        world: &World,
        player: &Player,
        tick: u64,
        wind: f32,
        sources: Option<ForceSources<'_>>,
        allow_rest: bool,
    ) {
        let Some(first) = self.nodes.first() else {
            return;
        };
        let root = first.position;
        let profile = *crate::catalog::get().material_profile(14);
        if self.anchored && world.get(root[0] as i32, (root[1] - 1.0) as i32) == Some(0) {
            self.anchored = false;
        }
        if self.rest.tracking() && !self.dependencies_match(world) {
            self.rest.wake();
        }
        let context = [
            sources.map_or(0, |s| s.fields.content_stamp()),
            sources.map_or(0, |s| s.flows.content_stamp()),
            u64::from(profile.field_response.magnetic.to_bits())
                | (u64::from(profile.flow_response.linear_drag.to_bits()) << 32),
        ];
        let quiet_allowed = allow_rest && self.anchored && wind == 0.0;
        let near_player = quiet_allowed
            && self.nodes.iter().any(|n| {
                (n.position[0] - player.x).abs() < 8.0
                    && (n.position[1] - player.y - 10.0).abs() < 13.0
            });
        let eligible = quiet_allowed
            && !near_player
            && world
                .get(root[0] as i32, (root[1] - 1.0) as i32)
                .is_some_and(crate::reactive_liquids::solid_material);
        if self.rest.begin(&self.nodes, tick, context, eligible) {
            self.sleeping_steps = self.sleeping_steps.wrapping_add(1);
            return;
        }
        self.simulated_steps = self.simulated_steps.wrapping_add(1);
        let passes_before = self.constraint_passes;
        let forcing = sources.filter(|&s| self.forces.prepare(s, profile, &self.nodes));
        if !self.anchored {
            self.life -= 1.0 / 60.0;
        }
        for (i, n) in self
            .nodes
            .iter_mut()
            .enumerate()
            .skip(usize::from(self.anchored))
        {
            let old = n.position;
            let gust = (old[1] * 0.08 + tick as f32 * 0.025).sin() * wind * 0.0009;
            let sample = forcing.map(|s| self.forces.sample(i, old, s));
            n.predict([gust, 0.065], 0.976, 1.0 / 60.0, 240.0, sample);
            let centre = [player.x, player.y + 10.0];
            let q = [n.position[0] - centre[0], n.position[1] - centre[1]];
            if q[0].abs() < 6.0 && q[1].abs() < 11.0 {
                n.position[0] = centre[0] + if q[0] >= 0.0 { 6.0 } else { -6.0 };
                n.previous[0] -= player.vx * 0.0015;
            }
            if sample.is_some_and(|f| f.active()) {
                n.sweep_slide(old, 1.0 / 256.0, |c| world.solid(c[0], c[1]));
            } else if world.solid(n.position[0].floor() as i32, n.position[1].floor() as i32) {
                n.position = old;
                n.previous = old;
            }
        }
        let driven = forcing.is_some()
            && (usize::from(self.anchored)..self.nodes.len()).any(|i| self.forces.forced(i));
        if driven {
            self.constraint_passes = constrain_bounded(
                &mut self.nodes,
                self.anchored.then_some(root),
                3.0,
                usize::from(self.constraint_passes.max(5)),
                32,
                0.15,
            ) as u8;
        } else {
            self.constraint_passes = 5;
            constrain(&mut self.nodes, self.anchored.then_some(root), 3.0, 5);
        }
        if driven {
            // Check the complete final path, including the distance projections.
            // Stop/dissipate at contact rather than accumulating a blocked impulse.
            for (i, node) in self
                .nodes
                .iter_mut()
                .enumerate()
                .skip(usize::from(self.anchored))
            {
                if !self.forces.forced(i) {
                    continue;
                }
                let old = self.forces.sampled_position(i);
                node.sweep_slide(old, 1.0 / 256.0, |c| world.solid(c[0], c[1]));
            }
        }
        if self
            .rest
            .observe(&self.nodes, self.constraint_passes == passes_before)
            && !self.capture_dependencies(world)
        {
            self.rest.wake();
        }
        if self.rest.idle() {
            self.rest_tiles.clear();
            self.live_tiles.clear();
        }
    }
}
#[derive(Clone, Copy)]
struct ChainStep<'a> {
    sources: Option<ForceSources<'a>>,
    allow_rest: bool,
}
impl Vegetation {
    pub fn step(&mut self, world: &World, player: &Player, camera: [f32; 2], tick: u64, wind: f32) {
        self.advance(
            world,
            player,
            camera,
            tick,
            wind,
            ChainStep {
                sources: None,
                allow_rest: true,
            },
        );
    }
    pub fn step_with_forces(
        &mut self,
        world: &World,
        player: &Player,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        sources: ForceSources<'_>,
    ) {
        self.advance(
            world,
            player,
            camera,
            tick,
            wind,
            ChainStep {
                sources: Some(sources),
                allow_rest: true,
            },
        );
    }
    #[doc(hidden)]
    pub fn step_reference(
        &mut self,
        world: &World,
        player: &Player,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        sources: ForceSources<'_>,
    ) {
        self.advance(
            world,
            player,
            camera,
            tick,
            wind,
            ChainStep {
                sources: Some(sources),
                allow_rest: false,
            },
        );
    }
    pub fn valid(&self) -> bool {
        self.chains.iter().all(FlexibleBody::valid)
    }
    fn advance(
        &mut self,
        world: &World,
        player: &Player,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        input: ChainStep<'_>,
    ) {
        let n = Noise(world.terrain.seed ^ 0x913);
        let cx = (camera[0] as i32).div_euclid(CHUNK);
        let cy = (camera[1] as i32).div_euclid(CHUNK);
        for y in cy..=cy + 2 {
            for x in cx..=cx + 3 {
                let key = (x, y);
                if self.visited.contains(&key) || !world.chunks.contains_key(&key) {
                    continue;
                }
                self.visited.insert(key);
                for lx in (3..128).step_by(11) {
                    let wx = x * 128 + lx;
                    let surface = world.terrain.surface(wx);
                    for ly in 1..128 {
                        let wy = y * 128 + ly;
                        if wy < surface + 18
                            || wy > surface + 280
                            || !n.hash(wx, wy).is_multiple_of(7)
                        {
                            continue;
                        }
                        if world.get(wx, wy) == Some(0)
                            && world
                                .get(wx, wy - 1)
                                .is_some_and(|m| matches!(m, 1 | 2 | 6 | 10))
                            && (0..9).all(|d| world.get(wx, wy + d) == Some(0))
                        {
                            self.chains.push(FlexibleBody::vine(
                                wx as f32,
                                wy as f32,
                                4 + (n.hash(wx, wy + 1) % 13) as usize,
                            ));
                        }
                    }
                }
            }
        }
        for chain in &mut self.chains {
            let Some(first) = chain.nodes.first() else {
                continue;
            };
            let p = first.position;
            if p[0] >= camera[0] - 40.0
                && p[0] <= camera[0] + 440.0
                && p[1] >= camera[1] - 80.0
                && p[1] <= camera[1] + 300.0
            {
                chain.advance(world, player, tick, wind, input.sources, input.allow_rest);
            }
        }
        self.chains.retain(|c| c.life > 0.0);
    }
    pub fn pixels(&self, camera: [f32; 2], world: &World) -> Vec<[f32; 4]> {
        let mut out = Vec::new();
        let stems = [0x4e714fu32, 0x587648, 0x466a58];
        let leaves = [0x78915bu32, 0x8a9d62, 0x6d9271];
        let mut pixel = |q: [f32; 2], rgb: u32| {
            let q = [q[0].floor(), q[1].floor()];
            if q[0] >= camera[0]
                && q[0] < camera[0] + 400.0
                && q[1] >= camera[1]
                && q[1] < camera[1] + 300.0
                && !world.solid(q[0] as i32, q[1] as i32)
            {
                // Explicit single-pixel plants use the same lit path as grass.
                // Material 14 is reserved for the larger loose leaf particles.
                out.push([q[0], q[1], 16.0, rgb as f32]);
            }
        };
        for chain in &self.chains {
            let tint = chain.tint as usize % 3;
            if chain.nodes.iter().all(|n| {
                n.position[0] < camera[0] - 4.0
                    || n.position[0] > camera[0] + 404.0
                    || n.position[1] < camera[1] - 4.0
                    || n.position[1] > camera[1] + 304.0
            }) {
                continue;
            }
            let mut distance = 0usize;
            for pair in chain.nodes.windows(2) {
                let a = pair[0].position;
                let b = pair[1].position;
                let d = [b[0] - a[0], b[1] - a[1]];
                let length = d[0].hypot(d[1]).max(0.001);
                let tangent = [d[0] / length, d[1] / length];
                let normal = [tangent[1], -tangent[0]];
                // Three samples per rest-length link keep leaves attached to
                // the same nodes when the chain stretches by a fraction of a pixel.
                let steps = 3;
                for i in 0..steps {
                    let t = i as f32 / steps as f32;
                    let q = [a[0] + d[0] * t, a[1] + d[1] * t];
                    pixel(q, stems[tint]);
                    if distance % 4 == 2 {
                        let side = if distance % 8 == 2 { 1.0 } else { -1.0 };
                        for k in 1..=2 {
                            pixel(
                                [
                                    q[0] + normal[0] * side * k as f32,
                                    q[1] + normal[1] * side * k as f32,
                                ],
                                leaves[tint],
                            );
                        }
                        pixel(
                            [
                                q[0] + normal[0] * side + tangent[0],
                                q[1] + normal[1] * side + tangent[1],
                            ],
                            leaves[tint],
                        );
                    }
                    distance += 1;
                }
            }
        }
        out
    }
    pub fn blast(&mut self, x: f32, y: f32, radius: f32) {
        for c in &mut self.chains {
            c.impulse(x, y, radius * 3.0, 7.0);
        }
    }
}
