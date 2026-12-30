//! Bounded spring acceleration in caller units. No game identity or world queries.
pub fn acceleration(
    error: [f32; 2],
    velocity: [f32; 2],
    stiffness: f32,
    damping: f32,
    limit: f32,
) -> [f32; 2] {
    let a = [
        error[0] * stiffness - velocity[0] * damping,
        error[1] * stiffness - velocity[1] * damping,
    ];
    let scale = (limit / a[0].hypot(a[1]).max(0.001)).min(1.0);
    [a[0] * scale, a[1] * scale]
}
