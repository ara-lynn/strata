//! Per-step drag coefficients shared by grains of the same material.
//! Leaf flutter keeps its seed-dependent drag; no integration rates are changed.
pub struct ParticleRates {
    air: [f32; 16],
    floor: [f32; 16],
    dt: f32,
}
impl ParticleRates {
    pub fn new(dt: f32) -> Self {
        let mut air = [1.0 - (-0.6 * dt).exp(); 16];
        for (mat, drag) in [(3, 1.0), (4, 0.22), (5, 0.55), (7, 0.25), (11, 3.0)] {
            air[mat] = 1.0 - (-drag * dt).exp();
        }
        let mut floor = [(-12.0 * dt).exp(); 16];
        for (mat, friction) in [(3, 5.0), (4, 9.0), (7, 20.0), (14, 8.0)] {
            floor[mat] = (-friction * dt).exp();
        }
        Self { air, floor, dt }
    }
    pub fn air(&self, mat: u8, leaf_drag: f32) -> f32 {
        if mat == 14 {
            1.0 - (-leaf_drag * self.dt).exp()
        } else {
            self.air[usize::from(mat).min(15)]
        }
    }
    pub fn floor(&self, mat: u8) -> f32 {
        self.floor[usize::from(mat).min(15)]
    }
}
