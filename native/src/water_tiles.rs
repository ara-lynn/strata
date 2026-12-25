//! Conservative broad phase for the water mask; original body order is retained.
use crate::physics::{BodyInstance, MAX_BODIES};
pub const COLS: usize = 16;
pub const ROWS: usize = 12;
pub const SIDE: f32 = 32.0;
pub const HEADERS: usize = COLS * ROWS * 2;
pub const GPU_WORDS: usize = COLS * ROWS * (2 + MAX_BODIES);
#[derive(Default)]
pub struct WaterTiles {
    bins: Vec<Vec<u32>>,
    pub words: Vec<u32>,
}
impl WaterTiles {
    pub fn update(&mut self, bodies: &[BodyInstance], origin: [i32; 2]) {
        self.bins.resize_with(COLS * ROWS, Vec::new);
        for bin in &mut self.bins {
            bin.clear();
        }
        for (index, b) in bodies.iter().enumerate() {
            if b.meta[3] > 0.5 {
                continue;
            }
            // Match rigid_inside's conservative rejection, including legacy flex.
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
            let ex = b.meta[1] + flex + 2.0;
            let ey = b.meta[2] + flex + 2.0;
            let x = b.pose[0] - origin[0] as f32;
            let y = b.pose[1] - origin[1] as f32;
            if x + ex < 0.0
                || y + ey < 0.0
                || x - ex >= COLS as f32 * SIDE
                || y - ey >= ROWS as f32 * SIDE
            {
                continue;
            }
            let x0 = ((x - ex) / SIDE).floor().max(0.0) as usize;
            let y0 = ((y - ey) / SIDE).floor().max(0.0) as usize;
            let x1 = (((x + ex) / SIDE).floor().max(0.0) as usize).min(COLS - 1);
            let y1 = (((y + ey) / SIDE).floor().max(0.0) as usize).min(ROWS - 1);
            for row in y0..=y1 {
                for col in x0..=x1 {
                    self.bins[row * COLS + col].push(index as u32);
                }
            }
        }
        self.words.clear();
        self.words.resize(HEADERS, 0);
        for (i, bin) in self.bins.iter().enumerate() {
            self.words[i * 2] = self.words.len() as u32;
            self.words[i * 2 + 1] = bin.len() as u32;
            self.words.extend_from_slice(bin);
        }
        // GPU reads packed vec4<i32> from the shared brush/tiles buffer.
        self.words.resize(self.words.len().next_multiple_of(4), 0);
    }
}
