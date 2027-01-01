//! Stable raster grains and chips; no material IDs, palettes or world ownership.
#[derive(Clone, Copy, Debug)]
pub struct Chip {
    pub origin: [i32; 2],
    pub size: [i32; 2],
    pub seed: u32,
    pub shape: [f32; 2],
    pub height: f32,
    pub variation: f32,
}
pub fn hash(p: [i32; 2], seed: u32) -> u32 {
    let h = (p[0] as u32).wrapping_mul(374761393) ^ (p[1] as u32).wrapping_mul(668265263) ^ seed;
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}
pub fn noise(p: [f32; 2], seed: u32) -> f32 {
    let a = p.map(|v| v.floor() as i32);
    let t = std::array::from_fn::<_, 2, _>(|i| {
        let f = p[i] - p[i].floor();
        f * f * (3.0 - 2.0 * f)
    });
    let n = |x, y| (hash([a[0] + x, a[1] + y], seed) & 255) as f32 / 127.5 - 1.0;
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(
        mix(n(0, 0), n(1, 0), t[0]),
        mix(n(0, 1), n(1, 1), t[0]),
        t[1],
    )
}
pub fn contains(q: [i32; 2], size: [i32; 2], seed: u32) -> bool {
    if (0..2).any(|i| q[i] < 0 || q[i] >= size[i]) {
        return false;
    }
    let p = std::array::from_fn::<_, 2, _>(|i| (q[i] as f32 + 0.5) / size[i] as f32 * 2.0 - 1.0);
    let x = p[0] * if seed & 1 != 0 { 1.0 } else { -1.0 }
        + (((seed >> 3) & 3) as f32 - 1.5) * 0.13 * p[1];
    let y = p[1];
    let ax = x.abs();
    let ay = y.abs();
    let d = x * x + y * y;
    match (seed >> 6) % 6 {
        0 => d <= 1.0,
        1 => ax.max(ay) < 0.98 && ax + ay < 1.48 && x * 0.6 + y < 1.05,
        2 => ax * 0.8 + ay < 1.12 && d < 1.22,
        3 => x > -0.94 && x < 0.78 - 0.28 * y && ax + ay < 1.5,
        4 => (x + 0.3 * y).abs() + 0.75 * ay < 1.1 && d < 1.25,
        _ => d < 1.08 && x - y * 0.5 < 0.79,
    }
}
fn chip_size(h: u32) -> i32 {
    match h % 10 {
        0..=6 => 2 + ((h >> 4) & 1) as i32,
        7..=8 => 3 + ((h >> 4) & 1) as i32,
        _ => 5 + ((h >> 4) % 3) as i32,
    }
}
/// kind: 1 sand, 2 gravel, 3 inclusions. Frequency/coverage are bounded by the adapter.
pub fn sample(
    p: [i32; 2],
    kind: u32,
    frequency: f32,
    coverage: f32,
    max_size: i32,
    cluster: f32,
    seed: u32,
) -> Option<Chip> {
    let spacing = if kind == 3 {
        (1.0 / frequency.max(0.02)).round() as i32
    } else {
        (2.0 / frequency.max(0.02)).round() as i32
    }
    .max(if kind == 3 { 5 } else { 2 });
    let row = p[1].div_euclid(spacing);
    let offset = (hash([row, 97], seed) % spacing as u32) as i32;
    let shifted = [p[0] + offset, p[1]];
    let tile = shifted.map(|v| v.div_euclid(spacing));
    let h = hash(tile, seed);
    let size_hash = hash([tile[0] + 19, tile[1] + 173], seed);
    let size = if kind == 1 {
        [1 + ((h >> 7) & 1) as i32; 2]
    } else {
        [chip_size(size_hash), chip_size(size_hash >> 11)]
    }
    .map(|v| v.min(spacing).min(max_size));
    let origin = std::array::from_fn::<_, 2, _>(|i| {
        let jitter = ((h >> (8 + i * 4)) % 5) as i32 - 2;
        tile[i] * spacing + (spacing / 2 + jitter - size[i] / 2).clamp(0, spacing - size[i])
            - if i == 0 { offset } else { 0 }
    });
    let q = [p[0] - origin[0], p[1] - origin[1]];
    if !contains(q, size, size_hash) {
        return None;
    }
    let group = noise(
        [tile[0] as f32 * 0.29 + 17.0, tile[1] as f32 * 0.29 + 43.0],
        seed,
    );
    let mut abundance = if kind == 3 {
        (0.75 + group * 1.65).clamp(0.08, 1.65)
    } else {
        1.0
    };
    if cluster > 0.0 {
        let t = ((group - cluster) / 0.2).clamp(0.0, 1.0);
        abundance *= t * t * (3.0 - 2.0 * t);
    }
    if (h & 255) as f32 / 255.0 >= (coverage * abundance).min(0.95) {
        return None;
    }
    let shape =
        std::array::from_fn::<_, 2, _>(|i| (q[i] as f32 + 0.5) / size[i] as f32 * 2.0 - 1.0);
    let dome = (1.0 - shape[0] * shape[0] - shape[1] * shape[1]).max(0.0);
    Some(Chip {
        origin,
        size,
        seed: size_hash,
        shape,
        height: 0.86 + 0.14 * dome,
        variation: ((h >> 24) & 3) as f32 / 3.0,
    })
}
