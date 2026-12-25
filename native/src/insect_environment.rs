//! Real deformed canopies as rain refuges; bounded gas feedback drives combustion.
use crate::{
    fire::{FireSource, FireSystem},
    insects::Insects,
    physics::{BodyKind, PX, Physics},
    weather::Weather,
    world::World,
};
#[derive(Clone)]
pub struct Shelter {
    pub position: [f32; 2],
}
#[derive(Clone, Copy)]
pub struct Exposure {
    pub position: [f32; 2],
    pub heat: f32,
    pub water: f32,
    pub tick: u64,
}
impl Insects {
    pub fn feedback(&mut self, id: u32, position: [f32; 2], heat: f32, water: f32, tick: u64) {
        if position
            .into_iter()
            .chain([heat, water])
            .all(f32::is_finite)
        {
            self.exposure.insert(
                id,
                Exposure {
                    position,
                    heat,
                    water,
                    tick,
                },
            );
        }
    }
    fn canopy_targets(&mut self, physics: &Physics, world: &World, camera: [f32; 2], wind: f32) {
        self.shelters.clear();
        for p in &physics.props {
            if p.kind != BodyKind::Tree {
                continue;
            }
            let Some(r) = &p.raster else {
                continue;
            };
            let body = &physics.scene.bodies[p.handle];
            let centre = body.translation() * PX;
            if centre.x + p.size[0] < camera[0] - 200.0
                || centre.x - p.size[0] > camera[0] + 600.0
                || centre.y + p.size[1] < camera[1] - 100.0
                || centre.y - p.size[1] > camera[1] + 400.0
            {
                continue;
            }
            let angle = body.rotation().angle();
            let (sin, cos) = angle.sin_cos();
            for x in (3..r.width.saturating_sub(3)).step_by((r.width / 8).max(4)) {
                let mut leaf = None;
                for y in (4..r.height.saturating_sub(6)).rev().step_by(3) {
                    let dense = [(x, y), (x - 3, y - 3), (x + 3, y - 3), (x, y - 4)]
                        .into_iter()
                        .filter(|&(xx, yy)| matches!(r.cells[yy * r.width + xx], 14 | 15))
                        .count();
                    if dense >= 3
                        && r.cells[y * r.width + x] == 14
                        && r.cells[(y + 4) * r.width + x] == 0
                    {
                        leaf = Some(y);
                        break;
                    }
                }
                let Some(y) = leaf else {
                    continue;
                };
                let mut local = [
                    x as f32 + 0.5 - r.width as f32 * 0.5,
                    y as f32 + 0.5 - r.height as f32 * 0.5,
                ];
                let brush = crate::branches::foliage_offset(local, p.foliage);
                local[0] += brush[0];
                local[1] += brush[1];
                local = p.bend(local);
                let position = [
                    centre.x + local[0] * cos - local[1] * sin + wind.clamp(-60.0, 60.0) / 32.0,
                    centre.y + local[0] * sin + local[1] * cos + 5.0,
                ];
                if !world.solid(position[0] as i32, position[1] as i32) {
                    self.shelters.push(Shelter { position });
                }
                if self.shelters.len() >= 128 {
                    return;
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn conditions(
        &mut self,
        world: &World,
        physics: &Physics,
        weather: &Weather,
        fire: &mut FireSystem,
        camera: [f32; 2],
        wind: f32,
        tick: u64,
        dt: f32,
    ) {
        let refresh = self.shelter_tick == 0 || tick.saturating_sub(self.shelter_tick) >= 12;
        if refresh {
            self.canopy_targets(physics, world, camera, wind);
            self.shelter_tick = tick.max(1);
        }
        self.ashes.clear();
        self.probes.clear();
        self.exposure
            .retain(|_, s| tick.saturating_sub(s.tick) <= 8);
        let config = &crate::catalog::get().insects;
        self.flame_sources.clear();
        self.entities.retain_mut(|e| {
            if !e.visible(camera, 48.0) {
                e.burning = 0.0;
                e.heat = 0.0;
                return true;
            }
            let was_raining = e.raining;
            e.raining = weather.raining_at(world, e.position);
            if !e.raining {
                e.shelter = None;
            } else if refresh || !was_raining || e.shelter.is_none() {
                let mut nearest: [Option<(f32, [f32; 2])>; 4] = [None; 4];
                for s in &self.shelters {
                    let d = (s.position[0] - e.position[0]).hypot(s.position[1] - e.position[1]);
                    if d >= config.species(e.kind).shelter_radius {
                        continue;
                    }
                    let mut candidate = Some((d, s.position));
                    for place in &mut nearest {
                        if candidate.is_some_and(|c| place.is_none_or(|p| c.0 < p.0)) {
                            std::mem::swap(place, &mut candidate);
                        }
                        if candidate.is_none() {
                            break;
                        }
                    }
                }
                e.shelter = nearest.into_iter().flatten().find_map(|(_, p)| {
                    crate::raycast::trace(e.position, p, |q| world.solid(q[0], q[1]))
                        .is_none()
                        .then_some(p)
                });
            }
            e.sheltered = e
                .shelter
                .is_some_and(|p| (p[0] - e.position[0]).hypot(p[1] - e.position[1]) < 7.0);
            let sample = self.exposure.get(&e.id).filter(|s| {
                (s.position[0] - e.position[0]).hypot(s.position[1] - e.position[1]) < 12.0
            });
            let water = sample.map_or(0.0, |s| s.water);
            let mut heat = sample.map_or(0.0, |s| s.heat);
            for s in &fire.sources {
                if s.position[3] <= 0.6 {
                    continue;
                }
                let d = (e.position[0] - s.position[0]).hypot(e.position[1] - s.position[1]);
                if d < s.position[2] + 1.5
                    && crate::raycast::trace(e.position, [s.position[0], s.position[1]], |q| {
                        world.solid(q[0], q[1])
                    })
                    .is_none()
                {
                    heat = heat.max(s.position[3]);
                }
            }
            let wet = water > 0.15;
            let exposed = e.raining && !e.sheltered;
            if e.burning > 0.0 {
                if wet || exposed && heat < 0.65 {
                    e.burning = 0.0;
                    e.heat = 0.0;
                } else {
                    e.burning = (e.burning - dt).max(0.0);
                    if e.burning <= 0.0 {
                        self.ashes.push(e.position);
                        return false;
                    }
                }
            } else if !wet && (!exposed || heat > 0.65) {
                e.heat = (e.heat + (heat.max(0.0) - 0.15) * dt).clamp(0.0, 1.0);
                if e.heat > 0.035 {
                    e.burning = config.species(e.kind).burn_seconds;
                    e.pursuit = 0.0;
                    e.heat = 0.0;
                }
            } else {
                e.heat = 0.0;
            }
            if e.burning > 0.0 && self.flame_sources.len() < 16 {
                self.flame_sources.push(FireSource {
                    position: [e.position[0], e.position[1], 1.8, 0.45],
                    flow: [e.velocity[0] * 0.1, -12.0, 0.0, 0.0],
                });
            }
            true
        });
        let room = 256usize.saturating_sub(fire.sources.len());
        fire.sources
            .extend(self.flame_sources.iter().copied().take(room));
        let count = self.entities.len();
        for offset in 0..count {
            let e = &self.entities[(self.probe_cursor + offset) % count];
            if e.visible(camera, 48.0) {
                self.probes.push([
                    e.position[0].floor() as i32,
                    e.position[1].floor() as i32,
                    e.id as i32,
                    5,
                ]);
            }
            if self.probes.len() >= 128 {
                break;
            }
        }
        self.probe_cursor = (self.probe_cursor + self.probes.len().max(1)) % count.max(1);
    }
}
