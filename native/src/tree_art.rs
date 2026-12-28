//! Pixel albedo ported from background-objects.js. Painted once, retained through fractures.
use crate::{fracture::Raster, noise::Noise};
fn sample(r: &Raster, x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x >= r.width as i32 || y >= r.height as i32 {
        0
    } else {
        r.cells[y as usize * r.width + x as usize]
    }
}
fn shade_index(v: f64) -> usize {
    (v * 7.0).round().clamp(0.0, 7.0) as usize
}
pub fn inferred_bark(r: &Raster, x: i32, y: i32, seed: u32) -> u32 {
    inferred_bark_palette(
        r,
        x,
        y,
        seed,
        &crate::game_data::initial().appearance.foliage.bark,
    )
}
pub(crate) fn inferred_bark_palette(r: &Raster, x: i32, y: i32, seed: u32, bark: &[u32; 8]) -> u32 {
    let mut xx = 0.0_f64;
    let mut xy = 0.0;
    let mut yy = 0.0;
    for dy in -4..=4 {
        for dx in -4..=4 {
            if matches!(sample(r, x + dx, y + dy), 8 | 15) {
                xx += (dx * dx) as f64;
                xy += (dx * dy) as f64;
                yy += (dy * dy) as f64;
            }
        }
    }
    let a = (2.0 * xy).atan2(xx - yy) * 0.5;
    let tangent = [a.cos(), a.sin()];
    let along = x as f64 * tangent[0] + y as f64 * tangent[1];
    let across = -x as f64 * tangent[1] + y as f64 * tangent[0];
    let n = Noise(seed);
    let g = n.sample(across * 1.15, along * 0.037);
    bark[shade_index(0.52 + g * 0.22 + n.sample(across * 1.9, along * 0.17) * 0.055)]
}
pub fn paint(r: &mut Raster, seed: u32, crowns: &[[f32; 4]], segments: &[[f32; 5]]) {
    let palette = &crate::game_data::initial().appearance.foliage;
    let bark = &palette.bark;
    let leaves = if palette.gold_period != 0 && seed.is_multiple_of(palette.gold_period) {
        &palette.gold
    } else {
        &palette.green
    };
    let n = Noise(seed ^ 0x1eaf);
    let mut colors = vec![0; r.cells.len()];
    for (i, &mat) in r.cells.iter().enumerate() {
        if !matches!(mat, 8 | 14 | 15) {
            continue;
        }
        let x = (i % r.width) as f64;
        let y = (i / r.width) as f64;
        let wx = x + r.origin[0] as f64;
        let wy = y + r.origin[1] as f64;
        if mat == 14 || mat == 15 {
            let mut best = f64::NEG_INFINITY;
            let mut dx = 0.0;
            let mut dy = 0.0;
            for c in crowns {
                let a = (wx - c[0] as f64) / c[2] as f64;
                let b = (wy - c[1] as f64) / c[3] as f64;
                let score =
                    1.0 - a * a - b * b + n.sample(c[0] as f64 * 0.17, c[1] as f64 * 0.19) * 0.14;
                if score > best {
                    best = score;
                    dx = a;
                    dy = b;
                }
            }
            let mut shade = 0.52 - dy * 0.31 - dx * 0.075
                + n.sample(x * 0.105, y * 0.12) * 0.18
                + n.sample(x * 0.43 + 9.0, y * 0.39 - 7.0) * 0.1
                - dy.max(0.0) * 0.07;
            let gx = (x / 4.0).floor() as i32;
            let gy = (y / 4.0).floor() as i32;
            let mut nearest = f64::INFINITY;
            let mut facet = 0.0;
            for yy in gy - 1..=gy + 1 {
                for xx in gx - 1..=gx + 1 {
                    let h = n.hash(xx, yy);
                    let cx = xx as f64 * 4.0 + 0.4 + (h & 255) as f64 / 255.0 * 3.2;
                    let cy = yy as f64 * 4.0 + 0.4 + ((h >> 8) & 255) as f64 / 255.0 * 3.2;
                    let angle = ((h >> 16) & 255) as f64 / 255.0 * std::f64::consts::PI;
                    let co = angle.cos();
                    let si = angle.sin();
                    let u = (x - cx) * co + (y - cy) * si;
                    let v = -(x - cx) * si + (y - cy) * co;
                    let d = u * u / 5.0 + v * v / 1.6;
                    if d < nearest {
                        nearest = d;
                        facet = if d < 1.0 {
                            0.12 - v * 0.065 - u * 0.025
                        } else {
                            -0.07
                        } + (((h >> 24) & 255) as f64 / 255.0 - 0.5) * 0.12;
                    }
                }
            }
            shade += facet;
            let ix = x as i32;
            let iy = y as i32;
            if !matches!(sample(r, ix, iy - 1), 14 | 15) {
                shade += 0.12;
            }
            if !matches!(sample(r, ix - 1, iy), 14 | 15) {
                shade += 0.035;
            }
            if !matches!(sample(r, ix, iy + 1), 14 | 15) {
                shade -= 0.14;
            }
            colors[i] = leaves[shade_index(shade)];
        } else {
            let mut best = f64::INFINITY;
            let mut frame = None;
            for (k, b) in segments.iter().enumerate() {
                let dx = (b[2] - b[0]) as f64;
                let dy = (b[3] - b[1]) as f64;
                let length = dx.hypot(dy).max(0.001);
                let ux = dx / length;
                let uy = dy / length;
                let along = (wx - b[0] as f64) * ux + (wy - b[1] as f64) * uy;
                let t = (along / length).clamp(0.0, 1.0);
                let across = -(wx - b[0] as f64) * uy + (wy - b[1] as f64) * ux;
                let radius = (b[4] as f64 * (1.0 - t * 0.65)).max(1.0) + 0.5;
                let d = (wx - b[0] as f64 - dx * t).hypot(wy - b[1] as f64 - dy * t) / radius;
                if d < best {
                    best = d;
                    frame = Some((across, along, radius, -uy, ux, k));
                }
            }
            if let Some((across, along, radius, nx, ny, k)) = frame {
                let u = (across / radius).clamp(-1.0, 1.0);
                let salt = k as f64 * 13.7;
                let warp = n.sample(along * 0.045 + salt, 7.0) * 0.42;
                let grain = n.sample(across * 1.15 + warp + salt, along * 0.037);
                let fine = n.sample(across * 1.9 + salt, along * 0.17);
                let mut shade = 0.49
                    + (-nx * 0.65 - ny * 0.75) * u * 0.24
                    + (1.0 - u * u).max(0.0).sqrt() * 0.1
                    + grain * 0.22
                    + fine * 0.055;
                if grain < -0.24 {
                    shade -= 0.15;
                }
                let band = (along / 19.0).floor() as i32;
                let h = n.hash(k as i32 + 71, band);
                let ku = ((h & 255) as f64 / 255.0 - 0.5) * radius * 1.25;
                let kv = band as f64 * 19.0 + 4.0 + ((h >> 8) & 255) as f64 / 255.0 * 11.0;
                if h.is_multiple_of(3) {
                    let d = ((across - ku) / 1.2).hypot((along - kv) / 2.4);
                    if d < 0.55 {
                        shade -= 0.24;
                    } else if d < 1.05 {
                        shade += 0.1;
                    }
                }
                let ix = x as i32;
                let iy = y as i32;
                if !matches!(sample(r, ix - 1, iy), 8 | 15) {
                    shade += 0.055;
                }
                if !matches!(sample(r, ix, iy - 1), 8 | 15) {
                    shade += 0.045;
                }
                if !matches!(sample(r, ix + 1, iy), 8 | 15) {
                    shade -= 0.12;
                }
                if !matches!(sample(r, ix, iy + 1), 8 | 15) {
                    shade -= 0.1;
                }
                colors[i] = bark[shade_index(shade)];
            } else {
                colors[i] = inferred_bark_palette(r, x as i32, y as i32, seed, bark);
            }
        }
    }
    r.colors = colors;
}
pub fn paint_existing(r: &mut Raster, seed: u32) {
    let mut crowns = Vec::new();
    let center = r.width as i32 / 2;
    for y in (0..r.height as i32).step_by(24) {
        for side in [0, 1] {
            let mut min = r.width as i32;
            let mut max = 0;
            for yy in y..(y + 24).min(r.height as i32) {
                for x in 0..r.width as i32 {
                    if (x < center) == (side == 0) && matches!(sample(r, x, yy), 14 | 15) {
                        min = min.min(x);
                        max = max.max(x);
                    }
                }
            }
            if max > min {
                crowns.push([
                    r.origin[0] as f32 + (min + max) as f32 * 0.5,
                    r.origin[1] as f32 + y as f32 + 12.0,
                    (max - min) as f32 * 0.6,
                    18.0,
                ]);
            }
        }
    }
    paint(r, seed, &crowns, &[]);
}
