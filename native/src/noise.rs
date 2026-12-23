//! Bit-compatible port of noise.js. f64 deliberately matches JavaScript numbers.
#[derive(Clone, Copy)]
pub struct Noise(pub u32);
impl Noise {
    pub fn hash(self, x: i32, y: i32) -> u32 {
        let h = (x as u32).wrapping_mul(374761393)
            ^ (y as u32).wrapping_mul(668265263)
            ^ self.0.wrapping_mul(1442695041);
        let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        h ^ (h >> 16)
    }
    // This decimal is intentional: using FRAC_1_SQRT_2 would change the JS world.
    #[allow(clippy::approx_constant)]
    pub fn sample(self, x: f64, y: f64) -> f64 {
        let ix = x.floor() as i32;
        let iy = y.floor() as i32;
        let fx = x - x.floor();
        let fy = y - y.floor();
        let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let dot = |xx, yy, dx: f64, dy: f64| match self.hash(xx, yy) & 7 {
            0 => dx,
            1 => -dx,
            2 => dy,
            3 => -dy,
            4 => (dx + dy) * 0.70710678,
            5 => (dx - dy) * 0.70710678,
            6 => (-dx + dy) * 0.70710678,
            _ => (-dx - dy) * 0.70710678,
        };
        let (u, v) = (fade(fx), fade(fy));
        let a = dot(ix, iy, fx, fy);
        let b = dot(ix + 1, iy, fx - 1.0, fy);
        let c = dot(ix, iy + 1, fx, fy - 1.0);
        let d = dot(ix + 1, iy + 1, fx - 1.0, fy - 1.0);
        ((a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v) * 1.65
    }
    pub fn fbm(self, mut x: f64, mut y: f64, octaves: usize) -> f64 {
        let (mut sum, mut weight, mut amplitude) = (0.0, 0.0, 1.0);
        for _ in 0..octaves {
            sum += self.sample(x, y) * amplitude;
            weight += amplitude;
            x = x * 2.03 + 17.17;
            y = y * 2.03 - 11.71;
            amplitude *= 0.5;
        }
        sum / weight
    }
}
