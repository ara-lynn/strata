//! Immutable world-aligned scalar fields and connected regions, independent of game materials.
use std::collections::VecDeque;
#[derive(Clone)]
pub struct ScalarGrid {
    pub width: usize,
    pub height: usize,
    pub step: i32,
    pub values: Vec<f32>,
}
impl ScalarGrid {
    pub fn new(
        width: usize,
        height: usize,
        step: i32,
        mut value: impl FnMut(i32, i32) -> f32,
    ) -> Self {
        let values = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| value(x as i32 * step, y as i32 * step))
            .collect();
        Self {
            width,
            height,
            step,
            values,
        }
    }
    pub fn corners(&self, x: i32, y: i32) -> ([usize; 4], [f32; 2]) {
        let q = [
            x.max(0) as f32 / self.step as f32,
            y.max(0) as f32 / self.step as f32,
        ];
        let ix = (q[0].floor() as usize).min(self.width - 2);
        let iy = (q[1].floor() as usize).min(self.height - 2);
        let i = iy * self.width + ix;
        (
            [i, i + 1, i + self.width, i + self.width + 1],
            [
                (q[0] - ix as f32).clamp(0.0, 1.0),
                (q[1] - iy as f32).clamp(0.0, 1.0),
            ],
        )
    }
    pub fn sample(&self, x: i32, y: i32) -> f32 {
        let (p, t) = self.corners(x, y);
        let a = self.values[p[0]] * (1.0 - t[0]) + self.values[p[1]] * t[0];
        let b = self.values[p[2]] * (1.0 - t[0]) + self.values[p[3]] * t[0];
        a * (1.0 - t[1]) + b * t[1]
    }
    pub fn components8(&self) -> (Vec<u32>, Vec<([usize; 4], usize)>) {
        let mut labels = vec![0; self.values.len()];
        let mut regions = vec![([0; 4], 0)];
        let mut queue = VecDeque::new();
        for i in 0..labels.len() {
            if labels[i] != 0 || self.values[i] <= 0.0 {
                continue;
            }
            let id = regions.len() as u32;
            let mut bounds = [
                i % self.width,
                i / self.width,
                i % self.width,
                i / self.width,
            ];
            let mut count = 0;
            labels[i] = id;
            queue.push_back(i);
            while let Some(at) = queue.pop_front() {
                let x = at % self.width;
                let y = at / self.width;
                count += 1;
                bounds[0] = bounds[0].min(x);
                bounds[1] = bounds[1].min(y);
                bounds[2] = bounds[2].max(x);
                bounds[3] = bounds[3].max(y);
                for yy in y.saturating_sub(1)..=(y + 1).min(self.height - 1) {
                    for xx in x.saturating_sub(1)..=(x + 1).min(self.width - 1) {
                        let j = yy * self.width + xx;
                        if labels[j] == 0 && self.values[j] > 0.0 {
                            labels[j] = id;
                            queue.push_back(j);
                        }
                    }
                }
            }
            regions.push((bounds, count));
        }
        (labels, regions)
    }
}
