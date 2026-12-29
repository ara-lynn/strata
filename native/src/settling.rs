//! Transient sleep caches. Support revisions and rigid geometry wake local powder.
use crate::{
    particle_contacts::ParticleContacts,
    simulation::{Grain, Player},
    world::World,
};
use std::collections::HashMap;
fn mix(h: u64, v: u64) -> u64 {
    h.rotate_left(11) ^ v.wrapping_mul(0x9e3779b97f4a7c15)
}
pub fn support_stamp(world: &World, contacts: &ParticleContacts<'_>, tx: i32, ty: i32) -> u64 {
    let mut stamp = 0;
    for y in ty - 1..=ty + 1 {
        for x in tx - 1..=tx + 1 {
            let (key, i) = World::location(x * 32, y * 32);
            let rev = world.chunks.get(&key).map_or(u64::MAX, |c| {
                c.collision_revision[(i / 128 / 32) * 4 + (i % 128 / 32)]
            });
            stamp = mix(stamp, rev);
            stamp = mix(stamp, contacts.support_stamp(x * 32 + 16, y * 32 + 16));
        }
    }
    stamp
}
/// A particle phase holds rigid geometry fixed. Deposits invalidate their local
/// dependency footprint; the next phase resets all cached values.
#[inline]
pub(crate) fn grain_support_stamp(
    world: &World,
    contacts: &ParticleContacts<'_>,
    cache: &mut crate::engine::region_cache::RegionCache,
    position: [f32; 2],
    reference: bool,
) -> u64 {
    let tile = [
        (position[0].floor() as i32).div_euclid(32),
        (position[1].floor() as i32).div_euclid(32),
    ];
    let load = || support_stamp(world, contacts, tile[0], tile[1]);
    if reference {
        load()
    } else {
        cache.get(tile, load)
    }
}
#[derive(Default)]
pub struct TileRest {
    entries: HashMap<(i32, i32), (u64, u64)>,
    last_prune: u64,
}
impl TileRest {
    /// Deferred GPU work must be reconsidered on the next visit, even if the
    /// camera returns after the ordinary activity timeout has expired.
    pub fn invalidate(&mut self, key: (i32, i32)) {
        self.entries.remove(&key);
    }
    /// Retry deferred local work once particle capacity becomes available.
    pub fn keep_active(&mut self, key: (i32, i32), tick: u64) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.1 = tick;
        }
    }
    pub fn active(&mut self, key: (i32, i32), stamp: u64, tick: u64, force: bool) -> bool {
        if self.entries.len() >= 1024 && self.last_prune != tick {
            self.entries.retain(|_, v| tick.saturating_sub(v.1) < 600);
            self.last_prune = tick;
        }
        if self.entries.len() >= 1024 && !self.entries.contains_key(&key) {
            return true;
        }
        let entry = self.entries.entry(key).or_insert((stamp, tick));
        if entry.0 != stamp || force {
            *entry = (stamp, tick);
        }
        tick.saturating_sub(entry.1) <= 30
    }
}
type Key = (u32, u8, u32, u32);
fn key(g: &Grain) -> Key {
    (g.seed, g.mat, g.x.to_bits(), g.y.to_bits())
}
#[derive(Default)]
pub struct GrainRest {
    entries: HashMap<Key, (u64, u16, u64)>,
    last_prune: u64,
}
impl GrainRest {
    pub fn resting(
        &mut self,
        g: &Grain,
        stamp: u64,
        player: Option<&Player>,
        wind: f32,
        tick: u64,
    ) -> bool {
        if !crate::catalog::get().material(g.mat).loose
            || g.mat == 14
            || g.burning > 0.0
            || g.ember > 0.05
            || g.vx.abs() > 0.1
            || g.vy.abs() > 0.1
        {
            return false;
        }
        if wind.abs() > if matches!(g.mat, 11 | 21) { 2.0 } else { 12.0 } {
            return false;
        }
        if player.is_some_and(|p| (p.x - g.x).abs() < 12.0 && (p.y + 16.0 - g.y).abs() < 12.0) {
            return false;
        }
        if tick.is_multiple_of(120) && self.last_prune != tick {
            self.entries.retain(|_, v| tick.saturating_sub(v.2) < 180);
            self.last_prune = tick;
        }
        if let Some(e) = self.entries.get_mut(&key(g)) {
            if e.0 != stamp || tick.saturating_sub(e.2) > 1 {
                *e = (stamp, 0, tick);
                return false;
            }
            e.2 = tick;
            return e.1 >= 30;
        }
        false
    }
    pub fn observe(&mut self, g: &mut Grain, stamp: u64, tick: u64) {
        if g.vx.abs() > 0.1 || g.vy.abs() > 0.1 || !crate::catalog::get().material(g.mat).loose {
            return;
        }
        g.vx = 0.0;
        g.vy = 0.0;
        if self.entries.len() >= 48000 && !self.entries.contains_key(&key(g)) {
            return;
        }
        let e = self.entries.entry(key(g)).or_insert((stamp, 0, tick));
        if e.0 != stamp || tick.saturating_sub(e.2) > 1 {
            *e = (stamp, 0, tick);
        }
        e.1 = e.1.saturating_add(1);
        e.2 = tick;
    }
}
