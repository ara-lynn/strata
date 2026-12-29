//! Traction-limited horizontal control; the caller supplies surface properties.
pub fn approach(current: f32, target: f32, friction: f32, gravity: f32, dt: f32) -> f32 {
    let change = (friction.max(0.0) * gravity.max(0.0) * dt.max(0.0)).max(0.0);
    current + (target - current).clamp(-change, change)
}
