//! Massless, rooted angular springs. Only visible plants need simulation state.
use crate::{physics::Physics, simulation::Player, world::World};
use std::collections::HashMap;
#[derive(Clone, Copy, Default, Debug)]
pub struct Spring {
    pub angle: f32,
    pub velocity: f32,
}
#[derive(Default)]
pub struct Grass {
    pub roots: Vec<(i32, i32)>,
    pub motion: HashMap<(i32, i32), Spring>,
    scan: Option<([i32; 2], u64)>,
    previous: Option<[f32; 2]>,
    clock: f32,
}
fn hash(x: i32, y: i32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ 137;
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}
pub fn height(x: i32, y: i32) -> f32 {
    let k = hash(x + 17, y + 29);
    let a = hash(x.div_euclid(18), 11);
    let b = hash(x.div_euclid(18) + 1, 11);
    let broad = a + (b - a) * x.rem_euclid(18) as f32 / 18.0;
    (5.5 + (broad * 2.0 - 1.0) * 4.0 + (k * 6.0).floor())
        .round()
        .clamp(4.0, 14.0)
}
pub fn flower(x: i32, _y: i32) -> Option<(f32, usize)> {
    let patch = hash(x.div_euclid(55), 77);
    let f = hash(x.div_euclid(5), 31);
    (patch > 0.65 && x.rem_euclid(5) == (f * 5.0).floor() as i32)
        .then_some((12.0 + (f * 9.0).floor(), (patch * 31.0) as usize % 4))
}
pub fn point(root: [f32; 2], height: f32, k: f32, angle: f32, lean: f32) -> [f32; 2] {
    let t = (k / height).clamp(0.0, 1.0);
    [
        root[0] + angle.sin() * k * t + lean * 2.0 * t * t,
        root[1] - 1.0 - k * (angle * (0.45 + 0.55 * t)).cos(),
    ]
}
impl Grass {
    pub fn refresh(&mut self, world: &World, camera: [f32; 2], tick: u64) {
        let tile = [
            (camera[0] as i32).div_euclid(16),
            (camera[1] as i32).div_euclid(16),
        ];
        if self
            .scan
            .is_some_and(|(old, t)| old == tile && tick.saturating_sub(t) < 8)
        {
            return;
        }
        self.scan = Some((tile, tick));
        self.roots.clear();
        let x0 = camera[0] as i32 - 24;
        let y0 = camera[1] as i32 - 24;
        for (&(cx, cy), chunk) in &world.chunks {
            if cx * 128 > x0 + 448
                || cx * 128 + 128 < x0
                || cy * 128 > y0 + 356
                || cy * 128 + 128 < y0
            {
                continue;
            }
            for (i, &m) in chunk.cells.iter().enumerate() {
                if m != 12 {
                    continue;
                }
                let x = cx * 128 + (i % 128) as i32;
                let y = cy * 128 + (i / 128) as i32;
                if x >= x0
                    && x < x0 + 448
                    && y >= y0
                    && y < y0 + 356
                    && world.get(x, y - 1) == Some(0)
                {
                    self.roots.push((x, y));
                }
            }
        }
        self.roots.sort_unstable();
        self.motion
            .retain(|p, _| self.roots.binary_search(p).is_ok());
    }
    pub(crate) fn fuel_points(&self, x: i32, y: i32) -> [[f32; 2]; 3] {
        let h = flower(x, y).map_or(height(x, y), |f| f.0.max(height(x, y)));
        let angle = self.motion.get(&(x, y)).map_or(0.0, |s| s.angle);
        let lean = if hash(x + 17, y + 29) > 0.5 {
            1.0
        } else {
            -1.0
        };
        [0.25, 0.6, 0.95].map(|t| point([x as f32, y as f32], h, h * t, angle, lean))
    }
    /// Match the drawn, bent blades and flower stems to their fertile root.
    pub fn fuel_at(&self, world: &World, x: f32, y: f32) -> Option<(i32, i32)> {
        let start = self.roots.partition_point(|r| (r.0 as f32) < x - 25.0);
        for &(rx, ry) in &self.roots[start..] {
            if rx as f32 > x + 25.0 {
                break;
            }
            if world.get(rx, ry) != Some(12) || world.get(rx, ry - 1) != Some(0) {
                continue;
            }
            let h = flower(rx, ry).map_or(height(rx, ry), |f| f.0.max(height(rx, ry)));
            if y < ry as f32 - h - 2.0 || y > ry as f32 + 1.0 {
                continue;
            }
            let angle = self.motion.get(&(rx, ry)).map_or(0.0, |s| s.angle);
            if (rx as f32 - x).abs() > angle.sin().abs() * h + 3.0 {
                continue;
            }
            let lean = if hash(rx + 17, ry + 29) > 0.5 {
                1.0
            } else {
                -1.0
            };
            for k in 0..=h.ceil() as i32 {
                let q = point([rx as f32, ry as f32], h, k as f32, angle, lean);
                if (q[0] - x).abs() < 1.25 && (q[1] - y).abs() < 1.25 {
                    return Some((rx, ry));
                }
            }
        }
        None
    }
    pub fn impulse(&mut self, x: f32, y: f32, radius: f32, strength: f32) {
        for &(rx, ry) in &self.roots {
            let h = height(rx, ry);
            let d = (rx as f32 - x).hypot(ry as f32 - h * 0.5 - y);
            if d < radius {
                let side = if rx as f32 >= x { 1.0 } else { -1.0 };
                let s = self.motion.entry((rx, ry)).or_default();
                s.velocity =
                    (s.velocity + side * (1.0 - d / radius) * strength * 9.0).clamp(-16.0, 16.0);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        world: &World,
        physics: &Physics,
        player: Option<&Player>,
        camera: [f32; 2],
        wind: f32,
        tick: u64,
        dt: f32,
    ) {
        self.refresh(world, camera, tick);
        if dt <= 0.0 {
            return;
        }
        self.clock += dt;
        let current = player.map(|p| [p.x, p.y]);
        let old = self
            .previous
            .filter(|p| current.is_some_and(|c| (c[0] - p[0]).hypot(c[1] - p[1]) < 32.0))
            .or(current);
        self.previous = current;
        for &(x, y) in &self.roots {
            if world.get(x, y) != Some(12) || world.get(x, y - 1) != Some(0) {
                self.motion.remove(&(x, y));
                continue;
            }
            let grass = height(x, y);
            let plant = flower(x, y);
            let h = plant.map_or(grass, |f| f.0.max(grass));
            let phase = hash(x, 73) * std::f32::consts::TAU;
            let mut target = (wind * 0.014 * (self.clock * 1.6 + phase).sin()).clamp(-0.65, 0.65);
            let state = self.motion.entry((x, y)).or_default();
            let lean = if hash(x + 17, y + 29) > 0.5 {
                1.0
            } else {
                -1.0
            };
            if let (Some(p), Some(old)) = (player, old) {
                let speed = (p.x - old[0]) / dt;
                let reach = 5.0 + state.angle.sin().abs() * h + 2.0;
                if x as f32 >= old[0].min(p.x) - reach
                    && x as f32 <= old[0].max(p.x) + reach
                    && y as f32 >= old[1].min(p.y) - 1.0
                    && y as f32 - h <= old[1].max(p.y) + 19.0
                {
                    let direction = if speed.abs() > 1.0 {
                        speed.signum()
                    } else {
                        (x as f32 - p.x).signum()
                    };
                    let weight = (1.0 - ((x as f32 - p.x).abs() - 4.0).max(0.0) / (reach + 1.0))
                        .clamp(0.25, 1.0);
                    target = direction * weight * if speed.abs() > 1.0 { 1.15 } else { 0.75 };
                }
            }
            for t in [0.4, 0.85] {
                let q = point([x as f32, y as f32], h, h * t, state.angle, lean);
                if physics.point_solid(q[0], q[1]) {
                    target = if state.angle.abs() > 0.05 {
                        state.angle.signum() * 1.15
                    } else {
                        lean * 1.15
                    };
                }
                if let Some(v) = physics.contact_velocity(q[0], q[1]) {
                    let side = if v[0].abs() > 1.0 {
                        v[0].signum()
                    } else {
                        lean
                    };
                    target = side * (0.7 + v[0].abs().min(100.0) * 0.005);
                }
            }
            let stiffness = if plant.is_some() { 72.0 } else { 110.0 };
            let damping = if plant.is_some() { 9.0 } else { 13.0 };
            let count = (dt * 120.0).ceil().max(1.0) as usize;
            let step = dt / count as f32;
            for _ in 0..count {
                state.velocity +=
                    ((target - state.angle) * stiffness - state.velocity * damping) * step;
                state.angle = (state.angle + state.velocity * step).clamp(-1.3, 1.3);
            }
            if target.abs() < 0.001 && state.angle.abs() < 0.001 && state.velocity.abs() < 0.004 {
                state.angle = 0.0;
                state.velocity = 0.0;
            }
        }
    }
    pub fn pixels(
        &mut self,
        world: &World,
        physics: &Physics,
        camera: [f32; 2],
        tick: u64,
    ) -> Vec<[f32; 4]> {
        self.refresh(world, camera, tick);
        self.render_pixels(world, physics, camera)
    }
    pub fn render_pixels(
        &self,
        world: &World,
        physics: &Physics,
        camera: [f32; 2],
    ) -> Vec<[f32; 4]> {
        let colors = &crate::game_data::initial().appearance.grass;
        let mut pixels = Vec::with_capacity(self.roots.len() * 16);
        let mut last = None;
        let root_tag = std::cell::Cell::new((0, 0));
        let mode = std::cell::Cell::new(0.0f32);
        let mut add = |x: i32, y: i32, color: u32| {
            let root = root_tag.get();
            let tag = if mode.get() > 0.0 {
                mode.get()
            } else {
                (1024 + ((root.0 - x) & 63) + (((root.1 - y) & 63) << 6)) as f32
            };
            if last == Some((x, y, color, tag)) {
                return;
            }
            last = Some((x, y, color, tag));
            let sx = x as f32 - camera[0];
            let sy = y as f32 - camera[1];
            let aquatic = mode.get() > 0.0;
            let margin = if aquatic {
                f32::from(colors.algae_width) / 2.0
            } else {
                0.0
            };
            if sx < -margin
                || sy < 0.0
                || sx >= 400.0 + margin
                || sy
                    >= if aquatic {
                        300.0 + f32::from(colors.algae_height[1])
                    } else {
                        300.0
                    }
                || world.get(x, y) != Some(0)
                || physics.point_solid(x as f32 + 0.5, y as f32 + 0.5)
            {
                return;
            }
            if (8.0..90.0).contains(&sx) && (8.0..22.0).contains(&sy)
                || (128.0..275.0).contains(&sx) && (281.0..298.0).contains(&sy)
            {
                return;
            }
            pixels.push([x as f32, y as f32, tag, color as f32]);
        };
        let mut line = |a: [f32; 2], b: [f32; 2], color: u32| {
            let mut x = a[0].round() as i32;
            let mut y = a[1].round() as i32;
            let ex = b[0].round() as i32;
            let ey = b[1].round() as i32;
            let dx = (ex - x).abs();
            let dy = -(ey - y).abs();
            let sx = if x < ex { 1 } else { -1 };
            let sy = if y < ey { 1 } else { -1 };
            let mut error = dx + dy;
            for _ in 0..64 {
                add(x, y, color);
                if x == ex && y == ey {
                    break;
                }
                let e = error * 2;
                if e >= dy {
                    error += dy;
                    x += sx;
                }
                if e <= dx {
                    error += dx;
                    y += sy;
                }
            }
        };
        for &(x, y) in &self.roots {
            if world.get(x, y) != Some(12) || world.get(x, y - 1) != Some(0) {
                continue;
            }
            root_tag.set((x, y));
            let k = hash(x + 17, y + 29);
            let lean = if k > 0.5 { 1.0 } else { -1.0 };
            let angle = self.motion.get(&(x, y)).map_or(0.0, |s| s.angle);
            let h = height(x, y);
            let root = [x as f32, y as f32];
            // GPU selects terrestrial/algae appearance from authoritative water.
            let palette = colors.dry;
            let charred = world.color(x, y) != 0;
            let color = if charred {
                colors.charred
            } else {
                palette[(k * 3.99) as usize]
            };
            let mut old = point(root, h, 0.0, angle, lean);
            for j in 1..=h as i32 {
                let q = point(root, h, j as f32, angle, lean);
                line(old, q, color);
                old = q;
            }
            if h > 7.0 {
                let q = point(root, h, h * 0.45, angle, lean);
                line(
                    q,
                    [q[0] - lean * 2.0, q[1] - 1.0],
                    if charred {
                        colors.charred_side_leaf
                    } else {
                        colors.side_leaf
                    },
                );
            }
            if let Some((fh, style)) = flower(x, y) {
                let mut old = point(root, fh, 0.0, angle * 0.85, lean);
                for j in 1..=fh as i32 {
                    let q = point(root, fh, j as f32, angle * 0.85, lean);
                    line(
                        old,
                        q,
                        if charred {
                            colors.charred
                        } else {
                            colors.flower_stem
                        },
                    );
                    old = q;
                }
                let petal = if charred {
                    colors.charred_flower
                } else {
                    colors.petals[style]
                };
                let center = old;
                for offset in [[-1.0, 0.0], [0.0, -1.0], [1.0, 0.0], [0.0, 1.0]] {
                    let q = [center[0] + offset[0], center[1] + offset[1]];
                    line(q, q, petal);
                }
                line(
                    center,
                    center,
                    if charred {
                        colors.charred_flower
                    } else {
                        colors.flower_center
                    },
                );
            }
            if x.rem_euclid(i32::from(colors.algae_stride)) == 0 {
                mode.set(66.0 + (angle + 1.3) * 0.2);
                let anchor = [x as f32, y as f32 - 1.0];
                line(anchor, anchor, colors.algae[(k * 3.99) as usize]);
                mode.set(0.0);
            }
        }
        pixels
    }
}
