//! Vertical following keeps terrain/footstep noise inside a quiet screen band.
const QUIET_BAND: f32 = 6.0;
const SNAP_DISTANCE: f32 = 120.0;
pub fn origin(camera: [f32; 2]) -> [f32; 2] {
    camera.map(f32::floor)
}
/// Follow large height changes without chasing every subpixel/step underfoot.
/// Camera position is the filter state, so saving/restoring needs no extra data.
pub fn follow_y(current: f32, target: f32, vertical_speed: f32, dt: f32) -> f32 {
    let delta = target - current;
    if delta.abs() > SNAP_DISTANCE {
        return target;
    }
    if delta.abs() <= QUIET_BAND {
        return current;
    }
    let correction = delta - delta.signum() * QUIET_BAND;
    let rate = if vertical_speed > 120.0 {
        20.0
    } else if vertical_speed.abs() > 90.0 {
        14.0
    } else {
        8.0
    };
    current + correction * (1.0 - (-rate * dt.max(0.0)).exp())
}
