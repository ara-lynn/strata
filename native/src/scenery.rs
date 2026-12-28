//! Passable ceiling formations with physical release and impact shattering.
use crate::{
    fracture::{Raster, Voxel},
    noise::Noise,
    physics::{BodyKind, MAX_BODIES, PX, Physics},
    world::{Key, World},
};
use std::collections::HashSet;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Formation {
    pub id: u32,
    pub root: [i32; 2],
    speed: f32,
}
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Scenery {
    pub lamps: Vec<u32>,
    visited: HashSet<Key>,
    pub formations: Vec<Formation>,
    rock_sectors: HashSet<i32>,
}
pub fn stalactite(x: i32, y: i32, height: i32, width: i32, seed: u32) -> Raster {
    let n = Noise(seed);
    let mut cells = Vec::new();
    for dy in 0..height {
        let r = ((1.0 - dy as f32 / height as f32) * width as f32 * 0.5).max(0.5);
        let curve = (dy as f32 * 0.12).sin();
        for dx in -width..=width {
            if (dx as f32 - curve).abs() < r + (n.hash(dx, dy) % 3) as f32 * 0.2 {
                cells.push(Voxel {
                    x: x + dx,
                    y: y + dy,
                    mat: 2,
                });
            }
        }
    }
    Raster::from_full_voxels(&cells).unwrap()
}
impl Scenery {
    pub fn add_lamp(&mut self, physics: &mut Physics, x: i32, y: i32) -> Option<u32> {
        let v = (0..7)
            .flat_map(|dy| {
                (0..3).map(move |dx| Voxel {
                    x: x + dx - 1,
                    y: y + dy - 3,
                    mat: 8,
                })
            })
            .collect::<Vec<_>>();
        let id = physics.spawn_raster(Raster::from_full_voxels(&v)?)?;
        self.lamps.push(id);
        physics.configure_glow(
            id,
            crate::catalog::get()
                .preset(crate::editor::Asset::Lamp, None)
                .glow,
        );
        Some(id)
    }
    pub fn light_data(&self, physics: &Physics, camera: [f32; 2]) -> Vec<[f32; 8]> {
        self.lamps
            .iter()
            .filter_map(|id| {
                let p = physics.props.iter().find(|p| p.id == *id)?;
                let t = physics.scene.bodies[p.handle].translation() * PX;
                let color = if p.glow.intensity > 0.0 {
                    p.glow.gpu()
                } else {
                    [1.0, 0.64, 0.23, 0.0]
                };
                ((t.x - camera[0]).abs() < 560.0 && (t.y - camera[1]).abs() < 460.0).then_some([
                    t.x,
                    t.y - 5.0,
                    78.0,
                    2.8,
                    color[0],
                    color[1],
                    color[2],
                    1.0,
                ])
            })
            .take(16)
            .collect()
    }
    pub fn populate(&mut self, world: &mut World, physics: &mut Physics, camera: [f32; 2]) {
        crate::outcrops::populate(world, physics, camera, &mut self.rock_sectors);
        self.lamps.retain(|id| physics.has_prop(*id));
        let cx = (camera[0] as i32).div_euclid(128);
        let cy = (camera[1] as i32).div_euclid(128);
        let n = Noise(world.terrain.seed ^ 0xc451);
        let mut made = 0;
        for y in cy..=cy + 2 {
            for x in cx..=cx + 3 {
                let key = (x, y);
                if made >= 1
                    || physics.props.len() >= MAX_BODIES
                    || self.visited.contains(&key)
                    || !world.chunks.contains_key(&key)
                {
                    continue;
                }
                self.visited.insert(key);
                if self.lamps.len() < 128 && n.hash(x, y).is_multiple_of(3) {
                    'floor: for lx in (12..116).step_by(23) {
                        let wx = x * 128 + lx;
                        for ly in 8..128 {
                            let wy = y * 128 + ly;
                            if wy > world.terrain.surface(wx) + 90
                                && world.get(wx, wy).is_some_and(|m| matches!(m, 2 | 6))
                                && (1..9).all(|dy| world.get(wx, wy - dy) == Some(0))
                            {
                                self.add_lamp(physics, wx, wy - 4);
                                break 'floor;
                            }
                        }
                    }
                }

                let mut found = None;
                for lx in (8..120).step_by(19) {
                    let wx = x * 128 + lx;
                    for ly in 1..120 {
                        let wy = y * 128 + ly;
                        if wy < world.terrain.surface(wx) + 70 || !n.hash(wx, wy).is_multiple_of(5)
                        {
                            continue;
                        }
                        if world.get(wx, wy) == Some(0)
                            && world.get(wx, wy - 1).is_some_and(|m| matches!(m, 2 | 6))
                            && (0..32).all(|d| world.get(wx, wy + d) == Some(0))
                        {
                            found = Some((wx, wy));
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
                if let Some((wx, wy)) = found {
                    let height = 13 + (n.hash(wx, wy) % 19) as i32;
                    let r = stalactite(wx, wy, height, 5 + (n.hash(wx, wy + 1) % 7) as i32, n.0);
                    if let Some(id) = physics.make_formation(r) {
                        self.formations.push(Formation {
                            id,
                            root: [wx, wy],
                            speed: 0.0,
                        });
                        made += 1;
                    }
                }
            }
        }
    }
    pub fn step(&mut self, world: &mut World, physics: &mut Physics, camera: [f32; 2]) {
        self.populate(world, physics, camera);
        crate::outcrops::release_unsupported(world, physics, camera);
        for f in &self.formations {
            if world.get(f.root[0], f.root[1] - 1) == Some(0) {
                physics.uproot(f.id);
            }
        }
    }
    pub fn after_physics(&mut self, physics: &mut Physics) {
        self.formations.retain_mut(|f| {
            let Some(p) = physics.props.iter().find(|p| p.id == f.id) else {
                return false;
            };
            let b = &physics.scene.bodies[p.handle];
            if p.kind != BodyKind::Stalactite {
                return false;
            }
            if !b.is_enabled() || p.passable {
                return true;
            }
            let speed = b.linvel().y * PX;
            if f.speed > 70.0 && speed < f.speed * 0.35 {
                physics.shatter_formation(f.id);
                return false;
            }
            f.speed = speed;
            true
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Input, Simulation};
    #[test]
    fn ceiling_formation_is_passable_then_shatters_on_impact_without_losing_stone() {
        let mut s = Simulation::new(137);
        s.world.chunks.clear();
        for cy in 0..3 {
            for cx in 0..4 {
                s.world
                    .chunks
                    .insert((cx, cy), s.world.terrain.generate(cx, cy));
            }
        }
        s.physics = Physics::new(30.0, 100.0);
        s.teleport(30.0, 100.0);
        s.camera = [0.0, 0.0];
        s.free_camera = true;
        s.weather.enabled = false;
        for x in 0..512 {
            s.world.set(x, 150, 2);
            // A real ceiling: the old isolated support pixel is now correctly debris.
            s.world.set(x, 39, 2);
        }
        let r = stalactite(80, 40, 26, 10, 13);
        let count = r.count();
        let id = s.physics.make_formation(r).unwrap();
        assert!(!s.physics.point_actor_solid(80.0, 50.0));
        s.scenery.formations.push(Formation {
            id,
            root: [80, 40],
            speed: 0.0,
        });
        s.physics.uproot(id);
        for _ in 0..75 {
            s.step(&Input::default(), [80.0, 40.0], 1.0 / 60.0);
        }
        assert!(!s.physics.props.iter().any(|p| p.id == id));
        let gravel = s.grains.iter().filter(|g| g.mat == 4).count()
            + s.world
                .chunks
                .values()
                .flat_map(|c| &c.cells)
                .filter(|&&m| m == 4)
                .count();
        assert_eq!(gravel, count);
    }
    #[test]
    fn lamps_follow_their_physical_body_and_survive_save() {
        let mut s = Simulation::new(137);
        let x = s.player.x as i32 + 15;
        let y = s.player.y as i32;
        let id = s.scenery.add_lamp(&mut s.physics, x, y).unwrap();
        let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
        let before = s.scenery.light_data(&s.physics, s.camera)[0];
        let position = s.physics.scene.bodies[h].translation();
        s.physics.scene.bodies[h].set_translation(
            position + rapier2d::prelude::Vector::new(10.0 / PX, 0.0),
            true,
        );
        let after = s.scenery.light_data(&s.physics, s.camera)[0];
        assert!((after[0] - before[0] - 10.0).abs() < 0.01);
        let restored = crate::save::Snapshot::capture(&s)
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(restored.scenery.lamps, vec![id]);
    }
}
