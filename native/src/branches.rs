//! Lightning-style midpoint displacement and continuous elastic branch bending.
use crate::noise::Noise;
pub fn lightning(n: Noise, a: [f32; 2], b: [f32; 2], salt: i32) -> Vec<[f32; 2]> {
    fn split(
        n: Noise,
        a: [f32; 2],
        b: [f32; 2],
        salt: i32,
        key: i32,
        depth: u8,
        out: &mut Vec<[f32; 2]>,
    ) {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let length = dx.hypot(dy);
        if depth == 0 || length < 5.0 {
            out.push(b);
            return;
        }
        let roughness = 0.16 + (n.hash(salt, 117) % 11) as f32 * 0.01;
        let jitter =
            (n.hash(key, salt) as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32 * length * roughness;
        let along = 0.4 + (n.hash(key, salt + 1) % 201) as f32 * 0.001;
        let mid = [
            a[0] + dx * along - dy / length * jitter,
            a[1] + dy * along + dx / length * jitter,
        ];
        split(n, a, mid, salt, key * 2 + 1, depth - 1, out);
        split(n, mid, b, salt, key * 2 + 2, depth - 1, out);
    }
    let mut out = vec![a];
    split(n, a, b, salt, 1, 4, &mut out);
    out
}
/// Six damped branch oscillators blend smoothly across height and trunk sides.
/// The displacement vanishes at the trunk. Inverse sampling keeps masks closed.
pub fn offset(q: [f32; 2], size: [f32; 2], flex: [f32; 8]) -> f32 {
    if flex[7] == 0.0 {
        return 0.0;
    }
    let dx = q[0] - flex[3];
    let t = ((q[1] / size[1] + 0.5) * 2.0).clamp(0.0, 2.0);
    let i = (t.floor() as usize).min(1);
    let f = t - i as f32;
    let base = if dx < 0.0 { 0 } else { 4 };
    let angle = flex[base + i] * (1.0 - f) + flex[base + i + 1] * f;
    angle * dx * (dx.abs() / 8.0).clamp(0.0, 1.0)
}
pub fn unbend(q: [f32; 2], size: [f32; 2], flex: [f32; 8]) -> [f32; 2] {
    if flex[7] == 0.0 {
        return q;
    }
    let mut rest = q;
    for _ in 0..6 {
        rest[1] = q[1] - offset(rest, size, flex);
    }
    rest
}

/// A compact smooth displacement: zero at the contact boundary. Inverse mapping
/// preserves a solid crown, unlike independently shifting rows or leaf pixels.
pub fn foliage_offset(q: [f32; 2], brush: [f32; 8]) -> [f32; 2] {
    if brush[2] <= 0.0 {
        return [0.0; 2];
    }
    let d2 = (q[0] - brush[0]).powi(2) + (q[1] - brush[1]).powi(2);
    let weight = (1.0 - d2 / brush[2].powi(2)).max(0.0).powi(2);
    [brush[4] * weight, brush[5] * weight]
}
pub fn foliage_unbend(q: [f32; 2], brush: [f32; 8]) -> [f32; 2] {
    let mut rest = q;
    if brush[2] > 0.0 && (q[0] - brush[0]).hypot(q[1] - brush[1]) < brush[2] + 10.0 {
        for _ in 0..8 {
            let offset = foliage_offset(rest, brush);
            rest = [q[0] - offset[0], q[1] - offset[1]];
        }
    }
    rest
}
pub fn foliage_material(r: &crate::fracture::Raster, q: [f32; 2], brush: [f32; 8]) -> u8 {
    let base = r.at(q[0], q[1]);
    // The trunk and branches retain their independent skeletal deformation.
    if !matches!(base, 0 | 14) || brush[2] == 0.0 {
        return base;
    }
    let rest = foliage_unbend(q, brush);
    if r.at(rest[0], rest[1]) == 14 { 14 } else { 0 }
}
