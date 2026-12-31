//! STRATA v7 island recipe. Geography, geology and basin contents are game data.
use crate::{
    engine::cave_columns::Mask,
    engine::scalar_grid::ScalarGrid,
    noise::Noise,
    terrain::{AREA, CHUNK, Chunk, HEIGHT, WIDTH},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub enabled: bool,
    pub ocean_width: i32,
    pub sea_level: i32,
    pub ocean_depth: i32,
    pub mountain: [i32; 3],
    pub gorge: [i32; 3],
    pub terrace_height: [i32; 2],
    pub lakes: [[i32; 3]; 5],
    pub rivers: [[i32; 2]; 2],
    pub cavity_scale: [f64; 2],
    pub cavity_threshold: f64,
    pub lava_start: i32,
    pub edge_roughness: f64,
}
impl Profile {
    pub fn valid(self) -> bool {
        self == Self::default()
            || self.enabled
                && (400..=1600).contains(&self.ocean_width)
                && (900..=1500).contains(&self.sea_level)
                && (160..=600).contains(&self.ocean_depth)
                && self.mountain[0] > self.ocean_width + self.mountain[1]
                && self.mountain[0] + self.mountain[1] < WIDTH - self.ocean_width
                && (1000..=2600).contains(&self.mountain[1])
                && (700..=1150).contains(&self.mountain[2])
                && (800..=1800).contains(&self.gorge[2])
                && (1000..=2400).contains(&self.gorge[1])
                && self.gorge[0] > self.ocean_width + self.gorge[1]
                && self.gorge[0] + self.gorge[1] < WIDTH - self.ocean_width
                && self.terrace_height.iter().all(|v| (24..=96).contains(v))
                && self.lakes.iter().all(|v| {
                    v[0] > v[1] + 100
                        && v[0] + v[1] < WIDTH - 100
                        && (100..=400).contains(&v[1])
                        && (24..=140).contains(&v[2])
                })
                && self.rivers.iter().all(|v| {
                    v[0] >= self.ocean_width && v[0] < v[1] && v[1] <= WIDTH - self.ocean_width
                })
                && self
                    .cavity_scale
                    .iter()
                    .all(|v| v.is_finite() && (0.0005..=0.008).contains(v))
                && self.cavity_threshold.is_finite()
                && (0.05..=0.4).contains(&self.cavity_threshold)
                && (HEIGHT - 1600..HEIGHT - 400).contains(&self.lava_start)
                && self.edge_roughness.is_finite()
                && (0.0..=8.0).contains(&self.edge_roughness)
    }
}
#[derive(Clone, Copy)]
pub struct Pool {
    pub level: i32,
    pub lava: bool,
    pub bounds: [i32; 4],
}
pub struct Island {
    pub profile: Profile,
    pub surface: Arc<[i32]>,
    pub back_surface: Arc<[i32]>,
    pub waterlines: Vec<i32>,
    pub cavities: ScalarGrid,
    pub labels: Vec<u32>,
    pub pools: Vec<Pool>,
    pub ledges: Vec<[i32; 5]>,
    overhangs: Mask,
    rock_shell: Mask,
    geology: ScalarGrid,
    edge_noise: ScalarGrid,
    n: Noise,
}
static CACHE: OnceLock<Mutex<Vec<(u32, Profile, Arc<Island>)>>> = OnceLock::new();
fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
impl Island {
    pub fn shared(seed: u32, p: Profile) -> Arc<Self> {
        let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
        if let Some((_, _, v)) = cache
            .iter()
            .find(|(s, profile, _)| *s == seed && *profile == p)
        {
            return v.clone();
        }
        let island = Arc::new(Self::build(seed, p));
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((seed, p, island.clone()));
        island
    }
    fn build(seed: u32, p: Profile) -> Self {
        let n = Noise(seed ^ 0x157a7d);
        let mut surface: Vec<i32> = (0..WIDTH)
            .map(|x| {
                let edge = x.min(WIDTH - 1 - x);
                if edge < p.ocean_width {
                    return p.sea_level
                        + (p.ocean_depth as f64
                            * (1.0 - edge as f64 / p.ocean_width as f64).powf(0.85))
                        .ceil() as i32;
                }
                let land = p.sea_level as f64 - 180.0
                    + n.fbm(x as f64 * 0.0007, 17.0, 3) * 90.0
                    + n.sample(x as f64 * 0.004, 47.0) * 8.0
                    + n.sample(x as f64 * 0.00018, 73.0) * 260.0;
                let envelope = |a: [i32; 3]| {
                    let t = (x - a[0]) as f64 / a[1] as f64;
                    (1.0 - t * t).max(0.0)
                };
                let mountain = -envelope(p.mountain).powf(1.15) * p.mountain[2] as f64;
                let gorge_t = (x - p.gorge[0]).abs() as f64 / p.gorge[1] as f64;
                let gorge = (1.0 - smooth((gorge_t - 0.5) / 0.5)) * p.gorge[2] as f64;
                let floor_blend = 1.0 - smooth((gorge_t - 0.43) / 0.12);
                let mut y = land + mountain + gorge;
                if mountain.abs() > 30.0 {
                    let step = p.terrace_height[0] as f64;
                    y = (y / step).round() * step;
                }
                if gorge > 40.0 && floor_blend < 0.98 {
                    let step = p.terrace_height[1] as f64;
                    y = (y / step).round() * step;
                }
                if gorge_t < 0.55 {
                    let floor = (p.sea_level - 100 + p.gorge[2]) as f64
                        + n.fbm(x as f64 * 0.002, 25.0, 2) * 10.0;
                    y = y * (1.0 - floor_blend) + floor * floor_blend;
                }
                let coast = smooth((edge - p.ocean_width) as f64 / 420.0);
                y = (p.sea_level - 2) as f64 * (1.0 - coast) + y * coast;
                let center = (x - WIDTH / 2).abs();
                let flat = 1.0 - smooth((center - 120) as f64 / 180.0);
                y = y * (1.0 - flat) + (p.sea_level - 100) as f64 * flat;
                y.floor().clamp(160.0, (HEIGHT - 1000) as f64) as i32
            })
            .collect();
        let mut waterlines = vec![-1; WIDTH as usize];
        for x in 0..WIDTH {
            if x < p.ocean_width || x >= WIDTH - p.ocean_width {
                waterlines[x as usize] = p.sea_level;
            }
        }
        for [center, radius, depth] in p.lakes {
            let level =
                surface[(center - radius) as usize].max(surface[(center + radius) as usize]) + 4;
            for x in center - radius..=center + radius {
                let u = (x - center) as f64 / radius as f64;
                let bottom =
                    level + (depth as f64 * (1.0 - u * u).max(0.0).powf(1.4)).round() as i32;
                surface[x as usize] = surface[x as usize].max(bottom);
                if surface[x as usize] > level {
                    waterlines[x as usize] = level;
                }
            }
        }
        for [left, right] in p.rivers {
            let endpoint = |x: i32| {
                let i = x as usize;
                if waterlines[i] >= 0 {
                    waterlines[i]
                } else if let Some(level) = (1..=32).find_map(|d| {
                    [x - d, x + d]
                        .into_iter()
                        .filter(|v| (0..WIDTH).contains(v))
                        .map(|v| waterlines[v as usize])
                        .find(|v| *v >= 0)
                }) {
                    level
                } else if x <= p.ocean_width || x >= WIDTH - p.ocean_width - 1 {
                    p.sea_level
                } else {
                    surface[i] - 2
                }
            };
            let a = endpoint(left);
            let b = endpoint(right);
            for x in left..=right {
                let t = (x - left) as f64 / (right - left) as f64;
                let level = (a as f64 * (1.0 - t) + b as f64 * t).round() as i32;
                if waterlines[x as usize] < 0 {
                    waterlines[x as usize] = level;
                }
                let depth = 12 + (n.sample(x as f64 * 0.008, 91.0) * 3.0).round() as i32;
                surface[x as usize] = surface[x as usize].max(waterlines[x as usize] + depth);
            }
        }
        // Multi-scale, world-aligned relief also reaches terraces, the spawn and lake beds.
        // Liquid heads remain independent and horizontal.
        for x in 0..WIDTH {
            let relief = n.sample(x as f64 * 0.018, 137.0) * p.edge_roughness * 1.8
                + n.sample(x as f64 * 0.075, 219.0) * p.edge_roughness * 0.65
                + n.sample(x as f64 * 0.24, 331.0) * p.edge_roughness * 0.25;
            surface[x as usize] += relief.round() as i32;
            if waterlines[x as usize] >= 0 {
                surface[x as usize] = surface[x as usize].max(waterlines[x as usize] + 1);
            }
        }
        let edge_noise = ScalarGrid::new(
            (WIDTH / 16 + 1) as usize,
            (HEIGHT / 16 + 1) as usize,
            16,
            |x, y| (n.fbm(x as f64 * 0.041, y as f64 * 0.041, 2) * p.edge_roughness) as f32,
        );
        // Real erosion alcoves under selected terrace edges, indexed by columns.
        let mut overhangs = Mask::new(WIDTH as usize);
        let mut rock_shell = Mask::new(WIDTH as usize);
        let mut ledges = Vec::new();
        for bucket in (1000..WIDTH - 1000).step_by(320) {
            let edge = (bucket..(bucket + 320).min(WIDTH - 1))
                .filter(|&x| {
                    ((x - p.mountain[0]).abs() < p.mountain[1]
                        || (x - p.gorge[0]).abs() < p.gorge[1])
                        && surface[x as usize].abs_diff(surface[x as usize - 1]) >= 32
                })
                .max_by_key(|&x| surface[x as usize].abs_diff(surface[x as usize - 1]));
            let Some(edge) = edge else {
                continue;
            };
            let side = if surface[edge as usize] > surface[edge as usize - 1] {
                1
            } else {
                -1
            };
            let width = 144 + (n.hash(bucket, 193) % 81) as i32;
            if (edge - width..=edge + width).any(|x| waterlines[x as usize] >= 0) {
                continue;
            }
            let top = surface[edge as usize].min(surface[edge as usize - 1]);
            let drop = surface[(edge + side * 96) as usize] - top;
            let height = (drop - 20).clamp(28, 96);
            let center = [
                (edge - side * width / 4) as f64,
                (top + 14 + height / 2) as f64,
            ];
            overhangs.ellipse(center, [width as f64 * 0.75, height as f64 * 0.5]);
            rock_shell.ellipse(
                center,
                [width as f64 * 0.75 + 6.0, height as f64 * 0.5 + 18.0],
            );
            ledges.push([edge, top, side, width, height]);
        }
        let roof_relief = |x: usize, y: i32| {
            (n.sample(x as f64 * 0.075, y as f64 * 0.025) * p.edge_roughness).round() as i32
        };
        overhangs.finish(2, roof_relief);
        rock_shell.finish(2, roof_relief);
        // The rear geological wall follows the same large landforms, not every foreground step.
        let mut back = vec![0; WIDTH as usize];
        let prefix: Vec<i64> = std::iter::once(0)
            .chain(surface.iter().scan(0i64, |s, v| {
                *s += *v as i64;
                Some(*s)
            }))
            .collect();
        for x in 0..WIDTH as usize {
            let a = x.saturating_sub(72);
            let b = (x + 73).min(surface.len());
            let mean = ((prefix[b] - prefix[a]) / (b - a) as i64) as i32;
            back[x] = surface[x].max(mean + 12);
        }
        let mut cavities = ScalarGrid::new(
            (WIDTH / 16 + 1) as usize,
            (HEIGHT / 16 + 1) as usize,
            16,
            |x, y| {
                let sx = x.clamp(0, WIDTH - 1) as usize;
                if x < 32 || x > WIDTH - 32 || y < surface[sx] + 96 || y > HEIGHT - 96 {
                    return -1.0;
                }
                let warp = n.sample(x as f64 * 0.0007, y as f64 * 0.0008) * 0.45;
                (n.fbm(
                    x as f64 * p.cavity_scale[0] + warp,
                    y as f64 * p.cavity_scale[1] - warp,
                    3,
                ) - p.cavity_threshold) as f32
            },
        );
        let (labels, regions) = cavities.components8();
        let pools = regions
            .iter()
            .map(|(b, _)| {
                let bounds = b.map(|v| v as i32 * 16);
                Pool {
                    level: bounds[1] + ((bounds[3] - bounds[1]) as f32 * 0.42) as i32,
                    lava: bounds[1] >= p.lava_start,
                    bounds,
                }
            })
            .collect::<Vec<_>>();
        for (i, id) in labels.iter().enumerate() {
            if *id > 0 && regions[*id as usize].1 < 12 {
                cavities.values[i] = -1.0;
            }
        }
        let geology = ScalarGrid::new(
            (WIDTH / 32 + 1) as usize,
            (HEIGHT / 32 + 1) as usize,
            32,
            |x, y| {
                n.fbm(
                    x as f64 * 0.00055,
                    y as f64 * 0.0025 + n.sample(x as f64 * 0.00035, 7.0) * 0.4,
                    3,
                ) as f32
            },
        );
        Self {
            profile: p,
            surface: surface.into(),
            back_surface: back.into(),
            waterlines,
            cavities,
            labels,
            pools,
            ledges,
            overhangs,
            rock_shell,
            geology,
            edge_noise,
            n,
        }
    }
    pub fn cavity(&self, x: i32, y: i32) -> Option<(u32, f32)> {
        if !(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) {
            return None;
        }
        let x = (x + self.edge_noise.sample(x, y).round() as i32).clamp(0, WIDTH - 1);
        self.cavity_at(x, y)
    }
    fn cavity_at(&self, x: i32, y: i32) -> Option<(u32, f32)> {
        if x < 0 || x >= WIDTH || y < 0 || y >= HEIGHT {
            return None;
        }
        let d = self.cavities.sample(x, y);
        if d <= 0.0 {
            return None;
        }
        let (corners, _) = self.cavities.corners(x, y);
        let best = corners
            .into_iter()
            .max_by(|a, b| self.cavities.values[*a].total_cmp(&self.cavities.values[*b]))
            .unwrap();
        let id = self.labels[best];
        (id > 0).then_some((id, d))
    }
    fn material(&self, x: i32, y: i32) -> u8 {
        if y >= HEIGHT - 640 {
            return 2;
        }
        let surface = self.surface[x as usize];
        let depth = y - surface;
        if depth < 0 {
            return 0;
        }
        if self.rock_shell.contains(x, y) {
            return 2;
        }
        let edge = x.min(WIDTH - 1 - x);
        let sand_depth = if edge < self.profile.ocean_width {
            80
        } else {
            ((self.profile.ocean_width + 600 - edge) as f32 / 600.0 * 64.0).clamp(0.0, 64.0) as i32
        };
        if depth < sand_depth {
            return 3;
        }
        let mountain = (x - self.profile.mountain[0]).abs() < self.profile.mountain[1]
            && surface < self.profile.sea_level - 220;
        if mountain && depth < 360 {
            return 2;
        }
        if self.waterlines[x as usize] >= 0 && depth < 18 {
            return 3;
        }
        if depth < 20 {
            return if depth == 0 && self.n.sample(x as f64 * 0.025, 19.0) > -0.2 {
                12
            } else {
                10
            };
        }
        let soil_depth = 160 + (self.geology.sample(x, y) * 90.0) as i32;
        if !mountain && depth < soil_depth {
            return if depth < 72 { 10 } else { 6 };
        }
        let field = self.geology.sample(x, y);
        if field < -0.18 {
            6
        } else if field > 0.12 {
            1
        } else {
            2
        }
    }
    pub fn sample(&self, x: i32, y: i32) -> (u8, u8, f32) {
        if !(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) {
            return (0, 0, 0.0);
        }
        // Warp solid boundaries sideways to roughen otherwise vertical terrace faces.
        // Sampling a cached field avoids per-pixel fBM in chunk generation.
        let world_x = x;
        let x = (x + self.edge_noise.sample(x, y).round() as i32).clamp(0, WIDTH - 1);
        let mut water = 0.0;
        let mut mat = self.material(x, y);
        if self.overhangs.contains(x, y) {
            return (0, 0, 0.0);
        }
        let cave = self.cavity_at(x, y);
        let mut back = if y >= self.back_surface[x as usize] {
            self.material(x, y).max(1)
        } else {
            0
        };
        if let Some((id, d)) = cave {
            mat = 0;
            if d > 0.10 {
                back = 0;
            }
            let pool = self.pools[id as usize];
            if y >= pool.level {
                if pool.lava {
                    mat = crate::reactive_liquids::LAVA;
                } else {
                    water = 1.0;
                }
            }
            if self.cavity_at(x, y + 1).is_none() {
                mat = if y >= HEIGHT - 640 { 2 } else { 4 };
                water = 0.0;
            }
        }
        let waterline = self.waterlines[world_x as usize];
        if mat == 0 && waterline >= 0 && y >= waterline && y < self.surface[x as usize] + 8 {
            water = 1.0;
        }
        (mat, back, water)
    }
    pub fn generate(&self, ox: i32, oy: i32) -> Chunk {
        let mut out = Chunk {
            may_have_lava: false,
            cells: vec![0; AREA],
            background: vec![0; AREA],
            water: vec![0.0; AREA],
            anchors: vec![0; AREA],
            dirty: true,
            modified: false,
            water_on_gpu: false,
            collision_revision: [0; 16],
        };
        let first = (-8..CHUNK + 8)
            .filter_map(|x| {
                let x = ox + x;
                if !(0..WIDTH).contains(&x) {
                    return None;
                }
                let s = self.surface[x as usize];
                let w = self.waterlines[x as usize];
                Some(if w >= 0 { s.min(w) } else { s })
            })
            .min()
            .unwrap_or(HEIGHT);
        if oy + CHUNK <= first - 16 {
            return out;
        }
        for y in 0..CHUNK {
            for x in 0..CHUNK {
                let gx = ox + x;
                let gy = oy + y;
                if !(0..WIDTH).contains(&gx) || !(0..HEIGHT).contains(&gy) {
                    continue;
                }
                let i = (y * CHUNK + x) as usize;
                let (mat, back, water) = self.sample(gx, gy);
                out.water[i] = water;
                out.may_have_lava |= mat == crate::reactive_liquids::LAVA;
                out.cells[i] = mat;
                out.background[i] = back;
                if back != 0
                    && matches!(mat, 1 | 2 | 6 | 9 | 10)
                    && gx.rem_euclid(48) == 24
                    && gy.rem_euclid(48) == 24
                {
                    out.anchors[i] = mat;
                }
            }
        }
        out
    }
}
