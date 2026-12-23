//! CPU generation of pixel art from seeded, plane-cut three-dimensional rock volumes.
//! Each visible facet comes from an actual plane intersection, rather than painted stripes.
use crate::{fracture::Raster, noise::Noise, outcrops::RockForm};
#[derive(Clone, Copy)]
struct Plane {
    n: [f32; 3],
    d: f32,
}
fn random(n: Noise, x: i32, y: i32) -> f32 {
    n.hash(x, y) as f32 / u32::MAX as f32
}
fn planes(seed: u32) -> Vec<Plane> {
    let n = Noise(seed);
    let tilt = (random(n, 1, 0) - 0.5) * 0.64;
    let mut p = vec![
        Plane {
            n: [-1.0, tilt, 0.0],
            d: 0.66 + random(n, 11, 1) * 0.30,
        },
        Plane {
            n: [1.0, -tilt, 0.0],
            d: 0.66 + random(n, 12, 1) * 0.32,
        },
        Plane {
            n: [tilt, -1.0, 0.0],
            d: 0.72 + random(n, 13, 1) * 0.18,
        },
        Plane {
            n: [0.0, 1.0, 0.0],
            d: 0.90,
        },
        Plane {
            n: [0.0, 0.0, -1.0],
            d: 0.75,
        },
        Plane {
            n: [
                (random(n, 2, 0) - 0.5) * 0.36,
                (random(n, 3, 0) - 0.5) * 0.3,
                1.0,
            ],
            d: 0.58 + random(n, 4, 0) * 0.18,
        },
    ];
    // Unequal bevel widths and oblique cuts change both silhouette and facet topology.
    let cuts = 6 + (seed % 5) as i32;
    let rotation = random(n, 25, 1) * 0.65;
    let roundness = 0.68 + random(n, 26, 1) * 0.42;
    for i in 0..cuts {
        let a = i as f32 * std::f32::consts::TAU / cuts as f32
            + rotation
            + (random(n, i, 11) - 0.5) * 0.48;
        let z = 0.42 + random(n, i, 12) * 0.9;
        p.push(Plane {
            n: [a.cos(), a.sin(), z],
            d: 1.00 + random(n, i, 13) * 0.34,
        });
        p.push(Plane {
            n: [a.cos(), a.sin(), -0.22],
            d: roundness + random(n, i, 14) * 0.20,
        });
    }
    for plane in &mut p {
        let len = dot(plane.n, plane.n).sqrt();
        plane.n = plane.n.map(|v| v / len);
        plane.d /= len;
    }
    p
}
fn hit(planes: &[Plane], x: f32, y: f32) -> Option<(usize, f32, f32)> {
    let mut far = -3.0;
    let mut near = 3.0;
    let mut face = 0;
    for (i, p) in planes.iter().enumerate() {
        let d = p.d - p.n[0] * x - p.n[1] * y;
        if p.n[2].abs() < 0.001 {
            if d < 0.0 {
                return None;
            }
        } else if p.n[2] > 0.0 {
            let z = d / p.n[2];
            if z < near {
                near = z;
                face = i;
            }
        } else {
            let z = d / p.n[2];
            if z > far {
                far = z;
            }
        }
        if near < far {
            return None;
        }
    }
    Some((face, near, far))
}
// Smooth intersection only within a small band around neighbouring planes.
// Flat faces stay flat; the same rounded surface supplies the mask and its normal.
fn rounded_surface(planes: &[Plane], point: [f32; 3], radius: f32) -> (f32, [f32; 3]) {
    let mut value = -100.0;
    let mut normal = [0.0; 3];
    for plane in planes {
        let distance = dot(plane.n, point) - plane.d;
        let weight = (0.5 + 0.5 * (value - distance) / radius).clamp(0.0, 1.0);
        value = distance * (1.0 - weight) + value * weight + radius * weight * (1.0 - weight);
        normal = std::array::from_fn(|i| plane.n[i] * (1.0 - weight) + normal[i] * weight);
    }
    (value, normal)
}
fn rounded_hit(planes: &[Plane], x: f32, y: f32, radius: f32) -> Option<(usize, f32, [f32; 3])> {
    let (face, near, far) = hit(planes, x, y)?;
    let (distance, mut normal) = rounded_surface(planes, [x, y, near], radius);
    let mut front = near;
    if distance > 0.00001 {
        let mut back = (near + far) * 0.5;
        if rounded_surface(planes, [x, y, back], radius).0 > 0.0 {
            return None;
        }
        for _ in 0..9 {
            let middle = (front + back) * 0.5;
            if rounded_surface(planes, [x, y, middle], radius).0 > 0.0 {
                front = middle;
            } else {
                back = middle;
            }
        }
        front = (front + back) * 0.5;
        normal = rounded_surface(planes, [x, y, front], radius).1;
    }
    let len = dot(normal, normal).sqrt().max(0.0001);
    Some((face, front, normal.map(|v| v / len)))
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn bounds(planes: &[Plane], lean: f32) -> [f32; 4] {
    let mut extent = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for a in 0..planes.len() {
        for b in a + 1..planes.len() {
            for c in b + 1..planes.len() {
                let pa = planes[a];
                let pb = planes[b];
                let pc = planes[c];
                let bc = cross(pb.n, pc.n);
                let ca = cross(pc.n, pa.n);
                let ab = cross(pa.n, pb.n);
                let determinant = dot(pa.n, bc);
                if determinant.abs() < 0.0001 {
                    continue;
                }
                let vertex = std::array::from_fn(|i| {
                    (pa.d * bc[i] + pb.d * ca[i] + pc.d * ab[i]) / determinant
                });
                if planes.iter().any(|p| dot(p.n, vertex) > p.d + 0.001) {
                    continue;
                }
                let x = vertex[0] + lean * vertex[1];
                let y = vertex[1];
                extent[0] = extent[0].min(x);
                extent[1] = extent[1].min(y);
                extent[2] = extent[2].max(x);
                extent[3] = extent[3].max(y);
            }
        }
    }
    extent
}
fn packed(rgb: [f32; 3]) -> u32 {
    let c = rgb.map(|v| v.clamp(0.0, 255.0).round() as u32);
    c[0] << 16 | c[1] << 8 | c[2]
}
fn draw(r: &mut Raster, rect: [f32; 4], seed: u32) {
    let n = Noise(seed);
    let planes = planes(seed);
    let lean = (random(n, 14, 31) - 0.5) * 0.42;
    let extent = bounds(&planes, lean);
    let rounding = (6.0 / rect[2].min(rect[3])).clamp(0.025, 0.18);
    let mut normals = vec![[0.0f32; 3]; r.cells.len()];
    let mut faces = vec![usize::MAX; r.cells.len()];
    let tones = [0.43, 0.53, 0.64, 0.74, 0.84, 0.94];
    let hue = random(n, 3, 49);
    let stone = [151.0 + hue * 12.0, 163.0 - hue * 9.0, 165.0 - hue * 24.0];
    for y in rect[1].max(0.0) as usize..((rect[1] + rect[3]).ceil() as usize).min(r.height) {
        for x in rect[0].max(0.0) as usize..((rect[0] + rect[2]).ceil() as usize).min(r.width) {
            let v = extent[1] + (y as f32 + 0.5 - rect[1]) / rect[3] * (extent[3] - extent[1]);
            let u = extent[0] + (x as f32 + 0.5 - rect[0]) / rect[2] * (extent[2] - extent[0])
                - lean * v;
            let Some((face, z, normal)) = rounded_hit(&planes, u, v, rounding) else {
                continue;
            };
            let light = (-normal[0] * 0.42 - normal[1] * 0.70 + normal[2] * 0.56).max(0.0);
            let shade = ((light * 4.7).round() as usize).min(5);
            let mut color = stone.map(|c| c * tones[shade]);
            // Keep broad faces quiet; only rare, low-contrast mineral veins remain.
            let vein = n.sample(u as f64 * 3.0 + z as f64 * 4.0, v as f64 * 4.0);
            if vein > 0.85 {
                color = color.map(|c| c + 4.0);
            }
            let i = y * r.width + x;
            r.cells[i] = 2;
            r.colors[i] = packed(color);
            normals[i] = normal;
            faces[i] = face;
        }
    }
    let original = r.colors.clone();
    let tops: Vec<_> = (0..r.width)
        .map(|x| {
            (0..r.height)
                .find(|y| faces[y * r.width + x] != usize::MAX)
                .unwrap_or(r.height)
        })
        .collect();
    let moisture = random(n, 30, 91);
    let coverage = (moisture - 0.28).max(0.0) * 1.2;
    for y in 1..r.height.saturating_sub(1) {
        for (x, &top) in tops
            .iter()
            .enumerate()
            .take(r.width.saturating_sub(1))
            .skip(1)
        {
            let i = y * r.width + x;
            if faces[i] == usize::MAX {
                continue;
            }
            let normal = normals[i];
            let seam = faces[i - r.width] != usize::MAX && faces[i - r.width] != faces[i];
            let rim = r.cells[i - r.width] == 0;
            // Thin broken highlights occupy convex upper edges, not every face boundary.
            if (rim || seam)
                && normal[1] < 0.15
                && n.sample(x as f64 * 0.19, y as f64 * 0.19) > -0.15
            {
                let c = original[i];
                r.colors[i] = packed([
                    ((c >> 16) & 255) as f32 + 13.0,
                    ((c >> 8) & 255) as f32 + 13.0,
                    (c & 255) as f32 + 12.0,
                ]);
            }
            // Large connected moss caps, with a scalloped edge and hanging tongues.
            let patch = n.fbm(x as f64 * 0.035 + 7.0, y as f64 * 0.038, 3) as f32;
            let cap = rect[3] * (0.045 + coverage * 0.12)
                + n.sample(x as f64 * 0.12, 2.9) as f32 * rect[3] * 0.05;
            let drip = n.sample(x as f64 * 0.24, 7.4).max(0.0) as f32 * rect[3] * 0.17;
            let from_top = y.saturating_sub(top) as f32;
            let exposed = normal[1] < -0.20 && from_top < rect[3] * 0.44;
            let grows =
                moisture > 0.35 && patch < coverage - 0.32 && (exposed || from_top < cap + drip);
            if grows {
                r.colors[i] = if normal[1] < -0.28 {
                    0x9aa94a
                } else if from_top < cap * 0.65 {
                    0x7e913d
                } else {
                    0x5c7333
                };
                if from_top < 1.0 {
                    r.colors[i] = 0xa7b755;
                }
            }
        }
    }
    // Long oblique fractures and shorter branches follow the visible volume.
    let wide = rect[2] > rect[3] * 1.15;
    let start = [
        rect[0] + rect[2] * 0.08,
        rect[1] + rect[3] * (0.38 + random(n, 0, 71) * 0.21),
    ];
    let direction = [1.0, (random(n, 0, 73) - 0.5) * 0.8];
    fissure(r, &faces, &original, start, direction, rect[2] * 0.81, seed);
    if rect[3] > 30.0 {
        let start = [
            rect[0] + rect[2] * (0.30 + random(n, 1, 71) * 0.4),
            rect[1] + rect[3] * 0.22,
        ];
        let direction = [(random(n, 1, 73) - 0.5) * 0.8, 1.0];
        fissure(
            r,
            &faces,
            &original,
            start,
            direction,
            rect[3] * if wide { 0.60 } else { 0.68 },
            seed.wrapping_add(919),
        );
    }
}
fn fissure(
    r: &mut Raster,
    faces: &[usize],
    original: &[u32],
    start: [f32; 2],
    direction: [f32; 2],
    length: f32,
    seed: u32,
) {
    let n = Noise(seed);
    let mut point = start;
    let mut dir = direction;
    let mut active = false;
    let len = direction[0].hypot(direction[1]);
    dir = dir.map(|v| v / len.max(0.01));
    let mut path = Vec::new();
    let mut branch = None;
    for step in 0..(length * 1.5) as i32 {
        if step % 9 == 0 {
            let bend = (random(n, step, 97) - 0.5) * 0.42;
            let old = dir;
            dir = [
                old[0] * bend.cos() - old[1] * bend.sin(),
                old[0] * bend.sin() + old[1] * bend.cos(),
            ];
        }
        point[0] += dir[0] * 0.67;
        point[1] += dir[1] * 0.67;
        let x = point[0].floor() as i32;
        let y = point[1].floor() as i32;
        if x < 1 || y < 1 || x >= r.width as i32 - 1 || y >= r.height as i32 - 1 {
            if active {
                break;
            } else {
                continue;
            }
        }
        let i = y as usize * r.width + x as usize;
        if faces[i] == usize::MAX {
            if active {
                break;
            } else {
                continue;
            }
        }
        active = true;
        if path.last().is_none_or(|&(index, _, _)| index != i) {
            path.push((i, point, dir));
        }
        if step == (length * 0.62) as i32 && length > 25.0 && seed.is_multiple_of(3) {
            let turn = if seed.is_multiple_of(2) {
                0.85f32
            } else {
                -0.85f32
            };
            branch = Some((
                point,
                [
                    dir[0] * turn.cos() - dir[1] * turn.sin(),
                    dir[0] * turn.sin() + dir[1] * turn.cos(),
                ],
            ));
        }
    }
    // A narrow, uneven recess follows the tangent of the fracture. Its dark lip
    // faces the upper-left light; the opposite lip catches a broken highlight.
    let mut relief = vec![0.0f32; r.cells.len()];
    for &(index, point, dir) in &path {
        let x = (index % r.width) as i32;
        let y = (index / r.width) as i32;
        let depth = 0.68 + n.sample(point[0] as f64 * 0.13, point[1] as f64 * 0.13) as f32 * 0.35;
        let width = 1.5
            + (n.sample(point[0] as f64 * 0.19 + 7.0, point[1] as f64 * 0.19) as f32 + 0.5)
                .clamp(0.0, 1.0)
                * 1.3;
        let mut normal = [-dir[1], dir[0]];
        if normal[0] * -0.6 + normal[1] * -0.8 < 0.0 {
            normal = normal.map(|v| -v);
        }
        let broken = (0.50 + n.sample(point[0] as f64 * 0.28 + 3.0, point[1] as f64 * 0.28) as f32)
            .clamp(0.12, 1.0);
        for dy in -3..=3 {
            for dx in -3..=3 {
                let xx = x + dx;
                let yy = y + dy;
                if xx < 0 || yy < 0 || xx >= r.width as i32 || yy >= r.height as i32 {
                    continue;
                }
                let at = yy as usize * r.width + xx as usize;
                if faces[at] != faces[index] {
                    continue;
                }
                let delta = [xx as f32 + 0.5 - point[0], yy as f32 + 0.5 - point[1]];
                if (delta[0] * dir[0] + delta[1] * dir[1]).abs() > 1.1 {
                    continue;
                }
                let side = delta[0] * normal[0] + delta[1] * normal[1];
                let falloff = (1.0 - side.abs() / width).max(0.0);
                let value = if side > 0.0 {
                    -0.13 * depth * falloff
                } else {
                    0.10 * depth * falloff * broken
                };
                if value.abs() > relief[at].abs() {
                    relief[at] = value;
                }
            }
        }
    }
    for (i, &shade) in relief.iter().enumerate() {
        if shade == 0.0 {
            continue;
        }
        let c = r.colors[i];
        r.colors[i] = packed([
            ((c >> 16) & 255) as f32 * (1.0 + shade),
            ((c >> 8) & 255) as f32 * (1.0 + shade),
            (c & 255) as f32 * (1.0 + shade),
        ]);
    }
    // Paint the deepest line last so the wider relief never erases it.
    for &(i, point, _) in &path {
        let c = original[i];
        let depth = 0.66 + n.sample(point[0] as f64 * 0.16, point[1] as f64 * 0.16) as f32 * 0.08;
        r.colors[i] = packed([
            ((c >> 16) & 255) as f32 * depth,
            ((c >> 8) & 255) as f32 * (depth + 0.02),
            (c & 255) as f32 * (depth + 0.01),
        ]);
    }
    if let Some((point, direction)) = branch {
        fissure(
            r,
            faces,
            original,
            point,
            direction,
            length * 0.23,
            seed.wrapping_add(391),
        );
    }
}
/// Compose unequal interlocking volumes, then rasterise their real visible facets.
pub fn generate(base: [i32; 2], width: usize, height: usize, seed: u32, form: RockForm) -> Raster {
    let w = width.clamp(16, 256);
    let h = height.clamp(12, 240);
    let wf = w as f32;
    let hf = h as f32;
    let n = Noise(seed);
    let mut r = Raster {
        width: w,
        height: h,
        origin: [base[0] - w as i32 / 2, base[1] - h as i32],
        cells: vec![0; w * h],
        colors: vec![0; w * h],
        trunk: Vec::new(),
    };
    if form == RockForm::Cliff {
        // Main crag plus unequal buttresses; no repeated horizontal courses.
        draw(&mut r, [wf * 0.34, 0.0, wf * 0.66, hf], seed);
        draw(
            &mut r,
            [wf * 0.68, hf * 0.52, wf * 0.35, hf * 0.52],
            seed.wrapping_add(173),
        );
        let steps = h.div_ceil(22);
        for i in (0..steps).rev() {
            let t = i as f32 / steps as f32;
            let jitter = (random(n, i as i32, 81) - 0.5) * wf * 0.035;
            let height = (i + 1) as f32 / steps as f32 * hf * 0.88 + hf * 0.10;
            let rect = [
                wf * (0.005 + t * 0.48) + jitter,
                hf - height,
                wf * (0.36 - t * 0.13),
                height * 1.05,
            ];
            draw(&mut r, rect, seed.wrapping_add(i as u32 * 7919 + 233));
        }
    } else {
        let cluster = seed.is_multiple_of(3) && w > 35;
        if cluster {
            draw(&mut r, [wf * 0.035, 0.0, wf * 0.88, hf], seed);
            draw(
                &mut r,
                [wf * 0.50, hf * 0.48, wf * 0.50, hf * 0.54],
                seed.wrapping_add(233),
            );
            if seed.is_multiple_of(2) {
                draw(
                    &mut r,
                    [wf * 0.05, hf * 0.66, wf * 0.40, hf * 0.36],
                    seed.wrapping_add(499),
                );
            }
        } else {
            draw(&mut r, [0.0, 0.0, wf, hf], seed);
        }
    }
    r
}
