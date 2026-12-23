//! Local anchor-strength checks. Connectivity alone is not a load-bearing joint.
use crate::{
    fracture::Raster,
    physics::{PX, Physics},
    world::World,
};
use rapier2d::prelude::*;
use std::collections::VecDeque;
fn wood(m: u8) -> bool {
    matches!(m, 8 | 15)
}
/// Graph-distance shells are separating cuts between the base and the crown.
/// Break the most overloaded shell; a broad healthy base stays intact. Work is
/// bounded by one damaged raster. Natural thin joints are only eligible after
/// adjacent wood was actually removed, never just because a tree was spawned.
pub fn break_weak_wood(r: &mut Raster, root: [usize; 2], damage: &[[u16; 2]]) -> Vec<(i32, i32)> {
    if damage.is_empty() {
        return Vec::new();
    }
    if root[0] >= r.width || root[1] >= r.height {
        return Vec::new();
    }
    let row = root[1] * r.width;
    if !wood(r.cells[row + root[0]]) {
        return Vec::new();
    }
    let mut left = root[0];
    let mut right = root[0];
    while left > 0 && wood(r.cells[row + left - 1]) {
        left -= 1;
    }
    while right + 1 < r.width && wood(r.cells[row + right + 1]) {
        right += 1;
    }
    let mut distances = vec![usize::MAX; r.cells.len()];
    let mut queue = VecDeque::new();
    for x in left..=right {
        distances[row + x] = 0;
        queue.push_back(row + x);
    }
    let mut shells = Vec::<usize>::new();
    while let Some(i) = queue.pop_front() {
        let d = distances[i];
        if shells.len() <= d {
            shells.resize(d + 1, 0);
        }
        shells[d] += 1;
        let x = i % r.width;
        let y = i / r.width;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let xx = x as i32 + dx;
            let yy = y as i32 + dy;
            if xx < 0 || yy < 0 || xx >= r.width as i32 || yy >= r.height as i32 {
                continue;
            }
            let j = yy as usize * r.width + xx as usize;
            if wood(r.cells[j]) && distances[j] == usize::MAX {
                distances[j] = d + 1;
                queue.push_back(j);
            }
        }
    }
    let mut weakened = vec![false; shells.len()];
    for &[x, y] in damage {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let xx = x as i32 + dx;
            let yy = y as i32 + dy;
            if xx < 0 || yy < 0 || xx >= r.width as i32 || yy >= r.height as i32 {
                continue;
            }
            let distance = distances[yy as usize * r.width + xx as usize];
            if distance != usize::MAX {
                weakened[distance] = true;
            }
        }
    }
    let mut load = 0;
    let mut worst = None;
    let mut stress = 1.0f32;
    for (d, &width) in shells.iter().enumerate().rev() {
        load += width;
        if width == 0 || !weakened[d] {
            continue;
        }
        // One-pixel ligaments are especially fragile; ordinary joints carry
        // 384 woody pixels per contact. This is a bounded strength heuristic.
        let capacity = if width == 1 { 192.0 } else { 384.0 };
        let ratio = load as f32 / (width as f32 * capacity);
        if ratio > stress {
            stress = ratio;
            worst = Some(d);
        }
    }
    let Some(shell) = worst else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for (i, &d) in distances.iter().enumerate() {
        if d == shell {
            r.cells[i] = 0;
            removed.push(((i % r.width) as i32, (i / r.width) as i32));
        }
    }
    removed
}
impl Physics {
    /// Loaded terrain must provide several contacts for a tall standing tree.
    /// Unknown chunks remain conservative; inactive scenery is left untouched.
    pub fn tree_supported(&self, world: &World, id: u32) -> bool {
        let Some(p) = self.props.iter().find(|p| p.id == id) else {
            return true;
        };
        if !p.physics_enabled || !p.passable {
            return true;
        }
        let (Some(r), Some(root)) = (&p.raster, p.root) else {
            return true;
        };
        if root[0] >= r.width || root[1] >= r.height {
            return false;
        }
        let row = root[1] * r.width;
        if !wood(r.cells[row + root[0]]) {
            return false;
        }
        let mut left = root[0];
        let mut right = root[0];
        while left > 0 && wood(r.cells[row + left - 1]) {
            left -= 1;
        }
        while right + 1 < r.width && wood(r.cells[row + right + 1]) {
            right += 1;
        }
        let required = if p.size[1] < 80.0 {
            1
        } else {
            (p.size[1] * 0.015).ceil().clamp(2.0, 8.0) as usize
        };
        let body = &self.scene.bodies[p.handle];
        let mut contacts = 0;
        let mut pixels = std::collections::HashSet::new();
        for x in left..=right {
            let q = body.position().transform_point(
                Vector::new(
                    x as f32 + 0.5 - r.width as f32 * 0.5,
                    root[1] as f32 + 0.5 - r.height as f32 * 0.5,
                ) / PX,
            ) * PX;
            let xx = q.x.floor() as i32;
            let yy = q.y.floor() as i32;
            for dy in 1..=4 {
                match world.get(xx, yy + dy) {
                    None => return true,
                    Some(m) if m != 0 => {
                        if pixels.insert((xx, yy + dy)) {
                            contacts += 1;
                        }
                        break;
                    }
                    _ => {}
                }
            }
            if contacts >= required {
                return true;
            }
        }
        false
    }
}
