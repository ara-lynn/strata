//! Local heat transfer across object boundaries. A bounded number of sites can
//! ignite per pass; structural combustion still advances pixel by pixel.
use crate::{
    fire::Fuel,
    grass::Grass,
    physics::{BodyKind, PX, Physics, Prop},
    world::World,
};
use std::collections::HashSet;
fn near(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = (b[1] - a[1]) * if b[1] < a[1] { 0.65 } else { 1.0 };
    dx * dx + dy * dy
}
fn dry(world: &World, p: [f32; 2]) -> bool {
    let x = p[0].floor() as i32;
    let y = p[1].floor() as i32;
    let (key, i) = World::location(x, y);
    world.get(x, y) == Some(0)
        && world
            .chunks
            .get(&key)
            .is_some_and(|c| c.water_on_gpu || c.water[i] < 0.15)
}
fn clear(
    world: &World,
    physics: &Physics,
    a: [f32; 2],
    b: [f32; 2],
    target: Option<&Prop>,
) -> bool {
    let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) * 1.5).ceil() as i32;
    (1..steps).all(|i| {
        let t = i as f32 / steps as f32;
        let x = a[0] + (b[0] - a[0]) * t;
        let y = a[1] + (b[1] - a[1]) * t;
        !world.solid(x.floor() as i32, y.floor() as i32)
            && (!physics.point_solid(x, y)
                || target.is_some_and(|p| physics.fuel_at_prop(p, x, y, true).is_some()))
    })
}
pub(crate) fn neighbors(
    world: &World,
    physics: &Physics,
    grass: Option<&Grass>,
    emitters: &[(Fuel, [f32; 2], f32, f32)],
    burning: &HashSet<Fuel>,
    clock: u64,
) -> Vec<(Fuel, f32, f32)> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut cells = HashSet::new();
    let mut checks = 0;
    if emitters.is_empty() {
        return result;
    }
    let start = (clock as usize / 6) % emitters.len();
    for &(origin, source, age, energy) in emitters
        .iter()
        .cycle()
        .skip(start)
        .take(emitters.len().min(64))
    {
        let object = match origin {
            Fuel::Body(id, _, _) => id,
            _ => 0,
        };
        if !cells.insert((
            object,
            (source[0] / 8.0).floor() as i32,
            (source[1] / 8.0).floor() as i32,
        )) {
            continue;
        }
        for p in &physics.props {
            if result.len() >= 16 {
                return result;
            }
            if !p.destructible
                || object == p.id
                || visited.contains(&p.id)
                || matches!(
                    p.kind,
                    BodyKind::Rock
                        | BodyKind::Outcrop
                        | BodyKind::StoneFragment
                        | BodyKind::Stalactite
                )
            {
                continue;
            }
            let body = &physics.scene.bodies[p.handle];
            let centre = body.translation() * PX;
            let extent = p.size[0].hypot(p.size[1]) * 0.5
                + p.skeleton.as_ref().map_or(0.0, |s| s.displacement_extent())
                + 15.0;
            if (centre.x - source[0]).abs() > extent || (centre.y - source[1]).abs() > extent {
                continue;
            }
            let mut best = None;
            let mut distance = 81.0;
            // World-space samples include inverse bone/canopy deformation.
            for dy in (-12..=8).step_by(2) {
                for dx in (-8..=8).step_by(2) {
                    if checks >= 8192 {
                        return result;
                    }
                    checks += 1;
                    let pos = [source[0] + dx as f32, source[1] + dy as f32];
                    let d = near(source, pos);
                    if d >= distance || !dry(world, pos) {
                        continue;
                    }
                    if let Some((id, x, y)) = physics.fuel_at_prop(p, pos[0], pos[1], true) {
                        let fuel = Fuel::Body(id, x, y);
                        if !burning.contains(&fuel) {
                            distance = d;
                            best = Some((fuel, pos));
                        }
                    }
                }
            }
            if let Some((fuel, pos)) = best
                && clear(world, physics, source, pos, Some(p))
            {
                result.push((fuel, age, energy));
                visited.insert(p.id);
            }
        }
        for dy in -8..=4 {
            for dx in -8..=8 {
                if result.len() >= 16 {
                    return result;
                }
                let x = source[0].floor() as i32 + dx;
                let y = source[1].floor() as i32 + dy;
                if !world.get(x, y).is_some_and(|m| matches!(m, 8 | 17)) {
                    continue;
                }
                let fuel = Fuel::Terrain(x, y);
                let pos = [x as f32 + 0.5, y as f32 - 0.6];
                if fuel != origin
                    && !burning.contains(&fuel)
                    && !result.iter().any(|(f, _, _)| *f == fuel)
                    && near(source, pos) < 81.0
                    && dry(world, pos)
                    && clear(world, physics, source, pos, None)
                {
                    result.push((fuel, age, energy));
                }
            }
        }
        if let Some(grass) = grass {
            let start = grass
                .roots
                .partition_point(|r| (r.0 as f32) < source[0] - 25.0);
            for &(x, y) in &grass.roots[start..] {
                if x as f32 > source[0] + 25.0 {
                    break;
                }
                if result.len() >= 16 {
                    return result;
                }
                let fuel = Fuel::Terrain(x, y);
                if fuel == origin
                    || burning.contains(&fuel)
                    || result.iter().any(|(f, _, _)| *f == fuel)
                    || world.get(x, y) != Some(12)
                    || world.get(x, y - 1) != Some(0)
                {
                    continue;
                }
                if grass.fuel_points(x, y).iter().any(|&pos| {
                    near(source, pos) < 81.0
                        && dry(world, pos)
                        && clear(world, physics, source, pos, None)
                }) {
                    result.push((fuel, age, energy));
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spread_does_not_read_a_gpu_owned_checkpoint_as_live_water() {
        let mut world = World::new(137);
        world.bootstrap(10, 10);
        world.set(10, 10, 0);
        let (key, i) = World::location(10, 10);
        for water in [0.0, 1.0] {
            let c = world.chunks.get_mut(&key).unwrap();
            c.water[i] = water;
            c.water_on_gpu = true;
            assert!(dry(&world, [10.5, 10.5]));
        }
        world.chunks.get_mut(&key).unwrap().water_on_gpu = false;
        assert!(!dry(&world, [10.5, 10.5]));
    }
}
