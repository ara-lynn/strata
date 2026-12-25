//! Supercover grid traversal: every touched cell, including both sides of a corner.
#[derive(Clone, Copy, Debug)]
pub struct GridHit {
    pub cell: [i32; 2],
    pub point: [f32; 2],
    pub normal: [f32; 2],
}
pub fn trace(
    from: [f32; 2],
    to: [f32; 2],
    mut solid: impl FnMut([i32; 2]) -> bool,
) -> Option<GridHit> {
    if !from.into_iter().chain(to).all(f32::is_finite) {
        return None;
    }
    let delta = [to[0] - from[0], to[1] - from[1]];
    let mut cell = from.map(|v| v.floor() as i32);
    if solid(cell) {
        return Some(GridHit {
            cell,
            point: from,
            normal: [0.0; 2],
        });
    }
    let end = to.map(|v| v.floor() as i32);
    let step = delta.map(|d| {
        if d > 0.0 {
            1
        } else if d < 0.0 {
            -1
        } else {
            0
        }
    });
    let dt = delta.map(|d| {
        if d == 0.0 {
            f32::INFINITY
        } else {
            1.0 / d.abs()
        }
    });
    let mut next = std::array::from_fn::<_, 2, _>(|axis| {
        if step[axis] == 0 {
            f32::INFINITY
        } else {
            ((cell[axis] + i32::from(step[axis] > 0)) as f32 - from[axis]) / delta[axis]
        }
    });
    let test = |c: [i32; 2], t: f32, n: [f32; 2], solid: &mut dyn FnMut([i32; 2]) -> bool| {
        solid(c).then_some(GridHit {
            cell: c,
            point: [from[0] + delta[0] * t, from[1] + delta[1] * t],
            normal: n,
        })
    };
    let limit = cell[0].abs_diff(end[0]) as usize + cell[1].abs_diff(end[1]) as usize + 2;
    for _ in 0..limit {
        let t = next[0].min(next[1]);
        if t > 1.0 || !t.is_finite() {
            break;
        }
        if (next[0] - next[1]).abs() <= 1e-5 {
            let x = [cell[0] + step[0], cell[1]];
            let y = [cell[0], cell[1] + step[1]];
            if let Some(hit) = test(x, t, [-step[0] as f32, 0.0], &mut solid) {
                return Some(hit);
            }
            if let Some(hit) = test(y, t, [0.0, -step[1] as f32], &mut solid) {
                return Some(hit);
            }
            cell = [x[0], y[1]];
            next[0] += dt[0];
            next[1] += dt[1];
            if let Some(hit) = test(cell, t, [-step[0] as f32, -step[1] as f32], &mut solid) {
                return Some(hit);
            }
        } else {
            let axis = usize::from(next[1] < next[0]);
            cell[axis] += step[axis];
            next[axis] += dt[axis];
            let mut n = [0.0; 2];
            n[axis] = -step[axis] as f32;
            if let Some(hit) = test(cell, t, n, &mut solid) {
                return Some(hit);
            }
        }
        if cell == end {
            break;
        }
    }
    None
}
