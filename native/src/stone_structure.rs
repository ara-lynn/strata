//! STRATA adapter: material-owned block appearance and bounded impact plans.
use crate::{
    engine::block_partition as blocks,
    fracture::{Raster, Voxel},
    world::World,
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub scale: u8,
    pub edge_width: u8,
    pub joint_strength: f32,
    #[serde(default = "one")]
    pub joint_width: f32,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    #[serde(default = "enabled_default")]
    pub fracture_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "one")]
    pub width: f32,
    #[serde(default = "one")]
    pub height: f32,
    #[serde(default)]
    pub rounding: f32,
    #[serde(default = "one")]
    pub vein_contrast: f32,
    #[serde(default = "one")]
    pub vein_depth: f32,
    #[serde(default)]
    pub seed: u32,
}
fn one() -> f32 {
    1.0
}
fn enabled_default() -> bool {
    true
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            scale: 1,
            edge_width: 28,
            joint_strength: 0.7,
            joint_width: 1.0,
            enabled: true,
            fracture_enabled: true,
            size: None,
            rotation: 0.0,
            width: 1.0,
            height: 1.0,
            rounding: 0.0,
            vein_contrast: 1.0,
            vein_depth: 1.0,
            seed: 0,
        }
    }
}
impl Profile {
    pub fn size(self) -> f32 {
        self.size.unwrap_or(f32::from(self.scale))
    }
    pub fn valid(self) -> bool {
        (1..=2).contains(&self.scale)
            && (8..=48).contains(&self.edge_width)
            && self.size().is_finite()
            && (0.1..=2.0).contains(&self.size())
            && self.width.is_finite()
            && (0.1..=4.0).contains(&self.width)
            && self.height.is_finite()
            && (0.1..=4.0).contains(&self.height)
            && self.size() * self.width <= 2.001
            && self.size() * self.height <= 2.001
            && self.rotation.is_finite()
            && (-180.0..=180.0).contains(&self.rotation)
            && self.rounding.is_finite()
            && (0.0..=1.0).contains(&self.rounding)
            && self.vein_contrast.is_finite()
            && (0.0..=1.0).contains(&self.vein_contrast)
            && self.vein_depth.is_finite()
            && (0.0..=2.0).contains(&self.vein_depth)
            && self.seed <= 65535
            && self.joint_width.is_finite()
            && (0.25..=4.0).contains(&self.joint_width)
            && self.joint_strength.is_finite()
            && (0.1..=1.0).contains(&self.joint_strength)
    }
    pub fn compile(self) -> Compiled {
        let transform = blocks::Transform::stretched(
            self.size() * self.width,
            self.size() * self.height,
            self.rotation,
        );
        Compiled {
            profile: self,
            transform,
            unit: transform.unit(),
            contrast: (self.vein_contrast * 256.0).round() as u32,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Compiled {
    pub profile: Profile,
    pub transform: blocks::Transform,
    pub unit: f32,
    pub contrast: u32,
}
impl Compiled {
    pub fn sample(self, p: [i32; 2], seed: u32, edge: bool) -> blocks::Cell {
        blocks::transformed(p, seed ^ self.profile.seed, self.transform, edge)
    }
    pub fn color(self, p: [i32; 2], seed: u32, base: [u8; 3]) -> u32 {
        let c = blocks::transformed_surface(p, seed ^ self.profile.seed, self.transform);
        self.color_from_cell(p, seed, base, c)
    }
    pub fn surface(self, p: [i32; 2], seed: u32, base: [u8; 3]) -> (u32, f32) {
        let c = blocks::transformed_surface(p, seed ^ self.profile.seed, self.transform);
        let edge = blocks::rounded_edge(c.edge, c.corner, self.profile.rounding * 8.0 * self.unit);
        let slope = [
            ((c.hash >> 10) & 7) as f32 - 3.0,
            ((c.hash >> 16) & 7) as f32 - 3.0,
        ];
        let [x, y] = c.local;
        let face = (0.94 - (x * x + y * y) * 0.0008 + (x * slope[0] + y * slope[1]) * 0.003)
            .clamp(0.65, 1.0);
        let t = ((edge - 0.2 * self.profile.joint_width * self.unit)
            / (2.0 * self.profile.joint_width * self.unit))
            .clamp(0.0, 1.0);
        let bevel = t * t * (3.0 - 2.0 * t) * face;
        (
            self.color_from_cell(p, seed, base, c),
            (1.0 + (bevel - 1.0) * self.profile.vein_depth).clamp(0.0, 1.0),
        )
    }
    fn color_from_cell(self, p: [i32; 2], seed: u32, base: [u8; 3], c: blocks::Cell) -> u32 {
        let edge = blocks::rounded_edge(c.edge, c.corner, self.profile.rounding * 8.0 * self.unit)
            / (self.unit * 18.0 * self.profile.joint_width);
        let local_y = c.local[1] / 14.0;
        let seed = seed ^ self.profile.seed;
        let mut tone = if blocks::hash(p, seed ^ c.hash) & 1023 > 880 {
            2
        } else {
            3
        };
        if edge < 0.14 && local_y > -0.05 {
            tone = 2;
        }
        if edge < 0.09 && local_y > 0.05 {
            tone = 1;
        }
        if (0.04..0.095).contains(&edge) && local_y < -0.12 {
            tone = 4;
        }
        if edge < 0.045 {
            tone = 0;
        }
        let gains = crate::game_data::initial().appearance.stone_tones[tone];
        let rgb = std::array::from_fn::<_, 3, _>(|i| {
            let shaded = (u32::from(base[i]) * u32::from(gains[i]) / 256).clamp(1, 255);
            ((shaded * self.contrast + u32::from(base[i]) * (256 - self.contrast) + 128) / 256)
                .clamp(1, 255)
        });
        (rgb[0] << 16) | (rgb[1] << 8) | rgb[2]
    }
}
pub fn color(p: [i32; 2], seed: u32, scale: u8, base: [u8; 3]) -> u32 {
    color_with_width(p, seed, scale, 1.0, base)
}
pub fn color_with_width(p: [i32; 2], seed: u32, scale: u8, width: f32, base: [u8; 3]) -> u32 {
    Profile {
        scale,
        joint_width: width,
        ..Default::default()
    }
    .compile()
    .color(p, seed, base)
}
/// Each output is one connected part of a stable cell, clipped to actual matter.
/// No world mutation, body allocation or unbounded connected-component search.
pub fn impact(
    world: &World,
    point: [f32; 2],
    radius: f32,
    pick: bool,
    limit: usize,
) -> Vec<Raster> {
    let radius = radius.clamp(0.0, 64.0);
    if radius < 5.0 && !pick {
        return Vec::new();
    }
    let catalog = crate::catalog::get();
    let mut candidates = std::collections::BTreeMap::new();
    let seed = world.terrain.seed;
    // Only opt-in non-Voronoi chip colours need terrain-edge queries. Memoize per chip,
    // use eight bounded rays; never read the GPU or scan a patch per render frame.
    let edge_cache =
        std::cell::RefCell::new(std::collections::BTreeMap::<([i32; 2], u8), f32>::new());
    let r = radius.max(1.0);
    // Fine textures can have one cell per world pixel. Keep both allocation
    // and selection work bounded, without preferring the top edge of a blast.
    'search: for ring in 0..=r.ceil() as i32 + 1 {
        for offset in crate::engine::grid_ring::offsets(ring) {
            let x = point[0].floor() as i32 + offset[0];
            let y = point[1].floor() as i32 + offset[1];
            let Some(mat) = world.get(x, y) else { continue };
            let m = catalog.material(mat);
            let Some(pattern) = catalog.stone_pattern(mat) else {
                continue;
            };
            let profile = pattern.profile;
            if !profile.fracture_enabled {
                continue;
            }
            let d = (x as f32 + 0.5 - point[0]).hypot(y as f32 + 0.5 - point[1]);
            if 1.0 - d / r < m.blast_resistance * profile.joint_strength {
                continue;
            }
            let key = blocks::transformed_key([x, y], seed ^ profile.seed, pattern.transform);
            candidates
                .entry((mat, key))
                .and_modify(|value: &mut (blocks::Cell, Profile, f32)| value.2 = value.2.min(d))
                .or_insert_with(|| (pattern.sample([x, y], seed, false), profile, d));
            if candidates.len() >= 256 {
                break 'search;
            }
        }
    }
    let mut candidates: Vec<_> = candidates.into_iter().collect();
    candidates.sort_by(|a, b| a.1.2.total_cmp(&b.1.2).then(a.0.cmp(&b.0)));
    let mut budget = 24000usize;
    let mut out = Vec::new();
    let mut energy = std::f32::consts::PI * r * r * 0.85;
    for ((mat, key), (cell, profile, _)) in candidates {
        if out.len() >= limit {
            break;
        }
        let pattern = catalog.stone_pattern(mat).expect("candidate pattern");
        let b = cell.bounds;
        let area = ((b[2] - b[0]) * (b[3] - b[1])) as usize;
        if area > budget {
            break;
        }
        budget -= area;
        let mut voxels = Vec::new();
        let mut unknown = false;
        for y in b[1]..b[3] {
            for x in b[0]..b[2] {
                if blocks::transformed_key([x, y], seed ^ profile.seed, pattern.transform) != key {
                    continue;
                }
                match world.get(x, y) {
                    None => unknown = true,
                    Some(m) if m == mat => voxels.push(Voxel { x, y, mat }),
                    _ => {}
                }
            }
        }
        if unknown {
            continue;
        }
        for group in crate::fracture::components(voxels) {
            let remaining = (1.0 - catalog.material(mat).blast_resistance).max(0.05);
            let cost = group.len() as f32 / (remaining * remaining);
            if !pick && cost > energy {
                continue;
            }
            if group.is_empty() || out.len() >= limit {
                continue;
            }
            let Some(mut raster) = Raster::from_full_voxels(&group) else {
                continue;
            };
            raster.colors = vec![0; raster.cells.len()];
            let base = catalog.definition(mat).color;
            for (i, &m) in raster.cells.iter().enumerate() {
                if m != 0 {
                    let p = [
                        raster.origin[0] + (i % raster.width) as i32,
                        raster.origin[1] + (i / raster.width) as i32,
                    ];
                    raster.colors[i] = world
                        .colors
                        .get(&World::location(p[0], p[1]).0)
                        .map_or(0, |c| c[World::location(p[0], p[1]).1]);
                    if raster.colors[i] == 0 {
                        let definition = catalog.definition(mat);
                        raster.colors[i] = if profile.enabled {
                            pattern.color(p, seed, base)
                        } else if definition.cut_texture.active() {
                            let texture = definition.cut_texture;
                            texture
                                .surface(
                                    p,
                                    seed ^ u32::from(mat) * 31,
                                    base,
                                    |center| {
                                        if let Some(d) = edge_cache.borrow().get(&(center, mat)) {
                                            return *d;
                                        }
                                        let mut best = texture.edge_width;
                                        for direction in [
                                            [1, 0],
                                            [-1, 0],
                                            [0, 1],
                                            [0, -1],
                                            [1, 1],
                                            [-1, 1],
                                            [1, -1],
                                            [-1, -1],
                                        ] {
                                            for d in 1..=texture.edge_width.ceil() as i32 {
                                                let delta = [direction[0] * d, direction[1] * d];
                                                let distance =
                                                    (delta[0] as f32).hypot(delta[1] as f32);
                                                if distance >= best {
                                                    break;
                                                }
                                                if world
                                                    .get(center[0] + delta[0], center[1] + delta[1])
                                                    == Some(0)
                                                {
                                                    best = distance;
                                                    break;
                                                }
                                            }
                                        }
                                        edge_cache.borrow_mut().insert((center, mat), best);
                                        best
                                    },
                                    |q| world.get(q[0], q[1]) == Some(mat),
                                )
                                .0
                        } else {
                            let c = base.map(|v| (f32::from(v) * 0.92).round().max(1.0) as u32);
                            (c[0] << 16) | (c[1] << 8) | c[2]
                        };
                    }
                }
            }
            if !pick {
                energy -= cost;
            }
            out.push(raster);
        }
    }
    out
}
