//! Intersection with a bottom-filled grid cell, independent of material identity.
pub fn segment_filled_cell(from: [f32; 2], to: [f32; 2], cell: [i32; 2], fill: f32) -> bool {
    if !fill.is_finite() || fill <= 0.0 {
        return false;
    }
    let lo = [cell[0] as f32, cell[1] as f32 + 1.0 - fill.min(1.0)];
    let hi = [cell[0] as f32 + 1.0, cell[1] as f32 + 1.0];
    let mut enter = 0.0f32;
    let mut exit = 1.0f32;
    for axis in 0..2 {
        let d = to[axis] - from[axis];
        if d.abs() < 1e-7 {
            if from[axis] < lo[axis] || from[axis] > hi[axis] {
                return false;
            }
        } else {
            let a = (lo[axis] - from[axis]) / d;
            let b = (hi[axis] - from[axis]) / d;
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    enter <= exit
}
