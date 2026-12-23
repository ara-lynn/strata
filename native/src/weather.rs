//! Local rain patches and cave drips. Water enters the same conservative GPU solver.
use crate::{noise::Noise, world::World};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Drop {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Weather {
    pub enabled: bool,
    pub drops: Vec<Drop>,
    #[serde(skip)]
    pub wet_cells: std::collections::HashSet<(i32, i32)>,
}
impl Default for Weather {
    fn default() -> Self {
        Self {
            enabled: true,
            drops: Vec::new(),
            wet_cells: Default::default(),
        }
    }
}
impl Weather {
    pub fn step(
        &mut self,
        world: &World,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        pours: &mut Vec<[i32; 4]>,
    ) {
        self.step_with_objects(world, |_, _| false, camera, tick, wind, pours);
    }
    pub fn step_with_objects(
        &mut self,
        world: &World,
        object_solid: impl Fn(f32, f32) -> bool,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        pours: &mut Vec<[i32; 4]>,
    ) {
        self.wet_cells.clear();
        let n = Noise(world.terrain.seed ^ 0x719);
        if self.enabled && self.drops.len() < 1200 {
            for i in 0..4 {
                let h = n.hash(tick as i32, i);
                let x = camera[0] - 30.0 + (h % 460) as f32;
                let y = camera[1] - 5.0;
                let rain = n.sample(x as f64 * 0.0017, 41.0) > -0.1;
                if rain
                    && y < (world.terrain.surface(x as i32) - 2) as f32
                    && world.get(x as i32, y as i32) == Some(0)
                    && !object_solid(x, y)
                {
                    self.drops.push(Drop {
                        x,
                        y,
                        vx: wind * 1.3,
                        vy: 150.0 + (h % 31) as f32,
                        life: 3.0,
                    });
                }
            }
            if tick.is_multiple_of(12) {
                let h = n.hash(tick as i32, 91);
                let x = camera[0] + (h % 400) as f32;
                for dy in 0..300 {
                    let y = camera[1] as i32 + dy;
                    if y > world.terrain.surface(x as i32) + 25
                        && world.get(x as i32, y) == Some(0)
                        && !object_solid(x, y as f32)
                        && world
                            .get(x as i32, y - 1)
                            .is_some_and(|m| matches!(m, 1 | 2 | 6 | 10))
                    {
                        self.drops.push(Drop {
                            x,
                            y: y as f32,
                            vx: 0.0,
                            vy: 8.0,
                            life: 4.0,
                        });
                        break;
                    }
                }
            }
        }
        self.drops.retain_mut(|d| {
            d.life -= 1.0 / 60.0;
            d.vx += (wind * 1.5 - d.vx) * 0.025;
            d.vy = (d.vy + 3.5).min(220.0);
            let steps = (d.vx.hypot(d.vy) / 60.0).ceil().max(1.0) as usize;
            for _ in 0..steps {
                let x = d.x + d.vx / (60.0 * steps as f32);
                let y = d.y + d.vy / (60.0 * steps as f32);
                self.wet_cells
                    .insert(((x / 4.0).floor() as i32, (y / 4.0).floor() as i32));
                if world.solid(x.floor() as i32, y.floor() as i32) || object_solid(x, y) {
                    if pours.len() < 64 {
                        // Deposit in a free water cell above/beside the impact,
                        // rather than injecting water inside a rotated prop.
                        let length = d.vx.hypot(d.vy).max(1.0);
                        for back in 0..=4 {
                            let px = (d.x - d.vx / length * back as f32).floor() as i32;
                            let py = (d.y - d.vy / length * back as f32).floor() as i32;
                            if world.get(px, py) == Some(0)
                                && !object_solid(px as f32 + 0.5, py as f32 + 0.5)
                            {
                                pours.push([px, py, 0, 256]);
                                break;
                            }
                        }
                    }
                    return false;
                }
                d.x = x;
                d.y = y;
            }
            d.life > 0.0
                && d.x >= camera[0] - 64.0
                && d.x <= camera[0] + 464.0
                && d.y <= camera[1] + 340.0
        });
    }
    pub fn pixels(&self, camera: [f32; 2]) -> Vec<[f32; 4]> {
        let mut out = Vec::new();
        self.write_pixels(camera, &mut out);
        out
    }
    pub fn write_pixels(&self, camera: [f32; 2], out: &mut Vec<[f32; 4]>) {
        for d in &self.drops {
            for i in 0..3 {
                let x = d.x - d.vx / 180.0 * i as f32;
                let y = d.y - i as f32;
                if x >= camera[0]
                    && x < camera[0] + 400.0
                    && y >= camera[1]
                    && y < camera[1] + 300.0
                {
                    out.push([x, y, 13.0, 0.0]);
                }
            }
        }
    }
}
