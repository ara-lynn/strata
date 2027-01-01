//! Stable jittered Cellular/Voronoi regions shared by appearance and fracture.
//! F1 owns matter; exact bisector distances drive rounded joints. No geometry-dependent retessellation.
use std::{cell::RefCell, collections::HashMap};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub key: [i32; 2],
    pub bounds: [i32; 4],
    pub edge: f32,
    pub hash: u32,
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
fn sample_impl(p: [i32; 2], seed: u32, scale: u8, need_edge: bool) -> Cell {
    let s = i32::from(scale.max(1));
    let jitter = hash(p, seed ^ 317);
    let q = [
        (p[0] * 256 + 128 + (jitter & 127) as i32 - 64).div_euclid(s),
        (p[1] * 256 + 128 + ((jitter >> 8) & 127) as i32 - 64).div_euclid(s),
    ];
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
        if need_edge {
            for site in sites.iter().filter(|s| s.key != best.key) {
                let d = (q[0] - site.p[0]).pow(2) + (q[1] - site.p[1]).pow(2);
                let delta = (site.p[0] - best.p[0]).pow(2) + (site.p[1] - best.p[1]).pow(2);
                edge = edge.min((d - first) as f32 / (512.0 * (delta as f32).sqrt()) * s as f32);
            }
        } else {
            edge = 0.0;
        }
        let center = [best.p[0] / 256, best.p[1] / 256];
        Cell {
            key: best.key,
            hash: hash(best.key, seed),
            edge,
            bounds: [
                (center[0] - 21) * s,
                (center[1] - 21) * s,
                (center[0] + 22) * s,
                (center[1] + 22) * s,
            ],
        }
    })
}
