//! Conservative screen-space bins retain draw order and exact pixel sampling.
use crate::physics::{BodyInstance, MAX_BODIES, MAX_BODY_PIXELS};
pub const COLS: usize = 25;
pub const ROWS: usize = 19;
pub const GPU_WORDS: usize = MAX_BODY_PIXELS + COLS * ROWS * (2 + MAX_BODIES);
#[derive(Default)]
pub struct BodyTiles {
    bins: Vec<Vec<u32>>,
    pub words: Vec<u32>,
}
impl BodyTiles {
    pub fn update(&mut self, bodies: &[BodyInstance], camera: [f32; 2]) {
        self.bins.resize_with(COLS * ROWS, Vec::new);
        for bin in &mut self.bins {
            bin.clear();
        }
        for (i, b) in bodies.iter().enumerate() {
            let flex = if b.flex_right[3] != 0.0 {
                b.flex_left[..3]
                    .iter()
                    .chain(&b.flex_right[..3])
                    .fold(0.0f32, |a, v| a.max(v.abs()))
                    * b.shape[0]
                    * 0.5
            } else {
                0.0
            };
            let fast = b.motion[3] > 0.0
                && b.motion[0].hypot(b.motion[1])
                    + b.motion[2].abs() * b.shape[0].hypot(b.shape[1]) * 0.5
                    > 90.0;
            let trail = if fast { 14.0 } else { 0.0 };
            let ex = b.meta[1] + flex + 2.0 + trail;
            let ey = b.meta[2] + flex + 2.0 + trail;
            let x = b.pose[0] - camera[0].floor();
            let y = b.pose[1] - camera[1].floor();
            if x + ex < 0.0 || y + ey < 0.0 || x - ex >= 400.0 || y - ey >= 300.0 {
                continue;
            }
            let x0 = ((x - ex) / 16.0).floor().max(0.0) as usize;
            let y0 = ((y - ey) / 16.0).floor().max(0.0) as usize;
            let x1 = (((x + ex) / 16.0).floor().max(0.0) as usize).min(COLS - 1);
            let y1 = (((y + ey) / 16.0).floor().max(0.0) as usize).min(ROWS - 1);
            for row in y0..=y1 {
                for col in x0..=x1 {
                    self.bins[row * COLS + col].push(i as u32);
                }
            }
        }
        self.words.clear();
        self.words.resize(COLS * ROWS * 2, 0);
        for (i, bin) in self.bins.iter().enumerate() {
            self.words[i * 2] = self.words.len() as u32;
            self.words[i * 2 + 1] = bin.len() as u32;
            self.words.extend_from_slice(bin);
        }
    }
}
