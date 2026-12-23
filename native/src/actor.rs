//! User-provided Guide sheet, imported with nearest 2× art-pixel sampling.
//! Full-frame canvas remains 20×28; collision stays 8×19 in physics.rs.
pub const FRAME_WIDTH: usize = 20;
pub const FRAME_HEIGHT: usize = 28;
pub const FRAMES: usize = 26;
pub const WIDTH: usize = FRAME_WIDTH * FRAMES;
pub const HEIGHT: usize = FRAME_HEIGHT * 2;
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/guide.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
#[derive(Default)]
pub struct Animation {
    previous: Option<[f32; 2]>,
    phase: f32,
}
impl Animation {
    pub fn frame(&mut self, p: &crate::simulation::Player, action: f32) -> usize {
        if let Some(previous) = self.previous {
            let dx = (p.x - previous[0]).abs();
            let dy = (p.y - previous[1]).abs();
            if dx < 32.0 && dy < 32.0 && p.grounded {
                self.phase = (self.phase + dx * 0.55) % 14.0;
            }
        }
        self.previous = Some([p.x, p.y]);
        if action > 0.0 {
            16 + (((0.2 - action).max(0.0) / 0.2 * 4.0).floor() as usize).min(3)
        } else if !p.grounded && p.vy.abs() > 5.0 {
            1
        } else if p.grounded && p.vx.abs() > 3.0 {
            2 + self.phase.floor() as usize
        } else {
            self.phase = 0.0;
            0
        }
    }
}

/// Presentation direction is input-driven, independent of passive cursor motion.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Facing {
    pub right: bool,
    #[serde(skip)]
    pub aiming: bool,
}
impl Default for Facing {
    fn default() -> Self {
        Self {
            right: true,
            aiming: false,
        }
    }
}
impl Facing {
    pub fn aim(&mut self, dx: f32) {
        if dx.abs() > 0.001 {
            self.right = dx > 0.0;
        }
        self.aiming = true;
    }
    pub fn update(&mut self, direction: i32, firing: bool, dx: f32) {
        self.aiming = firing;
        if firing {
            self.aim(dx);
        } else if direction != 0 {
            self.right = direction > 0;
        }
    }
    pub fn render_value(self) -> f32 {
        (if self.right { 1.0 } else { -1.0 }) * if self.aiming { 2.0 } else { 1.0 }
    }
}
