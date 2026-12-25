//! Fixed-tick sparse water samples. GPU-owned liquid never uses stale chunk floats.
use crate::{simulation::Grain, world::World};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub position: [i32; 2],
    pub water: f32,
    pub surface: f32,
    pub flow: [f32; 2],
    pub tick: u64,
}
#[derive(Default)]
pub struct LeafWater {
    pub probes: Vec<[i32; 4]>,
    cache: HashMap<(i32, i32), Sample>,
    seen: HashSet<(i32, i32)>,
}
fn key(p: [i32; 2]) -> (i32, i32) {
    (p[0].div_euclid(4), p[1].div_euclid(4))
}
impl LeafWater {
    pub fn prepare(
        &mut self,
        grains: &[Grain],
        sparks: &[crate::weapons::Spark],
        camera: [f32; 2],
        tick: u64,
    ) {
        self.probes.clear();
        self.seen.clear();
        self.cache.retain(|_, s| tick.saturating_sub(s.tick) <= 6);
        for g in grains
            .iter()
            .cycle()
            .skip(if grains.is_empty() {
                0
            } else {
                (tick as usize).wrapping_mul(127) % grains.len()
            })
            .take(grains.len())
        {
            if g.mat != 14
                || g.x < camera[0] - 16.0
                || g.x > camera[0] + 416.0
                || g.y < camera[1] - 16.0
                || g.y > camera[1] + 316.0
            {
                continue;
            }
            let pos = [g.x.floor() as i32, g.y.floor() as i32];
            if self.seen.insert(key(pos)) {
                self.probes.push([pos[0], pos[1], 0, 1]);
            }
            if self.probes.len() >= 2048 {
                break;
            }
        }
        for g in sparks {
            if self.probes.len() >= 2048 {
                break;
            }
            if g.kind != 14
                || g.x < camera[0] - 16.0
                || g.x > camera[0] + 416.0
                || g.y < camera[1] - 16.0
                || g.y > camera[1] + 316.0
            {
                continue;
            }
            let pos = [g.x.floor() as i32, g.y.floor() as i32];
            if self.seen.insert(key(pos)) {
                self.probes.push([pos[0], pos[1], 0, 1]);
            }
        }
    }
    pub fn accept(&mut self, s: Sample) {
        if s.water.is_finite() && s.surface.is_finite() && s.flow.into_iter().all(f32::is_finite) {
            self.cache.insert(key(s.position), s);
        }
    }
    fn sample(&self, world: &World, p: [f32; 2], tick: u64) -> Option<Sample> {
        let pos = p.map(|v| v.floor() as i32);
        let k = key(pos);
        let mut cached = None;
        let mut best = f32::MAX;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(s) = self
                    .cache
                    .get(&(k.0 + dx, k.1 + dy))
                    .filter(|s| tick.saturating_sub(s.tick) <= 6)
                {
                    let d = (s.position[0] as f32 - p[0]).powi(2)
                        + (s.position[1] as f32 - p[1]).powi(2);
                    if d < 25.0
                        && d < best
                        && crate::raycast::trace(
                            p,
                            [s.position[0] as f32 + 0.5, s.position[1] as f32 + 0.5],
                            |c| world.solid(c[0], c[1]),
                        )
                        .is_none()
                    {
                        best = d;
                        cached = Some(*s);
                    }
                }
            }
        }
        if cached.is_some() {
            return cached;
        }
        // Bootstrapping/headless CPU water is allowed only while *all* queried
        // chunks are CPU-owned. Once uploaded, only fixed-tick GPU feedback is used.
        let water = |y: i32| -> Option<f32> {
            let (k, i) = World::location(pos[0], y);
            let c = world.chunks.get(&k)?;
            (!c.water_on_gpu).then_some(c.water[i])
        };
        let wet = water(pos[1])?;
        let mut surface = -1.0;
        let mut distance = f32::MAX;
        for y in pos[1] - 12..=pos[1] + 8 {
            let v = water(y)?;
            if v > 0.02 && water(y - 1)? < 0.02 {
                let h = y as f32 + 1.0 - v.clamp(0.0, 1.0);
                if (h - p[1]).abs() < distance {
                    distance = (h - p[1]).abs();
                    surface = h;
                }
            }
        }
        Some(Sample {
            position: pos,
            water: wet,
            surface,
            flow: [0.0; 2],
            tick,
        })
    }
    pub fn is_wet(&self, g: &Grain, world: &World, tick: u64) -> bool {
        self.sample(world, [g.x, g.y], tick).is_some_and(|s| {
            s.water >= 0.04
                || (s.surface >= 0.0 && g.y + 1.0 >= s.surface - 0.6 && g.y < s.surface + 12.0)
        })
    }
    pub fn apply(&self, g: &mut Grain, world: &World, wind: f32, tick: u64, dt: f32) -> bool {
        if dt <= 0.0 {
            return self.is_wet(g, world, tick);
        }
        let Some(s) = self.sample(world, [g.x, g.y], tick) else {
            return false;
        };
        let touches = s.surface >= 0.0 && g.y + 1.0 >= s.surface - 0.6 && g.y < s.surface + 12.0;
        if !touches && s.water < 0.04 {
            g.ember = (g.ember - dt * 0.25).max(0.0);
            return false;
        }
        g.ember = (g.ember + dt).min(10.0);
        let hold = 2.0 + (g.seed % 101) as f32 / 100.0 * 2.5;
        let soak = ((g.ember - hold) / 2.0).clamp(0.0, 1.0);
        let drag = 1.0 - (-3.5 * dt).exp();
        g.vx += (s.flow[0].clamp(-80.0, 80.0) * 0.45 + wind * 0.035 - g.vx) * drag;
        if touches && soak == 0.0 {
            let target =
                s.surface - 0.9 + ((tick as f32 / 60.0) * 2.0 + (g.seed % 73) as f32).sin() * 0.08;
            g.y += (target - g.y) * (1.0 - (-20.0 * dt).exp());
            g.vy = 0.0;
        } else {
            let target = 1.0 + soak * 2.5 + (g.seed % 11) as f32 * 0.08;
            g.vy = target;
        }
        true
    }
}
