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
    #[serde(default = "joint_width_default")]
    pub joint_width: f32,
}
fn joint_width_default() -> f32 {
    1.0
}
impl Profile {
    pub fn valid(self) -> bool {
        (1..=2).contains(&self.scale)
            && (8..=48).contains(&self.edge_width)
            && self.joint_width.is_finite()
            && (0.5..=2.5).contains(&self.joint_width)
            && self.joint_strength.is_finite()
            && (0.1..=1.0).contains(&self.joint_strength)
    }
}
pub fn color(p: [i32; 2], seed: u32, scale: u8, base: [u8; 3]) -> u32 {
    color_with_width(p, seed, scale, 1.0, base)
}
pub fn color_with_width(p: [i32; 2], seed: u32, scale: u8, width: f32, base: [u8; 3]) -> u32 {
    let c = blocks::sample(p, seed, scale);
    let scale = i32::from(scale);
    let jitter = blocks::hash(p, seed ^ 317);
    let q_y = (p[1] * 256 + 128 + ((jitter >> 8) & 127) as i32 - 64).div_euclid(scale);
    let center_y = c.bounds[1] / scale + 21;
    let local_y = (q_y as f32 / 256.0 - center_y as f32) / 14.0;
    let edge = c.edge / (scale as f32 * 18.0 * width);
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
        (u32::from(base[i]) * u32::from(gains[i]) / 256).clamp(1, 255)
    });
    (rgb[0] << 16) | (rgb[1] << 8) | rgb[2]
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
    let r = radius.max(1.0);
    for y in (point[1] - r).floor() as i32..=(point[1] + r).ceil() as i32 {
        for x in (point[0] - r).floor() as i32..=(point[0] + r).ceil() as i32 {
            let Some(mat) = world.get(x, y) else { continue };
            let m = catalog.material(mat);
            let Some(profile) = m.stone_structure else {
                continue;
            };
            let d = (x as f32 + 0.5 - point[0]).hypot(y as f32 + 0.5 - point[1]);
            if 1.0 - d / r < m.blast_resistance * profile.joint_strength {
                continue;
            }
            let cell = blocks::owner([x, y], seed, profile.scale);
            candidates
                .entry((mat, cell.key))
                .and_modify(|value: &mut (blocks::Cell, Profile, f32)| value.2 = value.2.min(d))
                .or_insert((cell, profile, d));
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
                if blocks::owner([x, y], seed, profile.scale).key != key {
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
                        raster.colors[i] =
                            color_with_width(p, seed, profile.scale, profile.joint_width, base);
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
