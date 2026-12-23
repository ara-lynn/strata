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
    let blocked = |xx: i32, yy: i32| {
        world.solid(xx, yy) || physics.point_solid(xx as f32 + 0.5, yy as f32 + 0.5)
    };
    let embedded = world.get(x, y).is_some_and(|m| m != 0) || physics.point_solid(px, py);
    let noise = Noise(world.terrain.seed);
    let mut best = None;
    let mut score = f32::MAX;
    for dy in -5i32..=2 {
        for dx in -3i32..=3 {
            if embedded && dy > 0 {
                continue;
            }
            let xx = x + dx;
            let yy = y + dy;
            if world.get(xx, yy) != Some(0) || physics.point_solid(xx as f32 + 0.5, yy as f32 + 0.5)
            {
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
            if mat != 7
                && world
                    .get(xx, yy + 1)
                    .is_some_and(|m| matches!(m, 3 | 4 | 5 | 7 | 8 | 11 | 17))
                && [-1, 1].iter().any(|side| {
                    (0..=3).all(|d| {
                        world.get(xx + side, yy + d) == Some(0)
                            && !physics.point_solid((xx + side) as f32 + 0.5, (yy + d) as f32 + 0.5)
                    })
                })
            {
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
            let value = dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25
                + (noise.hash(xx, yy ^ (tick as i32)) % 101) as f32 * 0.001;
            if value < score {
                score = value;
                best = Some((xx, yy));
            }
        }
    }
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
    let limit = if touched {
        1
    } else {
        match mat {
            3 | 11 => 1,
            4 => 2,
            5 | 8 | 17 => 2,
            7 => 3,
            _ => return None,
        }
    };
    if !matches!(mat, 3 | 4 | 5 | 7 | 8 | 11 | 17) {
        return None;
    }
    for side in [parity, -parity] {
        if (0..=limit).all(|d| {
            world.get(x + side, y + d) == Some(0)
                && !physics.point_solid((x + side) as f32 + 0.5, (y + d) as f32 + 0.5)
        }) {
            return Some(side);
        }
    }
    None
}
