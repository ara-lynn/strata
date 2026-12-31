//! World-coordinate terrain; version 2 remains available for save migration.
use crate::noise::Noise;
pub const CHUNK: i32 = 128;
pub const AREA: usize = (CHUNK * CHUNK) as usize;
pub const WIDTH: i32 = 16384;
pub const HEIGHT: i32 = 5120;
pub const SKY: i32 = 1024;
pub const GENERATOR_VERSION: u32 = 7;

#[derive(Clone)]
pub struct Chunk {
    /// Conservative resident-cache hint; rebuilt from material bytes on load.
    pub may_have_lava: bool,
    pub cells: Vec<u8>,
    pub background: Vec<u8>,
    pub water: Vec<f32>,
    pub anchors: Vec<u8>,
    pub dirty: bool,
    pub modified: bool,
    /// CPU water is a checkpoint while this chunk is owned by the GPU.
    pub water_on_gpu: bool,
    pub collision_revision: [u64; 16],
}
struct Column {
    cycle_warp: f64,
    exposed_rock: bool,
    s: i32,
    beds: [f64; 3],
    layers: Vec<(f64, f64)>,
    ceilings: Vec<f64>,
}
#[derive(Clone)]
pub struct Terrain {
    pub seed: u32,
    n: Noise,
    d: Noise,
    version: u32,
    surface_profile: &'static crate::game_data::SurfaceDef,
    landscape_profile: &'static crate::landscape::Profile,
    surface_heights: std::sync::Arc<[i32]>,
    pub island: Option<std::sync::Arc<crate::island::Island>>,
    pub labyrinth: std::sync::Arc<crate::landscape::Network>,
    pub hydrology: std::sync::Arc<crate::water_bodies::Hydrology>,
}
impl Terrain {
    pub fn new(seed: u32) -> Self {
        Self::configured(
            seed,
            GENERATOR_VERSION,
            &crate::game_data::initial().world.surface,
        )
    }
    fn configured(
        seed: u32,
        version: u32,
        surface_profile: &'static crate::game_data::SurfaceDef,
    ) -> Self {
        let mut terrain = Self {
            seed,
            n: Noise(seed),
            d: Noise(seed ^ 0x51f15e),
            version,
            surface_profile,
            landscape_profile: &crate::game_data::initial().world.landscape,
            surface_heights: std::sync::Arc::from([]),
            hydrology: Default::default(),
            labyrinth: Default::default(),
            island: None,
        };
        if version >= 7 && crate::game_data::initial().world.island.enabled {
            let island =
                crate::island::Island::shared(seed, crate::game_data::initial().world.island);
            terrain.surface_heights = island.surface.clone();
            terrain.hydrology = std::sync::Arc::new(crate::water_bodies::Hydrology::surface_only(
                island.waterlines.clone(),
            ));
            terrain.island = Some(island);
            return terrain;
        }
        let mut heights: Vec<_> = (0..WIDTH).map(|x| terrain.calculate_surface(x)).collect();
        let landscape = crate::game_data::initial().world.landscape;
        if version >= 6 && landscape.enabled {
            // A shoulder terrace makes the mountain lake a perched basin.
            let center = landscape.mountain_lake_center;
            let r = landscape.mountain_lake_radius;
            let target = heights[center as usize];
            for x in center - r * 2..=center + r * 2 {
                let t = ((x - center).abs() as f64 / r as f64 - 1.0).clamp(0.0, 1.0);
                let blend = t * t * (3.0 - 2.0 * t);
                heights[x as usize] =
                    (target as f64 + (heights[x as usize] - target) as f64 * blend).floor() as i32;
            }
        }
        if version >= 5 {
            terrain.hydrology = std::sync::Arc::new(crate::water_bodies::Hydrology::build(
                seed,
                crate::game_data::initial().world.lakes,
                &mut heights,
                &if version >= 6 && landscape.enabled {
                    let mut exclude = landscape.holes.to_vec();
                    exclude.extend(
                        (landscape.mountain_center - landscape.mountain_half_width + 180
                            ..=landscape.mountain_center + landscape.mountain_half_width)
                            .step_by(180),
                    );
                    exclude.extend(
                        (landscape.swamp_region[0]..=landscape.swamp_region[1]).step_by(160),
                    );
                    for [center, width, _] in landscape.depressions {
                        if width > 0 {
                            exclude.extend((center - width..=center + width).step_by(180));
                        }
                    }
                    exclude
                } else {
                    Self::entrances().to_vec()
                },
            ));
        }
        if version >= 6 && landscape.enabled {
            let hydro = std::sync::Arc::make_mut(&mut terrain.hydrology);
            hydro.add_surface_basin(
                &mut heights,
                landscape.mountain_lake_center,
                landscape.mountain_lake_radius,
                landscape.mountain_lake_depth,
            );
            let n = Noise(seed ^ 0x7377616d);
            for x in (landscape.swamp_region[0] + 80..landscape.swamp_region[1] - 60)
                .step_by(landscape.swamp_spacing as usize)
            {
                hydro.add_surface_basin(
                    &mut heights,
                    x + (n.hash(x, 11) % 21) as i32 - 10,
                    40 + (n.hash(x, 13) % 25) as i32,
                    7 + (n.hash(x, 17) % 8) as i32,
                );
            }
            hydro.finish_surface(&mut heights);
            terrain.labyrinth = std::sync::Arc::new(crate::landscape::Network::build(
                seed,
                landscape,
                &heights,
                hydro,
                &landscape.holes,
            ));
        }
        terrain.surface_heights = heights.into();
        terrain
    }
    pub fn with_version(seed: u32, version: u32) -> Option<Self> {
        matches!(version, 2 | 3 | 4 | 5 | 6 | GENERATOR_VERSION).then(|| {
            Self::configured(
                seed,
                version,
                if version < 4 {
                    crate::game_data::legacy_surface()
                } else {
                    &crate::game_data::initial().world.surface
                },
            )
        })
    }
    pub fn generation_version(&self) -> u32 {
        self.version
    }
    pub fn forest_at(&self, x: i32) -> bool {
        if let Some(island) = &self.island {
            return (0..WIDTH).contains(&x)
                && island.waterlines[x as usize] < 0
                && self.surface(x) > 650
                && (self.surface(x + 4) - self.surface(x - 4)).abs() < 12
                && ((x - island.profile.gorge[0]).abs() < island.profile.gorge[1] / 2
                    || self.n.sample(x as f64 * 0.0009, 81.0) > -0.18);
        }
        (self.version >= 6 && self.landscape_profile.wetland(x))
            || self.n.sample(x as f64 * 0.0009, 81.0) > -0.12
    }
    pub fn surface(&self, x: i32) -> i32 {
        if let Some(island) = &self.island {
            return island.surface[x.clamp(0, WIDTH - 1) as usize];
        }
        if let Some(value) = self.surface_heights.get(x as usize) {
            *value
        } else {
            self.calculate_surface(x)
        }
    }
    fn calculate_surface(&self, x: i32) -> i32 {
        let x = x as f64;
        let p = self.surface_profile;
        let biome = self.n.sample(x * p.biome_scale, 81.0);
        let forest = || {
            p.base_height
                + SKY as f64
                + self.n.fbm(x * p.forest_fbm.scale, p.forest_fbm.y, 2) * p.forest_fbm.amplitude
                + self.n.sample(x * p.forest_detail.scale, p.forest_detail.y)
                    * p.forest_detail.amplitude
                + self.d.sample(x * p.forest_micro.scale, p.forest_micro.y)
                    * p.forest_micro.amplitude
        };
        let clearing = || {
            p.base_height
                + SKY as f64
                + self.n.sample(x * p.clearing.scale, p.clearing.y) * p.clearing.amplitude
        };
        let y = if self.version == 2 {
            if biome > -0.12 { forest() } else { clearing() }
        } else {
            // A hard biome switch moved every geological horizon at once.
            // Blend before quantisation, independent of chunk coordinates.
            let t = ((biome - p.blend_start) / p.blend_width).clamp(0.0, 1.0);
            if t == 0.0 {
                clearing()
            } else if t == 1.0 {
                forest()
            } else {
                let flat = clearing();
                flat + (forest() - flat) * t * t * (3.0 - 2.0 * t)
            }
        };
        (y + if self.version >= 6 {
            let t = ((biome - p.blend_start) / p.blend_width).clamp(0.0, 1.0);
            self.landscape_profile.relief(x as i32)
                + self
                    .landscape_profile
                    .rolling(self.seed, x as i32, t * t * (3.0 - 2.0 * t))
        } else {
            0.0
        })
        .floor() as i32
    }
    pub fn background_surface(&self, x: i32) -> i32 {
        self.island.as_ref().map_or_else(
            || self.surface(x),
            |i| i.back_surface[x.clamp(0, WIDTH - 1) as usize],
        )
    }
    pub fn surface_profile(&self) -> crate::game_data::SurfaceDef {
        *self.surface_profile
    }
    fn column(&self, x: i32) -> Column {
        let s = self.surface(x);
        let x = x as f64;
        let n = self.n;
        let beds = [
            s as f64 + 14.0 + n.sample(x * 0.004, 8.0) * 5.0,
            s as f64 + 58.0 + n.sample(x * 0.0025, 21.0) * 13.0,
            s as f64 + 86.0 + n.sample(x * 0.003, 35.0) * 8.0,
        ];
        let layers: Vec<_> = (0..=if self.version >= 6 && self.landscape_profile.enabled {
            -1
        } else {
            ((HEIGHT - s) as f64 / 192.0).ceil() as i32
        })
            .map(|l| {
                let l = l as f64;
                (
                    s as f64
                        + 64.0
                        + l * 192.0
                        + n.sample(x * 0.0035, l * 17.0 + 4.0) * 36.0
                        + n.sample(x * 0.012, l * 11.0 + 31.0) * 7.0,
                    17.0 + n.sample(x * 0.017, l * 13.0 + 9.0) * 3.0
                        + (n.sample(x * 0.006, l * 7.0 + 41.0) + 0.12)
                            .max(0.0)
                            .powi(2)
                            * 65.0,
                )
            })
            .collect();
        let ceilings = if self.version >= 4 {
            (0..layers.len())
                .map(|l| {
                    let l = l as f64;
                    // Global coordinates and precomputed per column, not per cell.
                    let chips = n.sample(x * 0.29 + 37.0, l * 13.0 + 71.0) * 1.8;
                    let ridges = n.sample(x * 0.085, l * 19.0 + 43.0) * 3.4;
                    let teeth = (n.sample(x * 0.041 + 11.0, l * 7.0 + 93.0) - 0.12).max(0.0) * 6.0;
                    (chips + ridges + teeth).clamp(-3.0, 6.0)
                })
                .collect()
        } else {
            Vec::new()
        };
        Column {
            cycle_warp: self.n.sample(x * 0.002, 57.0) * 18.0,
            exposed_rock: self.version >= 6
                && self.landscape_profile.enabled
                && self.landscape_profile.relief(x as i32).abs() > 160.0
                && (self.surface(x as i32 + 5) - self.surface(x as i32 - 5)).abs() > 4,
            s,
            beds,
            layers,
            ceilings,
        }
    }
    fn material(&self, _x: i32, y: i32, c: &Column) -> u8 {
        if y < c.s {
            return 0;
        }
        if c.exposed_rock && y < c.s + 100 {
            return 2;
        }
        let y = y as f64;
        if y < c.beds[0] {
            return 10;
        }
        if y < c.beds[1] {
            return 1;
        }
        if y < c.beds[2] {
            return 6;
        }
        let cycle = (y - c.s as f64 + c.cycle_warp) % 640.0;
        if cycle > 380.0 && cycle < 430.0 {
            1
        } else if (430.0..457.0).contains(&cycle) {
            6
        } else {
            2
        }
    }
    fn cave(&self, x: i32, y: i32, c: &Column) -> bool {
        if let Some(island) = &self.island {
            return island.cavity(x, y).is_some();
        }
        let depth = y - c.s;
        if depth < 22 || y >= HEIGHT - 24 {
            return false;
        }
        if self.version >= 6 && self.landscape_profile.enabled {
            return self.labyrinth.mask.contains(x, y);
        }
        let l = ((depth as f64 - 64.0) / 192.0 + 0.5).floor().max(0.0) as usize;
        let room = c.layers[l.min(c.layers.len() - 1)];
        let delta = y as f64 - room.0;
        let inside = if self.version >= 4 {
            delta > -room.1 + c.ceilings[l.min(c.ceilings.len() - 1)] && delta < room.1
        } else {
            delta.abs() < room.1
        };
        if inside {
            return true;
        }
        if depth >= 45 {
            let band = ((depth as f64 - 64.0) / 192.0).floor().max(0.0) as i32;
            let segment = x.div_euclid(512);
            for k in segment - 1..=segment + 1 {
                let sx = (k * 512 + 256) as f64 + (self.n.hash(k, band + 9) % 177) as f64 - 88.0
                    + self.n.sample(y as f64 * 0.018, (k * 13 + band * 29) as f64) * 19.0;
                if (x as f64 - sx).abs() < 13.0 + self.n.sample(y as f64 * 0.06, k as f64) * 2.0 {
                    return true;
                }
            }
        }
        false
    }
    fn entrances() -> [i32; 5] {
        [
            560,
            (WIDTH as f64 * 0.18).floor() as i32,
            (WIDTH as f64 * 0.4).floor() as i32,
            (WIDTH as f64 * 0.64).floor() as i32,
            (WIDTH as f64 * 0.86).floor() as i32,
        ]
    }
    fn entrance(&self, x: i32, y: i32, s: i32) -> bool {
        if self.island.is_some() {
            return false;
        }
        if self.version >= 6 && self.landscape_profile.enabled {
            return self.labyrinth.mouths.contains(x, y);
        }
        for centre in Self::entrances() {
            if (x - centre).abs() > 60 || y < s - 6 || y > s + 110 {
                continue;
            }
            let t = ((y - s) as f64 / 80.0).clamp(0.0, 1.0);
            let cx =
                centre as f64 + t * 28.0 + self.n.sample(y as f64 * 0.035, centre as f64) * 5.0;
            if (x as f64 - cx).abs() < 14.0 {
                return true;
            }
        }
        false
    }
    pub fn generate(&self, cx: i32, cy: i32) -> Chunk {
        self.generate_at(cx * CHUNK, cy * CHUNK)
    }
    fn generate_at(&self, ox: i32, oy: i32) -> Chunk {
        if let Some(island) = &self.island {
            return island.generate(ox, oy);
        }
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
        let columns: Vec<_> = (0..CHUNK).map(|x| self.column(ox + x)).collect();
        if oy + CHUNK
            <= columns
                .iter()
                .enumerate()
                .map(|(x, c)| self.hydrology.surface_line(ox + x as i32).unwrap_or(c.s))
                .min()
                .unwrap()
        {
            return out;
        }
        use crate::water_bodies::Cell as Hydro;
        let candidates = self.hydrology.candidates(ox, oy);
        let basin_columns: Vec<_> = (0..CHUNK)
            .flat_map(|x| {
                candidates
                    .iter()
                    .map(move |&id| self.hydrology.basins[id].column(ox + x, self.n))
            })
            .collect();
        let mut hydro = if candidates.is_empty() {
            Vec::new()
        } else {
            vec![Hydro::None; (CHUNK * (CHUNK + 10)) as usize]
        };
        let mut caves = vec![false; (CHUNK * (CHUNK + 10)) as usize];
        for y in 0..CHUNK + 10 {
            for x in 0..CHUNK {
                if ox + x >= WIDTH || oy + y >= HEIGHT {
                    continue;
                }
                let c = &columns[x as usize];
                let state = basin_columns
                    [x as usize * candidates.len()..(x as usize + 1) * candidates.len()]
                    .iter()
                    .flatten()
                    .map(|b| b.cell(oy + y))
                    .find(|v| *v != Hydro::None)
                    .unwrap_or(Hydro::None);
                if !hydro.is_empty() {
                    hydro[(y * CHUNK + x) as usize] = state;
                }
                caves[(y * CHUNK + x) as usize] = match state {
                    Hydro::Stone => false,
                    Hydro::Air | Hydro::Water | Hydro::Lava => true,
                    Hydro::None => {
                        self.cave(ox + x, oy + y, c) || self.entrance(ox + x, oy + y, c.s)
                    }
                };
            }
        }
        let legacy_water = self.version < 5 || !crate::game_data::initial().world.lakes.enabled;
        for x in 0..CHUNK {
            let gx = ox + x;
            let c = &columns[x as usize];
            let scree_y = if self.version == 2 {
                oy.div_euclid(CHUNK) as f64
            } else {
                c.s as f64 / CHUNK as f64
            };
            let scree = (1.0
                + ((self.n.sample(gx as f64 * 0.026 + 71.0, scree_y * 0.31) + 0.25) * 2.2).floor())
            .clamp(0.0, 3.0) as usize;
            for y in 0..CHUNK {
                let gy = oy + y;
                let i = (y * CHUNK + x) as usize;
                if gx >= WIDTH || gy >= HEIGHT {
                    continue;
                }
                let mut mat = self.material(gx, gy, c);
                out.background[i] = mat;
                if mat != 0 && caves[i] {
                    mat = 0;
                    for d in 1..=scree {
                        if !caves[i + d * CHUNK as usize] {
                            mat = 4;
                            break;
                        }
                    }
                    if mat == 0 {
                        let layer =
                            (((gy - c.s - 64) as f64 / 192.0) + 0.5).floor().max(0.0) as i32;
                        let waterline = 156 + SKY + 64 + layer * 192 + 14;
                        if legacy_water
                            && gy > waterline
                            && self
                                .n
                                .sample(gx.div_euclid(512) as f64 * 0.71, (layer * 5 + 27) as f64)
                                > 0.1
                        {
                            out.water[i] = 1.0
                        }
                    }
                } else if mat != 0 && gy > c.s + 20 {
                    for d in 1..=8 {
                        if caves[i + d * CHUNK as usize] {
                            mat = 2;
                            out.background[i] = 2;
                            break;
                        }
                    }
                }
                match hydro.get(i).copied().unwrap_or(Hydro::None) {
                    Hydro::Stone => {
                        let above = basin_columns
                            [x as usize * candidates.len()..(x as usize + 1) * candidates.len()]
                            .iter()
                            .flatten()
                            .map(|b| b.cell(gy - 1))
                            .find(|c| *c != Hydro::None);
                        mat = if above == Some(Hydro::Water)
                            && self.n.hash(gx, gy).is_multiple_of(5)
                        {
                            12
                        } else {
                            2
                        };
                        out.background[i] = 2;
                        out.water[i] = 0.0;
                    }
                    Hydro::Air => {
                        mat = 0;
                        out.water[i] = 0.0;
                    }
                    Hydro::Water => {
                        mat = 0;
                        out.water[i] = 1.0;
                    }
                    Hydro::Lava => {
                        mat = crate::reactive_liquids::LAVA;
                        out.water[i] = 0.0;
                        out.may_have_lava = true;
                    }
                    Hydro::None => {}
                }
                if mat == 0
                    && self
                        .hydrology
                        .surface_line(gx)
                        .is_some_and(|level| gy >= level && gy < c.s)
                {
                    out.water[i] = 1.0;
                }
                if gy == c.s
                    && mat == 10
                    && self.n.fbm(gx as f64 * 0.025, 7.0, 3) > -0.12
                    && !self.n.hash(gx, gy).is_multiple_of(19)
                {
                    mat = 12
                }
                out.cells[i] = mat;
                if mat != 0
                    && ![3, 4, 12, crate::reactive_liquids::LAVA].contains(&mat)
                    && gx % 48 == 24
                    && gy % 48 == 24
                {
                    out.anchors[i] = mat
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ceiling_relief_changes_roofs_without_raising_cave_floors() {
        let terrain = Terrain::with_version(137, 4).unwrap();
        let old = Terrain::with_version(137, 3).unwrap();
        let mut changed = 0;
        for x in (160..800).step_by(3) {
            let c = terrain.column(x);
            let before = old.column(x);
            for (level, &(center, half)) in c.layers.iter().take(8).enumerate() {
                let roof = (center - half).floor() as i32;
                for y in roof - 4..=roof + 7 {
                    changed += usize::from(terrain.cave(x, y, &c) != old.cave(x, y, &before));
                }
                let floor = (center + half).floor() as i32;
                for y in floor - 2..=floor + 2 {
                    assert_eq!(
                        terrain.cave(x, y, &c),
                        old.cave(x, y, &before),
                        "floor changed at {x},{y}, level {level}"
                    );
                }
            }
            assert_eq!(c.s, before.s);
        }
        assert!(
            changed > 500,
            "roof relief must change the actual cave silhouette"
        );
    }
    #[test]
    fn generation_does_not_depend_on_where_the_chunk_is_cut() {
        for seed in [137, 4, 42] {
            let terrain = Terrain::with_version(seed, 6).unwrap();
            let first = terrain.hydrology.basins.first().unwrap();
            let lava = terrain.hydrology.basins.iter().find(|b| b.lava).unwrap();
            for (ox, oy) in [
                (255, 1151),
                (307, 1271),
                (8187, 1519),
                (first.center[0] - 90, first.center[1] - 60),
                (lava.center[0] - 91, lava.center[1] - 61),
            ] {
                let shifted = terrain.generate_at(ox, oy);
                let mut chunks = std::collections::HashMap::new();
                for cy in oy / CHUNK..=(oy + CHUNK - 1) / CHUNK {
                    for cx in ox / CHUNK..=(ox + CHUNK - 1) / CHUNK {
                        chunks.insert((cx, cy), terrain.generate(cx, cy));
                    }
                }
                for y in 0..CHUNK {
                    for x in 0..CHUNK {
                        let (gx, gy) = (ox + x, oy + y);
                        let c = &chunks[&(gx / CHUNK, gy / CHUNK)];
                        let i = (y * CHUNK + x) as usize;
                        let j = ((gy % CHUNK) * CHUNK + gx % CHUNK) as usize;
                        assert_eq!(
                            (
                                shifted.cells[i],
                                shifted.background[i],
                                shifted.water[i],
                                shifted.anchors[i]
                            ),
                            (c.cells[j], c.background[j], c.water[j], c.anchors[j]),
                            "seed {seed}, world {gx},{gy}: chunk-dependent generation"
                        );
                    }
                }
            }
        }
    }
}
