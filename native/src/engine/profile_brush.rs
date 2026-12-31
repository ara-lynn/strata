//! A bounded brush for sorted height-profile knots, independent of world/material data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Set,
    Raise,
    Lower,
    Smooth,
}
pub fn apply(
    points: &mut [[i32; 2]],
    center: [i32; 2],
    radius: i32,
    strength: i32,
    operation: Operation,
    max_y: i32,
) -> bool {
    let radius = radius.max(1);
    let first = points.partition_point(|p| p[0] < center[0] - radius);
    let end = points.partition_point(|p| p[0] <= center[0] + radius);
    let mut changes = Vec::with_capacity(end - first);
    for i in first..end {
        let falloff = 1.0 - (points[i][0] - center[0]).abs() as f32 / radius as f32;
        let weight = falloff * falloff * (3.0 - 2.0 * falloff);
        let old = points[i][1];
        let target = match operation {
            Operation::Set => center[1],
            Operation::Raise => old - strength.max(1),
            Operation::Lower => old + strength.max(1),
            Operation::Smooth => {
                let lo = i.saturating_sub(2);
                let hi = (i + 3).min(points.len());
                (points[lo..hi].iter().map(|p| p[1] as i64).sum::<i64>() / (hi - lo) as i64) as i32
            }
        };
        let value = (old as f32 + (target - old) as f32 * weight).round() as i32;
        if value.clamp(0, max_y) != old {
            changes.push((i, value.clamp(0, max_y)));
        }
    }
    let changed = !changes.is_empty();
    for (i, value) in changes {
        points[i][1] = value;
    }
    changed
}
