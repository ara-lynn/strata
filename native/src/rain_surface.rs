//! Asynchronous look-ahead contacts for CPU rain over GPU-owned water.
use std::collections::HashMap;
pub const NO_STOP: u32 = 4096; // Small exact integer, distinct from all 12-bit relative cells.
#[derive(Clone, Copy)]
pub struct Sample {
    pub hit: Option<[f32; 2]>,
    pub tick: u64,
    pub forecast: Option<crate::engine::sweep_forecast::SweepForecast>,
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
    pub force_queries: [usize; 2],
    pub forecast_waits: usize,
    pub samples: HashMap<u32, Sample>,
    pub splashes: Vec<Splash>,
    pub impacts: u64,
    pub serial: u32,
    pub cursor: usize,
}
impl RainSurface {
    pub fn begin(&mut self, tick: u64) {
        self.probes.clear();
        self.force_queries = [0; 2];
        self.forecast_waits = 0;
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
        if self.samples.get(&id).is_some_and(|s| s.tick > tick) {
            return;
        }
        if point.into_iter().all(f32::is_finite) {
            self.samples.insert(
                id,
                Sample {
                    hit: hit.then_some(point),
                    tick,
                    forecast: None,
                },
            );
        }
    }
    pub fn feedback_sweep(
        &mut self,
        request: [i32; 4],
        hit: bool,
        point: [f32; 2],
        stop: u32,
        tick: u64,
    ) {
        if self
            .samples
            .get(&(request[2] as u32))
            .is_some_and(|s| s.tick > tick)
        {
            return;
        }
        let [from, to] = decode_sweep(request);
        let offset =
            [stop & 63, (stop >> 6) & 63].map(|n| if n >= 32 { n as i32 - 64 } else { n as i32 });
        let cell =
            (stop < NO_STOP).then_some(std::array::from_fn(|i| from[i].floor() as i32 + offset[i]));
        if point.into_iter().all(f32::is_finite) {
            self.samples.insert(
                request[2] as u32,
                Sample {
                    hit: hit.then_some(point),
                    tick,
                    forecast: Some(crate::engine::sweep_forecast::SweepForecast {
                        from,
                        to,
                        stop: cell,
                    }),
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

/// A shared fine grid keeps the next step exactly on its three-step forecast.
/// Coordinates are sub-art-pixel; the rendered pixel grid is unchanged.
pub fn next_point(from: [f32; 2], velocity: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| from[i] + (velocity[i] * 128.0 / 60.0).round() / 128.0)
}
pub fn encode_sweep(from: [f32; 2], velocity: [f32; 2], id: u32) -> [i32; 4] {
    let start = from.map(|v| (v * 128.0).round() as i32);
    let offset = velocity.map(|v| ((v * 128.0 / 60.0).round() * 3.0).clamp(-2047.0, 2047.0) as i32);
    [
        start[0],
        start[1],
        id as i32,
        9 | ((offset[0] & 4095) << 8) | ((offset[1] & 4095) << 20),
    ]
}
pub fn decode_sweep(request: [i32; 4]) -> [[f32; 2]; 2] {
    let packed = request[3] as u32;
    let offset = [(packed >> 8) & 4095, (packed >> 20) & 4095]
        .map(|v| if v >= 2048 { v as i32 - 4096 } else { v as i32 });
    let from = [request[0] as f32 / 128.0, request[1] as f32 / 128.0];
    [
        from,
        std::array::from_fn(|i| from[i] + offset[i] as f32 / 128.0),
    ]
}

/// Encode a stop relative to the request start; the swept path stays within ±16 cells.
pub fn encode_stop(request: [i32; 4], cell: [i32; 2]) -> u32 {
    let from = decode_sweep(request)[0].map(|v| v.floor() as i32);
    ((cell[0] - from[0]) as u32 & 63) | (((cell[1] - from[1]) as u32 & 63) << 6)
}
