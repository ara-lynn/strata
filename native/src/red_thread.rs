//! Bounded whip geometry shared by rendering and collision; independent of the atlas.
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub struct RedThread {
    pub origin: [f32; 2],
    pub right: bool,
    pub reach: f32,
    pub age: f32,
    #[serde(default)]
    pub points: Vec<[f32; 2]>,
}
impl RedThread {
    pub const DURATION: f32 = 0.6;
    pub fn new(right: bool, reach: f32) -> Self {
        Self {
            origin: [0.0; 2],
            right,
            reach,
            age: 0.0,
            points: Vec::with_capacity(65),
        }
    }
    pub fn valid(&self) -> bool {
        self.points.len() <= 65
            && self.points.iter().all(|p| {
                p.iter().all(|x| x.is_finite())
                    && (p[0] - self.origin[0]).abs() <= self.reach + 1.0
                    && (p[1] - self.origin[1]).abs() <= 6.0
            })
            && self
                .origin
                .into_iter()
                .chain([self.reach, self.age])
                .all(f32::is_finite)
            && (0.0..=Self::DURATION).contains(&self.age)
            && (16.0..=64.0).contains(&self.reach)
    }
    pub fn update(&mut self, origin: [f32; 2], age: f32, mut solid: impl FnMut([i32; 2]) -> bool) {
        self.origin = origin;
        self.age = age;
        self.points.clear();
        if !(0.16..Self::DURATION).contains(&age) {
            return;
        }
        let extend = ((age - 0.16) / 0.14).clamp(0.0, 1.0);
        let retract = ((Self::DURATION - age) / 0.22).clamp(0.0, 1.0);
        let length = self.reach * extend * retract;
        let side = if self.right { 1.0 } else { -1.0 };
        self.points.push(origin);
        for i in 1..=64 {
            let t = i as f32 / 64.0;
            let bend =
                (t * std::f32::consts::PI).sin() * (t * 8.0 - age * 23.0).sin() * 5.0 * extend;
            let point = [origin[0] + side * length * t, origin[1] + bend];
            let from = *self.points.last().unwrap();
            if let Some(hit) = crate::raycast::trace(from, point, &mut solid) {
                self.points.push([
                    hit.point[0] + hit.normal[0] * 0.05,
                    hit.point[1] + hit.normal[1] * 0.05,
                ]);
                break;
            }
            self.points.push(point);
        }
    }
    pub fn hits(&self, min: [f32; 2], max: [f32; 2]) -> bool {
        self.points.windows(2).any(|s| {
            crate::raycast::trace(s[0], s[1], |q| {
                q[0] as f32 >= min[0]
                    && (q[0] as f32) < max[0]
                    && q[1] as f32 >= min[1]
                    && (q[1] as f32) < max[1]
            })
            .is_some()
        })
    }
    pub fn pixels(&self) -> Vec<[f32; 2]> {
        let mut pixels = Vec::with_capacity(128);
        for s in self.points.windows(2) {
            let d = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
            let steps = d[0].abs().max(d[1].abs()).ceil().max(1.0) as usize;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let p = [(s[0][0] + d[0] * t).floor(), (s[0][1] + d[1] * t).floor()];
                if pixels.last() != Some(&p) {
                    pixels.push(p);
                }
            }
        }
        pixels
    }
}
