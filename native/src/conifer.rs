//! Spruce whorls: tapered leaders, drooping boughs and fine needle sprays.
use crate::{
    fracture::{Raster, Voxel},
    noise::Noise,
    vegetation::stroke,
};
use std::collections::{HashMap, HashSet};
pub fn needles() -> &'static [u32; 8] {
    &crate::game_data::initial().appearance.foliage.needles
}
struct Crown {
    pixels: HashMap<(i32, i32), u8>,
    shade: HashMap<(i32, i32), f32>,
    noise: Noise,
    floor: i32,
}
impl Crown {
    fn frond(&mut self, b: Bough, front: bool) {
        let Bough {
            a,
            side,
            reach,
            drop,
            fullness,
            salt,
        } = b;
        let length = 3.0 + fullness * 15.0;
        let xmin = (a[0].min(a[0] + side * reach) - 2.0).floor() as i32;
        let xmax = (a[0].max(a[0] + side * reach) + 2.0).ceil() as i32;
        for x in xmin..=xmax {
            let t = ((x as f32 + 0.5 - a[0]) * side / reach).clamp(-1.0, 2.0);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            // Weight bends the outer half progressively down, rather than
            // arranging the foliage on horizontal shelves.
            let crest = a[1]
                + drop * (0.22 * t + 0.78 * t * t)
                + self.noise.sample(t as f64 * 7.0, salt as f64 * 0.17) as f32 * 1.1
                - 2.4;
            let lobe = (std::f32::consts::PI * t).sin().max(0.0).powf(0.55);
            let body = length * (0.4 + 0.6 * lobe) * (1.0 - t).powf(0.3);
            let fringe = (self.noise.hash(x.div_euclid(2) + salt, 43) % 13) as f32
                * (0.3 + 0.7 * fullness)
                * (1.0 - t).sqrt();
            let bottom = crest + body + fringe;
            for y in (crest - 1.0).floor() as i32..=bottom.ceil() as i32 {
                if y >= self.floor {
                    continue;
                }
                let depth = (y as f32 + 0.5 - crest) / (body + fringe + 0.001);
                if !(0.0..=1.0).contains(&depth) {
                    continue;
                }
                let old = self.pixels.get(&(x, y)).copied().unwrap_or(0);
                self.pixels
                    .insert((x, y), if matches!(old, 8 | 15) { 15 } else { 14 });
                // Broad lit shoulders and deep shadow under each hanging lap.
                let top = 0.16 + 0.62 * (1.0 - depth).powf(0.85);
                let folds = self.noise.fbm(x as f64 * 0.065, y as f64 * 0.08, 2) as f32 * 0.25;
                let side_light = if side < 0.0 { 0.05 } else { -0.05 };
                let shade = top + folds + side_light + if front { 0.02 } else { -0.16 };
                self.shade.insert((x, y), shade.clamp(0.0, 1.0));
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Bough {
    a: [f32; 2],
    side: f32,
    reach: f32,
    drop: f32,
    fullness: f32,
    salt: i32,
}
pub fn spruce_raster(cx: i32, floor: i32, height: i32, seed: u32) -> Raster {
    let n = Noise(seed ^ 0x5f12);
    let top = floor - height;
    let mut crown = Crown {
        pixels: HashMap::new(),
        shade: HashMap::new(),
        noise: n,
        floor,
    };
    let mut segments = Vec::new();
    let old_growth = height >= 340;
    let base_radius = (height as f32 * 0.008 + 1.25).clamp(1.8, 5.1);
    let centre = |y: i32| cx as f32 + n.fbm((floor - y) as f64 * 0.012, 8.0, 2) as f32 * 2.0;
    for y in top..floor {
        let t = ((floor - y) as f32 / height as f32).clamp(0.0, 1.0);
        let r = (base_radius * (1.0 - t).powf(0.85) + 0.4).max(0.9);
        let a = [centre(y), y as f32];
        let b = [
            centre((y + 1).min(floor - 1)),
            (y + 1).min(floor - 1) as f32,
        ];
        stroke(&mut crown.pixels, a, b, r, r, floor);
        if (floor - y) % 6 == 0 {
            segments.push([
                a[0],
                a[1],
                centre((y + 6).min(floor - 1)),
                (y + 6).min(floor - 1) as f32,
                r,
            ]);
        }
    }
    let trunk: HashSet<_> = crown.pixels.keys().copied().collect();
    let crown_depth = height as f32
        * if old_growth {
            0.63
        } else if height < 130 {
            0.91
        } else {
            0.56 + (n.hash(21, 3) % 25) as f32 * 0.01
        };
    let spread = (height as f32 * 0.21).clamp(18.0, 76.0);
    let spacing = (height as f32 * 0.072).clamp(10.0, 25.0);
    let mut level = 4.0;
    let mut tier = 0;
    let mut boughs = Vec::new();
    while level < crown_depth {
        let u = level / crown_depth;
        let profile = if old_growth {
            (std::f32::consts::PI * u.powf(0.74))
                .sin()
                .max(0.0)
                .powf(0.55)
        } else {
            u.powf(0.72)
        };
        let fullness = 0.27 + u * 0.73;
        for side in [-1.0, 1.0] {
            let salt = tier * 71 + if side < 0.0 { 0 } else { 29 };
            let jitter = 0.63 + (n.hash(salt, 3) % 52) as f32 * 0.01;
            let reach = (3.0 + spread * profile) * jitter;
            let y = top as f32 + level + (n.hash(salt, 5) % 9) as f32 - 4.0
                + if side > 0.0 { spacing * 0.27 } else { 0.0 };
            let a = [centre(y as i32), y];
            let drop = reach * (0.32 + (n.hash(salt, 7) % 17) as f32 * 0.01) + 1.5;
            let b = [a[0] + side * reach, a[1] + drop];
            let mut path = crate::branches::lightning(n, a, b, salt + 300);
            let last = path.len() - 1;
            for (i, p) in path.iter_mut().enumerate() {
                let t = i as f32 / last as f32;
                let straight = [
                    a[0] + side * reach * t,
                    a[1] + drop * (0.22 * t + 0.78 * t * t),
                ];
                p[0] = straight[0] + (p[0] - (a[0] + side * reach * t)) * 0.2;
                p[1] = straight[1] + (p[1] - (a[1] + drop * t)) * 0.2;
            }
            for (i, pair) in path.windows(2).enumerate() {
                let t = i as f32 / last as f32;
                let r = (1.35 + u * 0.65 - t).max(0.9);
                stroke(&mut crown.pixels, pair[0], pair[1], r, r, floor);
                segments.push([pair[0][0], pair[0][1], pair[1][0], pair[1][1], r]);
                // Long pendent twigs make lower boughs bushier, and give their
                // needle fringes an actual branch skeleton when they move.
                if i % 4 == 2 {
                    let len = (3.0 + u * 11.0) * (0.65 + t * 0.35);
                    let end = [pair[0][0] + side * len * 0.2, pair[0][1] + len];
                    stroke(&mut crown.pixels, pair[0], end, 1.0, 0.9, floor);
                    segments.push([pair[0][0], pair[0][1], end[0], end[1], 1.0]);
                }
            }
            boughs.push(Bough {
                a,
                side,
                reach,
                drop,
                fullness,
                salt,
            });
        }
        level += spacing * (0.6 + 0.55 * u) * (0.72 + (n.hash(tier, 17) % 55) as f32 * 0.01);
        tier += 1;
    }
    // Older, taller trees retain small remnants below the live crown.
    if old_growth {
        for k in 0..3 {
            let y =
                top as f32 + crown_depth + (height as f32 - crown_depth) * (0.2 + k as f32 * 0.27);
            let side = if n.hash(k, 901).is_multiple_of(2) {
                -1.0
            } else {
                1.0
            };
            let a = [centre(y as i32), y];
            let reach = 4.0 + (n.hash(k, 903) % 7) as f32;
            let b = [a[0] + side * reach, a[1] + reach * 0.6];
            stroke(&mut crown.pixels, a, b, 1.0, 0.9, floor);
            segments.push([a[0], a[1], b[0], b[1], 1.0]);
            boughs.push(Bough {
                a,
                side,
                reach,
                drop: reach * 0.6,
                fullness: 0.22,
                salt: 900 + k,
            });
        }
    }
    // Paint lower/rear laps first: upper shoulders overlap their dark undersides.
    for b in boughs.iter().rev() {
        crown.frond(
            Bough {
                a: [b.a[0], b.a[1] + 3.0],
                reach: b.reach * 0.84,
                drop: b.drop * 1.07,
                salt: b.salt + 30,
                ..*b
            },
            false,
        );
        crown.frond(*b, true);
        if b.side < 0.0 {
            for side in [-1.0, 1.0] {
                crown.frond(
                    Bough {
                        a: [b.a[0] + 1.0, b.a[1] + 1.0],
                        side,
                        reach: b.reach * 0.34,
                        drop: 4.0 + b.fullness * 12.0,
                        fullness: b.fullness * 0.9,
                        salt: b.salt + 500,
                    },
                    true,
                );
            }
        }
    }
    // A pointed leader, rather than a detached flat tuft on the very top.
    for side in [-1.0, 1.0] {
        crown.frond(
            Bough {
                a: [centre(top), top as f32 - 1.0],
                side,
                reach: 4.0,
                drop: 6.0,
                fullness: 0.2,
                salt: 1101,
            },
            true,
        );
    }
    let voxels = crown
        .pixels
        .into_iter()
        .map(|((x, y), mat)| Voxel { x, y, mat })
        .collect::<Vec<_>>();
    let old = Raster::from_full_voxels(&voxels).unwrap();
    let mut r = Raster::from_full_voxels(&[
        Voxel {
            x: old.origin[0] - 2,
            y: old.origin[1] - 2,
            mat: 8,
        },
        Voxel {
            x: old.origin[0] + old.width as i32 + 1,
            y: floor - 1,
            mat: 8,
        },
    ])
    .unwrap();
    r.cells.fill(0);
    for v in voxels {
        r.cells[(v.y - r.origin[1]) as usize * r.width + (v.x - r.origin[0]) as usize] = v.mat;
    }
    r.trunk = (0..r.cells.len())
        .map(|i| {
            u8::from(trunk.contains(&(
                r.origin[0] + (i % r.width) as i32,
                r.origin[1] + (i / r.width) as i32,
            )))
        })
        .collect();
    let needles = needles();
    // Reuse directional bark, while needle albedo uses its own palette/texture.
    let cells = r.cells.clone();
    for m in &mut r.cells {
        if *m == 14 {
            *m = 0;
        } else if *m == 15 {
            *m = 8;
        }
    }
    crate::tree_art::paint(&mut r, seed, &[], &segments);
    r.cells = cells;
    for (i, &m) in r.cells.iter().enumerate() {
        if !matches!(m, 14 | 15) {
            continue;
        }
        let x = r.origin[0] + (i % r.width) as i32;
        let y = r.origin[1] + (i / r.width) as i32;
        let shade = crown.shade.get(&(x, y)).copied().unwrap_or(0.4);
        let flecks = (n.hash(x.div_euclid(3), y.div_euclid(4)) % 100) as f32 / 100.0 * 0.09 - 0.045;
        r.colors[i] = needles[((shade + flecks) * 7.0).round().clamp(0.0, 7.0) as usize];
    }
    // Independent 2–4 pixel needles replace the rounded leaf facets.
    for y in (1..r.height - 3).step_by(3) {
        for x in (1..r.width - 3).step_by(4) {
            let h = n.hash(x as i32, y as i32);
            let xx = x + (h % 3) as usize;
            let yy = y + ((h >> 3) % 2) as usize;
            let side = if xx as i32 + r.origin[0] < cx { -1 } else { 1 };
            for d in 0..2 + (h >> 7) % 3 {
                let px = xx as i32 + side * d as i32;
                let py = yy as i32 + d as i32 / 2;
                if px < 0 || py < 0 || px >= r.width as i32 || py >= r.height as i32 {
                    continue;
                }
                let i = py as usize * r.width + px as usize;
                if matches!(r.cells[i], 14 | 15) {
                    let shade = crown
                        .shade
                        .get(&(px + r.origin[0], py + r.origin[1]))
                        .copied()
                        .unwrap_or(0.4);
                    let index =
                        ((shade * 7.0).round() as usize + usize::from(h.is_multiple_of(3))).min(7);
                    r.colors[i] = needles[index];
                }
            }
        }
    }
    r
}
