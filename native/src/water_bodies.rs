//! STRATA's seeded hydrology recipe. Geometry is immutable and indexed per chunk.
use crate::{
    noise::Noise,
    terrain::{CHUNK, HEIGHT, WIDTH},
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LakeProfile {
    pub enabled: bool,
    pub surface_spacing: i32,
    pub surface_half_width: [i32; 2],
    pub surface_depth: [i32; 2],
    pub cavern_spacing: [i32; 2],
    pub cavern_radius: [i32; 2],
    pub lava_start: i32,
}
impl LakeProfile {
    pub fn valid(self) -> bool {
        self == Self::default()
            || ((640..=2048).contains(&self.surface_spacing)
                && (64..=240).contains(&self.surface_half_width[0])
                && (self.surface_half_width[0]..=300).contains(&self.surface_half_width[1])
                && (16..=80).contains(&self.surface_depth[0])
                && (self.surface_depth[0]..=120).contains(&self.surface_depth[1])
                && (640..=2048).contains(&self.cavern_spacing[0])
                && (384..=768).contains(&self.cavern_spacing[1])
                && self.cavern_spacing[1] % 192 == 0
                && (80..=240).contains(&self.cavern_radius[0])
                && (48..=100).contains(&self.cavern_radius[1])
                && (HEIGHT - 1200..HEIGHT - 200).contains(&self.lava_start))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    None,
    Stone,
    Air,
    Water,
    Lava,
}
#[derive(Clone, Copy, Debug)]
pub struct Basin {
    pub center: [i32; 2],
    pub radius: [i32; 2],
    pub waterline: i32,
    pub lava: bool,
    seed: i32,
}
#[derive(Clone, Copy)]
pub struct BasinColumn {
    outer: [i32; 2],
    inner: Option<[i32; 2]>,
    level: i32,
    port: bool,
    lava: bool,
}
impl BasinColumn {
    pub fn cell(self, y: i32) -> Cell {
        if self.port && (self.level - 32..self.level - 4).contains(&y) {
            return Cell::Air;
        }
        if y < self.outer[0] || y > self.outer[1] {
            return Cell::None;
        }
        if self
            .inner
            .is_some_and(|[top, bottom]| (top..bottom).contains(&y))
        {
            if y < self.level {
                Cell::Air
            } else if self.lava {
                Cell::Lava
            } else {
                Cell::Water
            }
        } else {
            Cell::Stone
        }
    }
}
impl Basin {
    pub fn column(self, x: i32, n: Noise) -> Option<BasinColumn> {
        let dx = (x - self.center[0]).abs();
        let rx = self.radius[0];
        let ry = self.radius[1];
        if dx > rx + 24 {
            return None;
        }
        let span = |radius: i32, height: i32| {
            let t = dx as f64 / radius as f64;
            (1.0 - t * t).max(0.0).sqrt() * height as f64
        };
        let rough = n.sample(x as f64 * 0.085, self.seed as f64 + 71.0) * 2.8
            + n.sample(x as f64 * 0.29, self.seed as f64 + 31.0) * 1.2;
        let outer = span(rx + 10, ry + 10);
        let inner = if dx < rx {
            let half = span(rx, ry);
            Some([
                (self.center[1] as f64 - half + rough).floor() as i32,
                (self.center[1] as f64 + half + rough * 0.4).floor() as i32,
            ])
        } else {
            None
        };
        Some(BasinColumn {
            outer: [
                (self.center[1] as f64 - outer - 3.0).floor() as i32,
                (self.center[1] as f64 + outer + 3.0).ceil() as i32,
            ],
            inner,
            level: self.waterline,
            port: dx > rx * 2 / 3,
            lava: self.lava,
        })
    }
}
#[derive(Default, Clone)]
pub struct Hydrology {
    pub basins: Vec<Basin>,
    surface_lines: Vec<i32>,
    bins: Vec<Vec<usize>>,
}
impl Hydrology {
    pub fn surface_only(surface_lines: Vec<i32>) -> Self {
        Self {
            surface_lines,
            ..Default::default()
        }
    }
    pub fn add_surface_basin(&mut self, surface: &mut [i32], center: i32, radius: i32, depth: i32) {
        if self.surface_lines.is_empty() {
            self.surface_lines.resize(WIDTH as usize, -1);
        }
        let left = (center - radius).max(0) as usize;
        let right = (center + radius).min(WIDTH - 1) as usize;
        let level = *surface[left..=right].iter().max().unwrap() + 2;
        for x in left..=right {
            let u = (x as f64 - center as f64) / radius as f64;
            let envelope = (1.0 - u * u).max(0.0).powi(2);
            surface[x] =
                (surface[x] as f64 + (level + depth - surface[x]) as f64 * envelope).floor() as i32;
            if surface[x] > level {
                self.surface_lines[x] = level;
            }
        }
    }
    pub fn finish_surface(&mut self, surface: &mut [i32]) {
        crate::engine::heightfield::limit_depressions(surface, 1);
        for (x, l) in self.surface_lines.iter_mut().enumerate() {
            if *l >= 0 && surface[x] <= *l {
                *l = -1;
            }
        }
    }

    pub fn build(seed: u32, p: LakeProfile, surface: &mut [i32], entrances: &[i32]) -> Self {
        if !p.enabled {
            return Self::default();
        }
        let n = Noise(seed ^ 0x6c616b65);
        let base = surface.to_vec();
        let mut lines = vec![-1; WIDTH as usize];
        for slot in 0..WIDTH.div_euclid(p.surface_spacing) {
            let first = slot == 0;
            let center = if first {
                340
            } else {
                slot * p.surface_spacing + p.surface_spacing / 3 + (n.hash(slot, 17) % 121) as i32
                    - 60
            };
            let radius = if first {
                p.surface_half_width[0].min(120)
            } else {
                p.surface_half_width[0]
                    + (n.hash(slot, 23)
                        % (p.surface_half_width[1] - p.surface_half_width[0] + 1) as u32)
                        as i32
            };
            if center - radius < 180
                || center + radius >= WIDTH - 64
                || entrances.iter().any(|x| (center - x).abs() < radius + 75)
                || (center - WIDTH / 2).abs() < radius + 150
            {
                continue;
            }
            let left = center - radius;
            let right = center + radius;
            let level = *base[left as usize..=right as usize].iter().max().unwrap() + 3;
            let depth = p.surface_depth[0]
                + (n.hash(slot, 29) % (p.surface_depth[1] - p.surface_depth[0] + 1) as u32) as i32;
            for x in left..=right {
                let t = (x - center) as f64 / radius as f64;
                let envelope = (1.0 - t * t).max(0.0).powi(2);
                let floor = (base[x as usize] as f64
                    + (level + depth - base[x as usize]) as f64 * envelope)
                    .floor() as i32;
                surface[x as usize] = floor;
                if floor > level {
                    lines[x as usize] = level;
                }
            }
        }
        crate::engine::heightfield::limit_depressions(surface, 1);
        for (x, level) in lines.iter_mut().enumerate() {
            if *level >= 0 && surface[x] <= *level {
                *level = -1;
            }
        }
        let mut out = Self {
            surface_lines: lines,
            ..Default::default()
        };
        for column in 0..WIDTH.div_euclid(p.cavern_spacing[0]) {
            let x = column * p.cavern_spacing[0]
                + p.cavern_spacing[0] / 2
                + (n.hash(column, 41) % 161) as i32
                - 80;
            for row in 0..16 {
                let band = 2 + row * (p.cavern_spacing[1] / 192);
                let y = base[x as usize] + 64 + band * 192 + (n.hash(column, row + 81) % 33) as i32
                    - 16;
                let radius = [
                    p.cavern_radius[0] + (n.hash(column, row + 101) % 61) as i32 - 30,
                    p.cavern_radius[1] + (n.hash(column, row + 151) % 17) as i32 - 8,
                ];
                if y + radius[1] + 24 >= HEIGHT - 24 {
                    break;
                }
                out.basins.push(Basin {
                    center: [x, y],
                    radius,
                    waterline: y + radius[1] / 8,
                    lava: y >= p.lava_start,
                    seed: column * 37 + row * 79,
                });
            }
        }
        out.bins
            .resize_with(((WIDTH / CHUNK) * (HEIGHT / CHUNK)) as usize, Vec::new);
        for (id, b) in out.basins.iter().enumerate() {
            for cy in (b.center[1] - b.radius[1] - 16).div_euclid(CHUNK).max(0)
                ..=(b.center[1] + b.radius[1] + 16)
                    .div_euclid(CHUNK)
                    .min(HEIGHT / CHUNK - 1)
            {
                for cx in (b.center[0] - b.radius[0] - 24).div_euclid(CHUNK).max(0)
                    ..=(b.center[0] + b.radius[0] + 24)
                        .div_euclid(CHUNK)
                        .min(WIDTH / CHUNK - 1)
                {
                    out.bins[(cy * (WIDTH / CHUNK) + cx) as usize].push(id);
                }
            }
        }
        out
    }
    pub fn surface_line(&self, x: i32) -> Option<i32> {
        self.surface_lines
            .get(x as usize)
            .copied()
            .filter(|y| *y >= 0)
    }
    pub fn candidates(&self, ox: i32, oy: i32) -> Vec<usize> {
        let mut out = Vec::new();
        if self.bins.is_empty() {
            return out;
        }
        for cy in
            oy.div_euclid(CHUNK).max(0)..=(oy + CHUNK + 9).div_euclid(CHUNK).min(HEIGHT / CHUNK - 1)
        {
            for cx in ox.div_euclid(CHUNK).max(0)
                ..=(ox + CHUNK - 1).div_euclid(CHUNK).min(WIDTH / CHUNK - 1)
            {
                for &id in &self.bins[(cy * (WIDTH / CHUNK) + cx) as usize] {
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
        // Stable priority even when a valid custom recipe overlaps neighbouring basins.
        out.sort_unstable();
        out
    }
}
