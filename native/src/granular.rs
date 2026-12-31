//! Local, supported deposition: loose grains cannot form floating strings.
use crate::{noise::Noise, particle_contacts::SolidQuery, world::World};
#[inline]
pub fn deposit(
    world: &mut World,
    physics: &impl SolidQuery,
    position: [f32; 2],
    mat: u8,
    tick: u64,
) -> bool {
    let placed = deposit_search(world, physics, position, mat, tick);
    #[cfg(test)]
    deposit_checks::observe_attempt(world, physics, position, placed);
    placed
}
struct EmptyContacts;
impl SolidQuery for EmptyContacts {
    fn point_solid(&self, _x: f32, _y: f32) -> bool {
        false
    }
    fn cell_overlap(&self, _x: i32, _y: i32) -> bool {
        false
    }
}
struct MemoContacts<'a, Q> {
    query: &'a Q,
    memo: crate::engine::cell_memo::CellMemo,
}
impl<Q: SolidQuery> SolidQuery for MemoContacts<'_, Q> {
    fn point_solid(&self, x: f32, y: f32) -> bool {
        self.query.point_solid(x, y)
    }
    fn cell_overlap(&self, x: i32, y: i32) -> bool {
        self.memo
            .get_or_query(x, y, || self.query.cell_overlap(x, y))
    }
}
#[inline(never)]
fn world_support_in_window(world: &World, x: i32, y: i32) -> bool {
    let mut row = [0; 9];
    (y - 6..=y + 3).rev().any(|yy| {
        world.material_row(x - 4, yy, &mut row, 2);
        row.into_iter().any(crate::reactive_liquids::solid_material)
    })
}
fn deposit_search(
    world: &mut World,
    physics: &impl SolidQuery,
    position: [f32; 2],
    mat: u8,
    tick: u64,
) -> bool {
    let x = position[0].floor() as i32;
    let y = position[1].floor() as i32;
    if world
        .get(x, y)
        .is_some_and(crate::reactive_liquids::solid_material)
    {
        return deposit_ranked(world, physics, position, mat, tick);
    }
    let depth = i32::from(crate::catalog::get().material(mat).slump_depth).max(1);
    if !physics.may_overlap_cells([x - 4, y - 5], [x + 4, y + 2 + depth]) {
        if !world.solid(x, y + 1) && !world_support_in_window(world, x, y) {
            return false;
        }
        deposit_ranked(world, &EmptyContacts, position, mat, tick)
    } else {
        let query = MemoContacts {
            query: physics,
            memo: crate::engine::cell_memo::CellMemo::new([x - 4, y - 5]),
        };
        deposit_ranked(world, &query, position, mat, tick)
    }
}
fn deposit_ranked(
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
    let catalog_lease = crate::catalog::get();
    let material = catalog_lease.material(mat);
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
