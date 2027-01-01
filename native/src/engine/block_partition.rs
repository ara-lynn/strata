//! Stable jittered Cellular/Voronoi regions shared by appearance and fracture.
//! F1 owns matter; exact bisector distances drive rounded joints. No geometry-dependent retessellation.
use std::{cell::RefCell, collections::HashMap};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub key: [i32; 2],
    pub bounds: [i32; 4],
    pub edge: f32,
    pub hash: u32,
    pub corner: f32,
    pub local: [f32; 2],
}
#[derive(Clone, Copy)]
struct Site {
    key: [i32; 2],
    p: [i32; 2],
}
pub fn hash(p: [i32; 2], seed: u32) -> u32 {
    let h = (p[0] as u32).wrapping_mul(374761393)
        ^ (p[1] as u32).wrapping_mul(668265263)
        ^ seed.wrapping_mul(2246822519);
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}
fn sites(tile: [i32; 2], seed: u32) -> Vec<Site> {
    let mut out = Vec::with_capacity(40);
    for y in tile[1] - 2..=tile[1] + 2 {
        for x in tile[0] - 2..=tile[0] + 2 {
            let h = hash([x, y], seed);
            let a = [2 + (h % 15) as i32, 2 + ((h >> 8) % 11) as i32];
            out.push(Site {
                key: [x * 2, y],
                p: [(x * 18 + a[0]) * 256, (y * 14 + a[1]) * 256],
            });
            let q = hash([x, y], seed ^ 193);
            let b = [2 + (q % 15) as i32, 2 + ((q >> 8) % 11) as i32];
            if (h >> 20) & 3 == 0 && (a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) >= 25 {
                out.push(Site {
                    key: [x * 2 + 1, y],
                    p: [(x * 18 + b[0]) * 256, (y * 14 + b[1]) * 256],
                });
            }
        }
    }
    out
}
thread_local! {static CACHE:RefCell<HashMap<([i32;2],u32),Vec<Site>>>=RefCell::new(HashMap::new());}
pub fn sample(p: [i32; 2], seed: u32, scale: u8) -> Cell {
    sample_impl(p, seed, scale, true)
}
pub fn owner(p: [i32; 2], seed: u32, scale: u8) -> Cell {
    sample_impl(p, seed, scale, false)
}
/// Quantized affine texture transform. Integer queries keep CPU/GPU cell ownership exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub matrix: [i32; 4],
}
impl Transform {
    pub fn new(size: f32, degrees: f32) -> Self {
        Self::stretched(size, size, degrees)
    }
    pub fn stretched(width: f32, height: f32, degrees: f32) -> Self {
        let angle = degrees.to_radians();
        let cos = angle.cos();
        let sin = angle.sin();
        Self {
            matrix: [
                (cos * 256.0 / width).round() as i32,
                (-sin * 256.0 / width).round() as i32,
                (sin * 256.0 / height).round() as i32,
                (cos * 256.0 / height).round() as i32,
            ],
        }
    }
    /// Area-equivalent texture unit; edges remain measured in texture space.
    pub fn unit(self) -> f32 {
        let m = self.matrix;
        256.0 / ((m[0] * m[3] - m[1] * m[2]) as f32).sqrt()
    }
    pub fn point(self, p: [i32; 2], seed: u32) -> [i32; 2] {
        let h = hash(p, seed ^ 317);
        let j = [
            128 + (h & 127) as i32 - 64,
            128 + ((h >> 8) & 127) as i32 - 64,
        ];
        let m = self.matrix;
        [
            p[0] * m[0] + p[1] * m[1] + (j[0] * m[0] + j[1] * m[1]).div_euclid(256),
            p[0] * m[2] + p[1] * m[3] + (j[0] * m[2] + j[1] * m[3]).div_euclid(256),
        ]
    }
    fn bounds(self, p: [i32; 2], center: [i32; 2]) -> [i32; 4] {
        let m = self.matrix;
        if m[1] == 0 && m[2] == 0 && m[0] == m[3] && (m[0] == 256 || m[0] == 128) {
            let scale = 256 / m[0];
            return [
                (center[0] - 21) * scale,
                (center[1] - 21) * scale,
                (center[0] + 22) * scale,
                (center[1] + 22) * scale,
            ];
        }
        let det = m[0] * m[3] - m[1] * m[2];
        let origin = [p[0] * m[0] + p[1] * m[1], p[0] * m[2] + p[1] * m[3]];
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for x in [center[0] - 21, center[0] + 22] {
            for y in [center[1] - 21, center[1] + 22] {
                let q = [x * 256 - origin[0], y * 256 - origin[1]];
                let n = [m[3] * q[0] - m[1] * q[1], -m[2] * q[0] + m[0] * q[1]];
                for i in 0..2 {
                    bounds[i] = bounds[i].min(p[i] + n[i].div_euclid(det) - 1);
                    bounds[i + 2] = bounds[i + 2].max(p[i] - (-n[i]).div_euclid(det) + 1);
                }
            }
        }
        bounds
    }
}
fn sample_impl(p: [i32; 2], seed: u32, scale: u8, need_edge: bool) -> Cell {
    transformed(
        p,
        seed,
        Transform::new(f32::from(scale.max(1)), 0.0),
        need_edge,
    )
}
pub fn transformed(p: [i32; 2], seed: u32, transform: Transform, need_edge: bool) -> Cell {
    query(p, seed, transform, need_edge, true)
}
pub fn transformed_key(p: [i32; 2], seed: u32, transform: Transform) -> [i32; 2] {
    query(p, seed, transform, false, false).key
}
pub fn transformed_surface(p: [i32; 2], seed: u32, transform: Transform) -> Cell {
    query(p, seed, transform, true, false)
}
fn query(p: [i32; 2], seed: u32, transform: Transform, need_edge: bool, need_bounds: bool) -> Cell {
    let q = transform.point(p, seed);
    let unit = if need_edge { transform.unit() } else { 1.0 };
    let tile = [q[0].div_euclid(18 * 256), q[1].div_euclid(14 * 256)];
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let k = (tile, seed);
        if cache.len() >= 64 && !cache.contains_key(&k) {
            cache.clear();
        }
        let sites = cache.entry(k).or_insert_with(|| sites(tile, seed));
        let mut first = i32::MAX;

        let mut best = Site {
            key: [i32::MAX; 2],
            p: [0; 2],
        };
        for site in sites.iter() {
            let d = (q[0] - site.p[0]).pow(2) + (q[1] - site.p[1]).pow(2);
            if d < first || d == first && site.key < best.key {
                first = d;
                best = *site;
            }
        }
        let mut edge = f32::MAX;
        let mut corner = f32::MAX;
        if need_edge {
            for site in sites.iter().filter(|s| s.key != best.key) {
                let d = (q[0] - site.p[0]).pow(2) + (q[1] - site.p[1]).pow(2);
                let delta = (site.p[0] - best.p[0]).pow(2) + (site.p[1] - best.p[1]).pow(2);
                let distance = (d - first) as f32 / (512.0 * (delta as f32).sqrt()) * unit;
                if distance < edge {
                    corner = edge;
                    edge = distance;
                } else {
                    corner = corner.min(distance);
                }
            }
        } else {
            edge = 0.0;
        }
        let center = [best.p[0] / 256, best.p[1] / 256];
        Cell {
            key: best.key,
            hash: hash(best.key, seed),
            edge,
            bounds: if need_bounds {
                transform.bounds(p, center)
            } else {
                [0; 4]
            },
            corner,
            local: [
                (q[0] - best.p[0]) as f32 / 256.0,
                (q[1] - best.p[1]) as f32 / 256.0,
            ],
        }
    })
}

pub fn rounded_edge(edge: f32, corner: f32, radius: f32) -> f32 {
    if radius <= 0.0 {
        return edge;
    }
    let h = (radius - (corner - edge).abs()).max(0.0);
    (edge - h * h / (4.0 * radius)).max(0.0)
}
