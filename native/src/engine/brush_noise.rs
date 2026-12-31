//! Deterministic, world-aligned coherent brush masks and bounded displacement.
//! Independent of material IDs, world storage and rendering.
#[derive(Clone, Copy, Debug)]
pub struct NoiseBrush {
    pub scale: f32,
    pub strength: f32,
    pub density: f32,
    pub seed: u32,
}
impl Default for NoiseBrush {
    fn default() -> Self {
        Self {
            scale: 8.0,
            strength: 5.0,
            density: 0.65,
            seed: 137,
        }
    }
}
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ seed;
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}
fn value(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - x.floor(), y - y.floor());
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let a = hash(ix, iy, seed);
    let b = hash(ix + 1, iy, seed);
    let c = hash(ix, iy + 1, seed);
    let d = hash(ix + 1, iy + 1, seed);
    (a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v
}
impl NoiseBrush {
    pub fn field(self, p: [i32; 2], salt: u32) -> f32 {
        let scale = if self.scale.is_finite() {
            self.scale.clamp(2.0, 32.0)
        } else {
            8.0
        };
        let [x, y] = p.map(|v| v as f32 / scale);
        value(x, y, self.seed ^ salt) * 0.75
            + value(
                x * 2.7 + 19.0,
                y * 2.7 - 31.0,
                self.seed ^ salt ^ 0x9e3779b9,
            ) * 0.25
    }
    pub fn offset(self, p: [i32; 2], weight: f32) -> [i32; 2] {
        let strength = if self.strength.is_finite() {
            self.strength.clamp(0.0, 12.0)
        } else {
            0.0
        };
        [0x17a9, 0xe43b].map(|salt| {
            ((self.field(p, salt) * 2.0 - 1.0) * strength * weight.clamp(0.0, 1.0)).round() as i32
        })
    }
    pub fn paints(self, p: [i32; 2], weight: f32) -> bool {
        let density = if self.density.is_finite() {
            self.density.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.field(p, 0x5bad) < density * weight.clamp(0.0, 1.0)
    }
    pub fn weight(delta: [i32; 2], radius: u32, square: bool) -> f32 {
        let [x, y] = delta.map(|v| v as f32);
        let d = if square {
            x.abs().max(y.abs())
        } else {
            x.hypot(y)
        } / radius.max(1) as f32;
        let t = ((d - 0.55) / 0.45).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}
