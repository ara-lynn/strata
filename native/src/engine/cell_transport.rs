//! Inertia-free, bounded cell transport. Materials and occupancy belong to adapters.
use super::flows::FlowSample;

/// One implicit relaxation from a controller's baseline velocity to its medium.
/// No momentum is stored: this is an overdamped cellular adapter, not a fluid solver.
pub fn velocity(base: [f32; 2], medium: FlowSample, rate_dt: f32, limit: f32) -> [f32; 2] {
    let delta = medium.delta_velocity(base, rate_dt);
    std::array::from_fn(|i| (base[i] + delta[i]).clamp(-limit, limit))
}
/// Integrate an external acceleration once before medium relaxation. The
/// caller supplies a fixed timestep; the result still has no retained momentum.
pub fn accelerated_velocity(
    base: [f32; 2],
    acceleration: [f32; 2],
    dt: f32,
    medium: FlowSample,
    rate_dt: f32,
    limit: f32,
) -> [f32; 2] {
    velocity(
        std::array::from_fn(|i| base[i] + acceleration[i] * dt),
        medium,
        rate_dt,
        limit,
    )
}
fn mix(mut n: u32) -> u32 {
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb352d);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846ca68b);
    n ^ (n >> 16)
}
/// Unbiased sub-cell flux without a world-sized residual array. The caller
/// supplies deterministic entropy per cell and fixed tick, and a hard path budget.
pub fn quantize(velocity: [f32; 2], dt: f32, entropy: u32, max_steps: i32) -> [i32; 2] {
    std::array::from_fn(|i| {
        let distance = velocity[i].abs() * dt;
        if !distance.is_finite() || dt <= 0.0 {
            return 0;
        }
        let max_steps = max_steps.max(0);
        let distance = distance.min(max_steps as f32);
        let phase = (mix(entropy ^ (i as u32).wrapping_mul(0x9e3779b9)) >> 8) as f32 / 16777216.0;
        let steps = distance.floor() as i32 + i32::from(phase < distance.fract());
        steps.clamp(0, max_steps) * if velocity[i] < 0.0 { -1 } else { 1 }
    })
}
/// Follow the entire supercover, including both sides of a corner. Stop in the
/// last reachable cell before a blocker. No intermediate occupancy is mutated.
pub fn reachable(offset: [i32; 2], mut open: impl FnMut([i32; 2]) -> bool) -> [i32; 2] {
    let from = [0.5; 2];
    let to = offset.map(|v| v as f32 + 0.5);
    let hit = super::grid_traversal::trace(from, to, |p| p != [0; 2] && !open(p));
    hit.map_or(offset, |h| {
        std::array::from_fn(|i| (h.point[i] - offset[i].signum() as f32 * 0.001).floor() as i32)
    })
}

/// A blocked normal component must not suppress tangential flow along a floor
/// or wall. Every candidate still follows its own complete supercover.
pub fn advance(offset: [i32; 2], mut open: impl FnMut([i32; 2]) -> bool) -> [i32; 2] {
    let mut reached = reachable(offset, &mut open);
    if reached == offset || offset[0] == 0 || offset[1] == 0 {
        return reached;
    }
    for axis in 0..2 {
        let mut remaining = [0; 2];
        remaining[axis] = offset[axis] - reached[axis];
        if remaining[axis] != 0 {
            let step = reachable(remaining, |p| open([reached[0] + p[0], reached[1] + p[1]]));
            reached[0] += step[0];
            reached[1] += step[1];
        }
    }
    reached
}
