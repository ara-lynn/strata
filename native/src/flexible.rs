//! Reusable Verlet chains: vines now, ropes can use the same nodes and constraints.
pub use crate::engine::chain::Node;
use crate::engine::{
    chain::{ForceSamples, constrain, constrain_bounded},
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
    #[serde(skip)]
    forces: ForceSamples,
    pub nodes: Vec<Node>,
    pub anchored: bool,
    life: f32,
    #[serde(default)]
    tint: u8,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Vegetation {
    pub chains: Vec<FlexibleBody>,
    visited: HashSet<Key>,
}
impl FlexibleBody {
    pub fn vine(x: f32, y: f32, length: usize) -> Self {
        Self {
            forces: Default::default(),
            nodes: (0..=length)
                .map(|i| {
                    let p = [x, y + i as f32 * 3.0];
                    Node::at(p)
                })
                .collect(),
            anchored: true,
            life: 10.0,
            tint: (Noise(0x7a31).hash(x as i32, y as i32) % 3) as u8,
        }
    }
    pub fn impulse(&mut self, x: f32, y: f32, radius: f32, strength: f32) {
        for node in self.nodes.iter_mut().skip(usize::from(self.anchored)) {
            let d = [node.position[0] - x, node.position[1] - y];
            let distance = d[0].hypot(d[1]).max(1.0);
            if distance < radius {
                let power = (1.0 - distance / radius) * strength;
                node.previous[0] -= d[0] / distance * power;
                node.previous[1] -= d[1] / distance * power;
            }
        }
    }
    pub fn step(&mut self, world: &World, player: &Player, tick: u64, wind: f32) {
        self.advance(world, player, tick, wind, None);
    }
    pub fn step_with_forces(
        &mut self,
        world: &World,
        player: &Player,
        tick: u64,
        wind: f32,
        sources: ForceSources<'_>,
    ) {
        self.advance(world, player, tick, wind, Some(sources));
    }
    pub fn field_queries(&self) -> u64 {
        self.forces.field_queries
    }
    pub fn flow_queries(&self) -> u64 {
        self.forces.flow_queries
    }
    pub fn valid(&self) -> bool {
        !self.nodes.is_empty() && self.life.is_finite() && self.nodes.iter().all(Node::valid)
    }
    fn advance(
        &mut self,
        world: &World,
        player: &Player,
        tick: u64,
        wind: f32,
        sources: Option<ForceSources<'_>>,
    ) {
        let Some(first) = self.nodes.first() else {
            return;
        };
        let root = first.position;
        let forcing = sources.filter(|&s| {
            self.forces
                .prepare(s, *crate::catalog::get().material_profile(14), &self.nodes)
        });
        if self.anchored && world.get(root[0] as i32, (root[1] - 1.0) as i32) == Some(0) {
            self.anchored = false;
        }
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
            if world.solid(n.position[0].floor() as i32, n.position[1].floor() as i32) {
                n.position = old;
                n.previous = old;
            }
        }
        let driven = forcing.is_some()
            && (usize::from(self.anchored)..self.nodes.len()).any(|i| self.forces.forced(i));
        if driven {
            constrain_bounded(
                &mut self.nodes,
                self.anchored.then_some(root),
                3.0,
                5,
                32,
                0.15,
            );
        } else {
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
                if crate::engine::grid_traversal::trace(old, node.position, |c| {
                    world.solid(c[0], c[1])
                })
                .is_some()
                {
                    node.position = old;
                    node.previous = old;
                }
            }
        }
    }
}
impl Vegetation {
    pub fn step(&mut self, world: &World, player: &Player, camera: [f32; 2], tick: u64, wind: f32) {
        self.advance(world, player, camera, tick, wind, None);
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
        self.advance(world, player, camera, tick, wind, Some(sources));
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
        sources: Option<ForceSources<'_>>,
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
                chain.advance(world, player, tick, wind, sources);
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
