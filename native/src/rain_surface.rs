//! Asynchronous look-ahead contacts for CPU rain over GPU-owned water.
use std::collections::HashMap;
#[derive(Clone, Copy)]
pub struct Sample {
    pub hit: Option<[f32; 2]>,
    pub tick: u64,
}
#[derive(Clone, Copy)]
pub struct Splash {
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    pub life: f32,
}
#[derive(Clone, Default)]
pub struct RainSurface {
    pub probes: Vec<[i32; 4]>,
    pub samples: HashMap<u32, Sample>,
    pub splashes: Vec<Splash>,
    pub impacts: u64,
    pub serial: u32,
    pub cursor: usize,
}
impl RainSurface {
    pub fn begin(&mut self, tick: u64) {
        self.probes.clear();
        self.samples.retain(|_, s| tick.saturating_sub(s.tick) <= 8);
        self.splashes.retain_mut(|s| {
            s.life -= 1.0 / 60.0;
            s.position[0] += s.velocity[0] / 60.0;
            s.position[1] += s.velocity[1] / 60.0;
            s.velocity[1] += 120.0 / 60.0;
            s.life > 0.0
        });
    }
    pub fn feedback(&mut self, id: u32, hit: bool, point: [f32; 2], tick: u64) {
        if point.into_iter().all(f32::is_finite) {
            self.samples.insert(
                id,
                Sample {
                    hit: hit.then_some(point),
                    tick,
                },
            );
        }
    }
    pub fn impact(&mut self, position: [f32; 2], vx: f32) {
        self.impacts += 1;
        for side in [-1.0, 1.0] {
            if self.splashes.len() >= 128 {
                break;
            }
            self.splashes.push(Splash {
                position,
                velocity: [side * 9.0 + vx * 0.04, -16.0],
                life: 0.22,
            });
        }
    }
}
