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
pub struct LeafWater {
    profile: &'static crate::engine::surface_float::Profile,
    pub probes: Vec<[i32; 4]>,
    cache: HashMap<(i32, i32), Sample>,
    seen: HashSet<(i32, i32)>,
}
impl Default for LeafWater {
    fn default() -> Self {
        Self {
            profile: crate::catalog::initial().leaf_water.data(),
            probes: Vec::new(),
            cache: HashMap::new(),
            seen: HashSet::new(),
        }
    }
}
fn contact(y: f32, s: Sample) -> crate::engine::surface_float::Contact {
    let touches = s.surface >= 0.0 && y + 1.0 >= s.surface - 0.6 && y < s.surface + 12.0;
    crate::engine::surface_float::Contact {
        surface: touches.then_some(s.surface),
        immersed: s.water >= 0.04,
        flow_x: s.flow[0],
    }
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
        self.sample(world, [g.x, g.y], tick)
            .is_some_and(|s| contact(g.y, s).is_wet())
    }
    pub fn apply(&self, g: &mut Grain, world: &World, wind: f32, tick: u64, dt: f32) -> bool {
        if dt <= 0.0 {
            return self.is_wet(g, world, tick);
        }
        let Some(sample) = self.sample(world, [g.x, g.y], tick) else {
            return false;
        };
        use crate::engine::surface_float::{Forcing, State, Variations};
        let mut state = State {
            y: g.y,
            vx: g.vx,
            vy: g.vy,
            wet_time: g.ember,
        };
        let wet = self.profile.step(
            &mut state,
            contact(g.y, sample),
            Forcing {
                wind,
                time: tick as f32 / 60.0,
                dt,
            },
            Variations {
                hold_unit: (g.seed % 101) as f32 / 100.0,
                bob_phase: (g.seed % 73) as f32,
                sink_steps: (g.seed % 11) as f32,
            },
        );
        (g.y, g.vx, g.vy, g.ember) = (state.y, state.vx, state.vy, state.wet_time);
        wet
    }
}
