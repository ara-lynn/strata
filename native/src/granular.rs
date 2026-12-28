//! Local, supported deposition: loose grains cannot form floating strings.
use crate::{noise::Noise, particle_contacts::SolidQuery, world::World};
pub fn deposit(
    world: &mut World,
    physics: &impl SolidQuery,
    position: [f32; 2],
    mat: u8,
    tick: u64,
) -> bool {
    let [px, py] = position;
    let x = px.floor() as i32;
    let y = py.floor() as i32;
    let blocked = |xx: i32, yy: i32| world.solid(xx, yy) || physics.cell_overlap(xx, yy);
    let embedded = world
        .get(x, y)
        .is_some_and(crate::reactive_liquids::solid_material)
        || physics.cell_overlap(x, y);
    let noise = Noise(world.terrain.seed);
    let mut minimum = crate::engine::ranked_search::Minimum::new();
    for dy in (-5i32..=2).rev() {
        if embedded && dy > 0 {
            continue;
        }
        for dx in [0i32, -1, 1, -2, 2, -3, 3] {
            let ordinal = ((dy + 5) * 7 + dx + 3) as usize;
            // No incumbent means no pruning: defer ranking until a valid site exists.
            let pending = if minimum.is_empty() {
                None
            } else {
                let base = dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25;
                if !minimum.can_improve(base, ordinal) {
                    continue;
                }
                let value =
                    base + (noise.hash(x + dx, (y + dy) ^ tick as i32) % 101) as f32 * 0.001;
                if !minimum.can_improve(value, ordinal) {
                    continue;
                }
                Some(value)
            };
            let xx = x + dx;
            let yy = y + dy;
            if world.get(xx, yy) != Some(0) || physics.cell_overlap(xx, yy) {
                continue;
            }
            let supported = blocked(xx, yy + 1);
            let bonded = mat == 7
                && [(-1, 0), (1, 0), (0, -1)]
                    .iter()
                    .filter(|&&(a, b)| {
                        world
                            .get(xx + a, yy + b)
                            .is_some_and(|m| matches!(m, 1 | 2 | 6 | 10))
                    })
                    .count()
                    >= 2;
            if !supported && !bonded {
                continue;
            }
            // A deposited cell must satisfy the same repose rule as the next
            // cellular tick; otherwise it turns into a grain and deposits forever.
            if mat != 7 && downhill(world, physics, xx, yy, mat, false, 1).is_some() {
                continue;
            }
            let steps = ((dx.abs() + dy.abs()) * 2).max(1);
            let mut reachable = true;
            let mut escaped = !embedded;
            for n in 1..steps {
                let t = n as f32 / steps as f32;
                let a = (px + (xx as f32 + 0.5 - px) * t).floor() as i32;
                let b = (py + (yy as f32 + 0.5 - py) * t).floor() as i32;
                if blocked(a, b) {
                    if escaped {
                        reachable = false;
                        break;
                    }
                } else {
                    escaped = true;
                }
            }
            if !reachable {
                continue;
            }
            let value = pending.unwrap_or_else(|| {
                dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25
                    + (noise.hash(xx, yy ^ tick as i32) % 101) as f32 * 0.001
            });
            minimum.offer(value, ordinal, (xx, yy));
        }
    }
    let best = minimum.get();
    if let Some((x, y)) = best {
        world.set(x, y, mat)
    } else {
        false
    }
}

/// Yield at an exposed steep edge, even when a single cell still supports it.
/// Cohesive geological layers are deliberately excluded.
pub fn downhill(
    world: &World,
    physics: &impl SolidQuery,
    x: i32,
    y: i32,
    mat: u8,
    touched: bool,
    parity: i32,
) -> Option<i32> {
    let material = crate::catalog::get().material(mat);
    if !material.loose {
        return None;
    }
    let limit = if touched {
        1
    } else {
        material.slump_depth as i32
    };
    for side in [parity, -parity] {
        if (0..=limit).all(|d| {
            world.get(x + side, y + d) == Some(0) && !physics.cell_overlap(x + side, y + d)
        }) {
            return Some(side);
        }
    }
    None
}

#[cfg(test)]
#[path = "deposit_checks.rs"]
mod deposit_checks;
