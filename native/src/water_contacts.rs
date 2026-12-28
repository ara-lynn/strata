//! Shared sparse authoritative water contacts for navigation and snow.
use crate::{
    engine::contact_patch::{Atlas, Packet},
    world::World,
};
pub const MAX_PROBES: usize = 2048;
#[derive(Default)]
pub struct WaterContacts {
    pub probes: Vec<[i32; 4]>,
    atlas: Atlas,
    tick: Option<u64>,
    gpu_possible: Option<bool>,
}
pub fn encode_fill(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v <= 1.0 {
        (v * 24.0).ceil() as u8
    } else {
        24 + (v.min(8.0) - 1.0).ceil() as u8
    }
}
pub fn decode_fill(v: u8) -> f32 {
    if v <= 24 {
        f32::from(v) / 24.0
    } else {
        f32::from(v - 23)
    }
}
impl WaterContacts {
    pub fn begin(&mut self, tick: u64) {
        if self.tick != Some(tick) {
            self.probes.clear();
            self.tick = Some(tick);
        }
    }
    pub fn set_gpu_possible(&mut self, v: bool) {
        self.gpu_possible = Some(v);
    }
    pub fn region_possible(&self, world: &World, camera: [f32; 2]) -> bool {
        if self.gpu_possible != Some(false) {
            return true;
        }
        let x = (camera[0] as i32).div_euclid(128);
        let y = (camera[1] as i32).div_euclid(128);
        (y - 1..=y + 3).any(|cy| {
            (x - 1..=x + 4).any(|cx| {
                world
                    .chunks
                    .get(&(cx, cy))
                    .is_some_and(|c| !c.water_on_gpu && c.water.iter().any(|&v| v > 0.0))
            })
        })
    }
    pub fn sample(&mut self, world: &World, cell: [i32; 2], tick: u64) -> Option<f32> {
        let (key, i) = World::location(cell[0], cell[1]);
        let c = world.chunks.get(&key)?;
        if !c.water_on_gpu {
            return Some(c.water[i]);
        }
        if self.gpu_possible == Some(false) {
            return Some(0.0);
        }
        let patch = cell.map(|v| v.div_euclid(4));
        let index = (cell[1].rem_euclid(4) * 4 + cell[0].rem_euclid(4)) as usize;
        let value = self
            .atlas
            .get(patch, tick, 6)
            .and_then(|p| p.level(index))
            .map(decode_fill);
        // Refresh before expiration so continuous motion does not wait every six ticks.
        if self.atlas.get(patch, tick, 3).is_none()
            && self.probes.len() < MAX_PROBES
            && self.atlas.request(patch, tick, 2)
        {
            self.probes.push([patch[0] * 4, patch[1] * 4, 0, 10]);
        }
        value
    }
    pub fn accept(&mut self, origin: [i32; 2], tick: u64, words: [u32; 4]) {
        if words.iter().all(|&v| v <= 0xffffff) {
            self.atlas
                .accept(origin.map(|v| v.div_euclid(4)), tick, Packet(words));
        }
    }
}
/// Existing melt command uses 256 of 4096 liquid units per snow unit.
/// Keep per-cell amounts <=512 to retain the water solver's pressure-capacity mode.
pub fn queue_melt(pours: &mut Vec<[i32; 4]>, cell: [i32; 2]) -> bool {
    if let Some(p) = pours
        .iter_mut()
        .find(|p| p[..2] == cell && p[2] == 0 && (1..=256).contains(&p[3]))
    {
        p[3] += 256;
        return true;
    }
    if pours.len() >= 64 {
        return false;
    }
    pours.push([cell[0], cell[1], 0, 256]);
    true
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Melt {
    Dry,
    Pending,
    Melted,
}
impl WaterContacts {
    /// Test intended locomotion only. External impulses never pass through this guard.
    #[allow(clippy::too_many_arguments)]
    pub fn safe_step(
        &mut self,
        world: &World,
        physics: &crate::physics::Physics,
        position: [f32; 2],
        size: [f32; 2],
        distance: f32,
        tick: u64,
    ) -> bool {
        let foot = position[1] + size[1] - 0.5;
        let current = [position[0].floor() as i32, foot.floor() as i32];
        // A creature already in water must be able to escape it.
        if self.sample(world, current, tick).is_some_and(|v| v >= 0.25) {
            return true;
        }
        let side = distance.signum();
        let start = position[0] + side * (size[0] + 1.0);
        let count = (distance.abs().min(160.0) / 4.0).ceil().max(1.0) as i32;
        let mut safe = true;
        for step in 0..=count {
            let x = start + distance * step as f32 / count as f32;
            if physics.point_actor_solid(x, foot + 1.0) {
                continue;
            }
            let depth = (size[1] + 16.0).min(64.0) as i32;
            for down in -2..=depth {
                let y = foot + down as f32;
                if world.solid(x.floor() as i32, y.floor() as i32) {
                    break;
                }
                match self.sample(world, [x.floor() as i32, y.floor() as i32], tick) {
                    Some(v) if v < 0.25 => (),
                    Some(_) => return false,
                    None => safe = false,
                }
            }
        }
        safe
    }
    /// Prefetch three fixed steps; no allocation or extra GPU dispatch per particle.
    pub fn prefetch_motion(
        &mut self,
        world: &World,
        position: [f32; 2],
        velocity: [f32; 2],
        tick: u64,
    ) {
        let end = velocity.map(|v| v * (3.0 / 60.0));
        let steps = (end[0].abs().max(end[1].abs()) / 3.0)
            .ceil()
            .clamp(1.0, 32.0) as i32;
        for i in 0..=steps {
            let at = std::array::from_fn(|k| {
                (position[k] + end[k] * i as f32 / steps as f32).floor() as i32
            });
            let _ = self.sample(world, at, tick);
        }
    }
    /// Unknown GPU data delays a flake; a full melt queue never discards snow.
    pub fn melt_point(
        &mut self,
        world: &World,
        point: [f32; 2],
        tick: u64,
        pours: &mut Vec<[i32; 4]>,
    ) -> Melt {
        let cell = point.map(|v| v.floor() as i32);
        match self.sample(world, cell, tick) {
            None => Melt::Pending,
            Some(v) if v > 0.0 && point[1].fract() >= 1.0 - v.min(1.0) => {
                if v < 7.9 && queue_melt(pours, cell) {
                    Melt::Melted
                } else {
                    Melt::Pending
                }
            }
            _ => Melt::Dry,
        }
    }
    pub fn melt_surface(
        &mut self,
        world: &World,
        cell: [i32; 2],
        tick: u64,
        pours: &mut Vec<[i32; 4]>,
    ) -> bool {
        for d in [[0, 0], [0, -1], [-1, 0], [1, 0], [0, 1]] {
            let at = [cell[0] + d[0], cell[1] + d[1]];
            if world.get(at[0], at[1]) == Some(0)
                && self
                    .sample(world, at, tick)
                    .is_some_and(|v| (0.08..7.9).contains(&v))
                && queue_melt(pours, at)
            {
                return true;
            }
        }
        false
    }
}
