//! STRATA v6 world recipe. Game landmarks and seeded topology, not engine physics.
use crate::{
    engine::cave_columns::{Mask, spanning_tree},
    noise::Noise,
    terrain::{HEIGHT, SKY, WIDTH},
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub enabled: bool,
    /// Centre X, half width, depth. Zero triples disable optional valleys.
    #[serde(default)]
    pub depressions: [[i32; 3]; 2],
    #[serde(default)]
    pub rolling_height: f64,
    #[serde(default)]
    pub rolling_scale: f64,
    pub mountain_center: i32,
    pub mountain_half_width: i32,
    pub mountain_height: i32,
    pub gorge_center: i32,
    pub gorge_half_width: i32,
    pub gorge_depth: i32,
    pub mountain_lake_center: i32,
    pub mountain_lake_radius: i32,
    pub mountain_lake_depth: i32,
    pub swamp_region: [i32; 2],
    pub swamp_spacing: i32,
    pub cave_spacing: [i32; 2],
    pub corridor_radius: [i32; 2],
    pub loop_percent: u32,
    pub holes: [i32; 5],
    pub side_entrances: [i32; 2],
    pub entrance_run: i32,
}
impl Profile {
    pub fn valid(self) -> bool {
        self == Self::default()
            || ((500..WIDTH - 1000).contains(&self.mountain_center)
                && self.depressions.iter().all(|&[c, w, d]| {
                    [c, w, d] == [0, 0, 0]
                        || ((360..=1200).contains(&w)
                            && (180..=600).contains(&d)
                            && c > w + 200
                            && c < WIDTH - w - 200)
                })
                && self.rolling_height.is_finite()
                && (0.0..=180.0).contains(&self.rolling_height)
                && self.rolling_scale.is_finite()
                && (self.rolling_height == 0.0 || (0.0001..=0.003).contains(&self.rolling_scale))
                && (800..=2200).contains(&self.mountain_half_width)
                && (350..=700).contains(&self.mountain_height)
                && self.mountain_center - self.mountain_half_width >= 180
                && self.mountain_center + self.mountain_half_width < WIDTH - 100
                && self.gorge_center.abs_diff(self.mountain_center)
                    < (self.mountain_half_width / 2) as u32
                && (100..=350).contains(&self.gorge_half_width)
                && (80..=300).contains(&self.gorge_depth)
                && self.mountain_lake_center.abs_diff(self.mountain_center)
                    < (self.mountain_half_width / 2) as u32
                && (80..=180).contains(&self.mountain_lake_radius)
                && (24..=70).contains(&self.mountain_lake_depth)
                && self.mountain_lake_center >= self.mountain_lake_radius * 2
                && self.mountain_lake_center < WIDTH - self.mountain_lake_radius * 2
                && self.swamp_region[0] > self.mountain_center + self.mountain_half_width
                && self.swamp_region[1] > self.swamp_region[0] + 400
                && self.swamp_region[1] < WIDTH - 100
                && (140..=280).contains(&self.swamp_spacing)
                && (384..=768).contains(&self.cave_spacing[0])
                && (160..=240).contains(&self.cave_spacing[1])
                && (14..=24).contains(&self.corridor_radius[0])
                && (self.corridor_radius[0]..=30).contains(&self.corridor_radius[1])
                && self.holes.iter().all(|x| *x > 200 && *x < WIDTH - 200)
                && self.loop_percent <= 40
                && self
                    .side_entrances
                    .iter()
                    .all(|x| *x > 200 && *x < WIDTH - 500)
                && (180..=480).contains(&self.entrance_run))
    }
    pub fn rolling(self, seed: u32, x: i32, forest_weight: f64) -> f64 {
        if !self.enabled || self.rolling_height == 0.0 {
            return 0.0;
        }
        let n = Noise(seed ^ 0x72696467);
        let t = ((x as f64 - 180.0) / 360.0).clamp(0.0, 1.0);
        let fade = t * t * (3.0 - 2.0 * t);
        let broad = n.fbm(x as f64 * self.rolling_scale, 37.0, 2);
        let valley = n.sample(x as f64 * self.rolling_scale * 0.23, 83.0) * 0.5;
        (broad + valley) * self.rolling_height * (0.35 + 0.65 * forest_weight) * fade
    }
    pub fn relief(self, x: i32) -> f64 {
        if !self.enabled {
            return 0.0;
        }
        let envelope = |center: i32, width: i32| {
            let t = (x as f64 - center as f64) / width as f64;
            if t.abs() < 1.0 {
                (1.0 - t * t).powi(2)
            } else {
                0.0
            }
        };
        let mountain =
            -envelope(self.mountain_center, self.mountain_half_width) * self.mountain_height as f64;
        let gorge = envelope(self.gorge_center, self.gorge_half_width) * self.gorge_depth as f64;
        let valleys = self
            .depressions
            .into_iter()
            .filter(|v| v[1] > 0)
            .map(|[c, w, d]| envelope(c, w) * d as f64)
            .sum::<f64>();
        mountain + gorge + valleys
    }
    pub fn wetland(self, x: i32) -> bool {
        self.enabled && (self.swamp_region[0]..self.swamp_region[1]).contains(&x)
    }
}
pub struct Network {
    pub mask: Mask,
    pub mouths: Mask,
    pub rooms: Vec<[f64; 2]>,
    pub links: Vec<[usize; 2]>,
}
impl Default for Network {
    fn default() -> Self {
        Self {
            mask: Mask::default(),
            mouths: Mask::default(),
            rooms: Vec::new(),
            links: Vec::new(),
        }
    }
}
impl Network {
    pub fn build(
        seed: u32,
        p: Profile,
        surface: &[i32],
        hydro: &crate::water_bodies::Hydrology,
        holes: &[i32],
    ) -> Self {
        let n = Noise(seed ^ 0x63617665);
        let cols = (WIDTH / p.cave_spacing[0]) as usize;
        let rows = ((HEIGHT - SKY - 300) / p.cave_spacing[1]) as usize;
        let datum = SKY as f64 + crate::game_data::initial().world.surface.base_height;
        let mut rooms = Vec::new();
        let mut mask = Mask::new(WIDTH as usize);
        let mut mouths = Mask::new(WIDTH as usize);
        for row in 0..rows {
            for col in 0..cols {
                let h = n.hash(col as i32, row as i32);
                let x = (col as i32 * p.cave_spacing[0] + p.cave_spacing[0] / 2 + (h % 161) as i32
                    - 80)
                    .clamp(64, WIDTH - 64);
                let follow = (1.0 - row as f64 / 3.0).max(0.0);
                let y = (datum
                    + (surface[x as usize] as f64 - datum) * follow
                    + 110.0
                    + row as f64 * p.cave_spacing[1] as f64
                    + ((h >> 8) % 71) as f64
                    - 35.0)
                    .max(surface[x as usize] as f64 + 65.0)
                    .min((HEIGHT - 100) as f64);
                let point = [x as f64, y];
                rooms.push(point);
                let r = if h % 4 == 0 {
                    [110.0, 65.0 + ((h >> 16) % 21) as f64]
                } else if h % 4 == 1 {
                    [50.0, 23.0]
                } else {
                    [65.0 + (h % 51) as f64, 30.0 + ((h >> 16) % 27) as f64]
                };
                mask.ellipse(point, r);
            }
        }
        let mut edges = Vec::new();
        for row in 0..rows {
            for col in 0..cols {
                let id = row * cols + col;
                if col + 1 < cols {
                    edges.push((id, id + 1, n.hash(id as i32, 601)));
                }
                if row + 1 < rows {
                    // Most level changes are walkable ramps, with occasional shafts.
                    let next = if col + 1 < cols {
                        id + cols + 1
                    } else {
                        id + cols - 1
                    };
                    edges.push((id, next, n.hash(id as i32, 607)));
                    if n.hash(id as i32, 611).is_multiple_of(5) {
                        edges.push((id, id + cols, n.hash(id as i32, 613)));
                    }
                }
            }
        }
        let mut selected = vec![false; edges.len()];
        for i in spanning_tree(rooms.len(), &edges) {
            selected[i] = true;
        }
        let mut links = Vec::new();
        for (i, &(a, b, hash)) in edges.iter().enumerate() {
            if !selected[i] && hash % 100 >= p.loop_percent {
                continue;
            }
            links.push([a, b]);
            let start = rooms[a];
            let end = rooms[b];
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let len = dx.hypot(dy);
            let steps = (len / 64.0).ceil() as i32;
            let radius = (p.corridor_radius[0]
                + (hash % (p.corridor_radius[1] - p.corridor_radius[0] + 1) as u32) as i32)
                as f64;
            let mut prev = start;
            for j in 1..=steps {
                let t = j as f64 / steps as f64;
                let bend =
                    n.sample(t * 3.0 + i as f64, 19.0) * 18.0 * (std::f64::consts::PI * t).sin();
                let next = [
                    start[0] + dx * t - dy / len * bend,
                    start[1] + dy * t + dx / len * bend,
                ];
                mask.stroke(prev, next, radius);
                prev = next;
            }
        }
        let nearest = |point: [f64; 2]| {
            rooms
                .iter()
                .min_by(|a, b| {
                    ((a[0] - point[0]).hypot(a[1] - point[1]))
                        .total_cmp(&((b[0] - point[0]).hypot(b[1] - point[1])))
                })
                .copied()
                .unwrap()
        };
        for (index, &x) in holes.iter().enumerate() {
            let s = surface[x as usize] as f64;
            let mouth = [x as f64, s - 12.0];
            let bottom = [x as f64 + 35.0, s + 110.0];
            let wide = index == 1 || (index > 1 && n.hash(x, 803).is_multiple_of(2));
            mask.stroke(mouth, bottom, if wide { 29.0 } else { 16.0 });
            mouths.stroke(mouth, bottom, if wide { 29.0 } else { 16.0 });
            mask.stroke(bottom, nearest(bottom), 18.0);
            if wide {
                mask.ellipse([x as f64, s + 28.0], [43.0, 56.0]);
                mouths.ellipse([x as f64, s + 28.0], [43.0, 56.0]);
            }
        }
        for (i, &x) in p.side_entrances.iter().enumerate() {
            let direction = if i == 0 { 1.0 } else { -1.0 };
            let mouth = [x as f64, surface[x as usize] as f64 - 12.0];
            let end = [
                x as f64 + direction * p.entrance_run as f64,
                mouth[1] + 18.0,
            ];
            mask.stroke([mouth[0] - direction * 35.0, mouth[1]], end, 21.0);
            mouths.stroke([mouth[0] - direction * 35.0, mouth[1]], end, 21.0);
            mask.stroke(end, nearest(end), 19.0);
        }
        for b in &hydro.basins {
            let center = [b.center[0] as f64, (b.waterline - 18) as f64];
            for side in [-1.0, 1.0] {
                let edge = [center[0] + side * (b.radius[0] as f64 + 32.0), center[1]];
                mask.stroke(center, edge, 12.0);
                mask.stroke(edge, nearest(edge), 17.0);
            }
        }
        mask.finish(3, |x, y| {
            ((n.sample(x as f64 * 0.19, y as f64 * 0.003) * 2.0
                + n.sample(x as f64 * 0.057, 71.0) * 2.3)
                .round() as i32)
                .clamp(-3, 4)
        });
        mouths.finish(0, |_, _| 0);
        Self {
            mask,
            mouths,
            rooms,
            links,
        }
    }
}
