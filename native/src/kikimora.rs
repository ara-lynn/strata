//! Persistent actors with species-specific behavior; Rapier handles are transient.
use crate::{
    physics::{PX, Physics},
    simulation::Player,
    world::World,
};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
pub const FRAME_WIDTH: usize = 20;
pub const FRAME_HEIGHT: usize = 28;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [0; 28];
pub const MAX_ACTORS: usize = 256;
const TAG: u128 = 0x6b696b696d6f7261u128 << 64;
pub const BODY_WIDTH: f32 = 10.0;
pub const BODY_HEIGHT: f32 = 21.0;
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(1)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub health: f32,
    pub speed: f32,
    pub notice_radius: f32,
    pub damage: f32,
    pub attack_cooldown: f32,
    pub jump_speed: f32,
    pub attack_range: f32,
    pub lunge_speed: f32,
}
impl Default for Settings {
    fn default() -> Self {
        crate::game_data::actor_defaults("kikimora")
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        [
            self.health,
            self.speed,
            self.notice_radius,
            self.damage,
            self.attack_cooldown,
            self.jump_speed,
            self.attack_range,
            self.lunge_speed,
        ]
        .into_iter()
        .all(f32::is_finite)
            && (1.0..=1000.0).contains(&self.health)
            && (1.0..=140.0).contains(&self.speed)
            && (32.0..=300.0).contains(&self.notice_radius)
            && (0.0..=100.0).contains(&self.damage)
            && (0.5..=5.0).contains(&self.attack_cooldown)
            && (50.0..=350.0).contains(&self.jump_speed)
            && (16.0..=64.0).contains(&self.attack_range)
            && (0.0..=400.0).contains(&self.lunge_speed)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Kikimora,
    Leshy,
    Fox,
    Poludnitsa,
    Hare,
    Wolf,
    Raven,
    Magpie,
}
impl Kind {
    pub fn peaceful(self) -> bool {
        matches!(self, Self::Fox | Self::Hare | Self::Raven | Self::Magpie)
    }
    pub fn bird(self) -> bool {
        matches!(self, Self::Raven | Self::Magpie)
    }
    pub fn leaps(self) -> bool {
        matches!(self, Self::Poludnitsa | Self::Wolf)
    }
    pub fn horizontal(self) -> bool {
        self.definition().horizontal
    }
    fn definition(self) -> &'static crate::game_data::ActorDef {
        &crate::game_data::initial().actors[self as usize + 1]
    }
    pub fn physics(self) -> &'static crate::game_data::ActorPhysics {
        self.definition().physics()
    }
    pub fn foot_adjust(self, frame: u32) -> u8 {
        self.definition().foot_adjust[frame as usize]
    }
    pub fn height(self) -> f32 {
        self.definition().body[1]
    }
    pub fn half(self) -> f32 {
        self.definition().body[0] * 0.5
    }
    pub fn corpse_half(self) -> f32 {
        self.definition().corpse_half
    }
    pub fn settings(self) -> &'static Settings {
        let c = crate::catalog::initial();
        match self {
            Self::Leshy => &c.leshy,
            Self::Fox => &c.fox,
            Self::Poludnitsa => &c.poludnitsa,
            Self::Hare => &c.hare,
            Self::Wolf => &c.wolf,
            Self::Raven => &c.raven,
            Self::Magpie => &c.magpie,
            Self::Kikimora => &c.kikimora,
        }
    }
    pub fn frame_size(self) -> [usize; 2] {
        self.definition().frame
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Walk,
    Idle,
    Attack,
    Rest,
    Dead,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Enemy {
    pub id: u32,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub shattered: bool,
    #[serde(default)]
    pub pack: u32,
    #[serde(default)]
    pub flight: Option<crate::raven::Flight>,
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    pub home: [f32; 2],
    pub health: f32,
    pub mode: Mode,
    pub mode_age: f32,
    pub age: f32,
    pub facing_right: bool,
    pub grounded: bool,
    pub cooldown: f32,
    pub hurt: f32,
    pub alert: f32,
    pub last_seen: [f32; 2],
    pub attack_hit: bool,
    #[serde(default)]
    pub lunge_launched: bool,
    #[serde(default)]
    pub last_sickle: Option<[f32; 2]>,
    pub knockback: [f32; 2],
    #[serde(
        default,
        skip_serializing_if = "crate::engine::drive::DrivenAxis::is_zero"
    )]
    pub field_drive: crate::engine::drive::DrivenAxis,
    #[serde(default)]
    pub thread: Option<crate::red_thread::RedThread>,
    #[serde(default)]
    pub burning: f32,
    #[serde(default = "burn_fuel")]
    pub burn_fuel: f32,
}
fn burn_fuel() -> f32 {
    6.0
}
impl Enemy {
    pub fn frame(&self) -> u32 {
        let (base, count, fps) = match self.mode {
            Mode::Walk => (
                0,
                8,
                if matches!(
                    self.kind,
                    Kind::Fox | Kind::Wolf | Kind::Hare | Kind::Raven | Kind::Magpie
                ) {
                    if self.alert > 0.0 || self.kind.bird() {
                        if self.kind.bird() { 14.0 } else { 10.0 }
                    } else {
                        6.0
                    }
                } else {
                    4.0
                },
            ),
            Mode::Idle => (12, 4, 4.0),
            Mode::Attack => (8, 4, 10.0),
            Mode::Rest => (16, 4, 2.0),
            Mode::Dead => (20, 8, 7.0),
        };
        let n = (self.mode_age * fps) as u32;
        base + if self.mode == Mode::Dead || self.mode == Mode::Attack {
            n.min(count - 1)
        } else {
            n % count
        }
    }
    pub fn foot_adjust(&self) -> u8 {
        self.kind.foot_adjust(self.frame())
    }
    pub fn sprite_code(&self) -> u32 {
        self.frame() + if self.facing_right { 32 } else { 0 }
    }
    pub fn opacity(&self) -> f32 {
        if self.shattered
            || (self.health > 0.0
                && self.flight.as_ref().is_some_and(|f| {
                    f.landed && matches!(f.perch, Some(crate::raven::Perch::Canopy { .. }))
                }))
        {
            return 0.0;
        }
        if self.mode == Mode::Dead {
            ((8.0 - self.mode_age) / 2.0).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
    pub fn visible(&self, camera: [f32; 2], margin: f32) -> bool {
        self.position[0] >= camera[0] - margin
            && self.position[0] < camera[0] + 400.0 + margin
            && self.position[1] + self.kind.height() >= camera[1] - margin
            && self.position[1] < camera[1] + 300.0 + margin
    }
    pub(crate) fn mode(&mut self, m: Mode) {
        if self.mode != m {
            self.mode = m;
            self.mode_age = 0.0;
            self.attack_hit = false;
            self.lunge_launched = false;
            self.last_sickle = None;
        }
    }
    fn die(&mut self) {
        self.health = 0.0;
        self.field_drive = Default::default();
        self.mode(Mode::Dead);
        self.cooldown = 0.0;
        self.thread = None;
    }
}
#[derive(Clone)]
pub(crate) struct Active {
    pub(crate) id: u32,
    pub(crate) body: RigidBodyHandle,
    pub(crate) corpse: bool,
    field_step: Option<(f32, f32)>,
}
#[derive(Clone, Copy)]
struct Exposure {
    position: [f32; 2],
    heat: f32,
    water: f32,
    velocity: [f32; 2],
    tick: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kikimoras {
    pub entities: Vec<Enemy>,
    pub generated: BTreeSet<i32>,
    pub leshy_generated: BTreeSet<i32>,
    pub fox_generated: BTreeSet<i32>,
    pub poludnitsa_generated: BTreeSet<i32>,
    pub hare_generated: BTreeSet<i32>,
    pub wolf_generated: BTreeSet<i32>,
    pub raven_generated: BTreeSet<i32>,
    pub magpie_generated: BTreeSet<i32>,
    next_id: u32,
    #[serde(skip)]
    pub(crate) active: Vec<Active>,
    #[serde(skip)]
    pub(crate) prop_impacts: crate::prop_impacts::State,
    #[serde(skip)]
    exposure: std::collections::HashMap<u32, Exposure>,
    #[serde(skip)]
    pub probes: Vec<[i32; 4]>,
    #[serde(skip)]
    pub bursts: Vec<crate::enemy_debris::Burst>,
    #[serde(skip)]
    impacts: Vec<([f32; 2], [f32; 2], Kind)>,
}
impl Kikimoras {
    /// Editor transaction: persistent identity survives undo; transient Rapier
    /// bodies are removed and rebuilt by normal activation on the next test tick.
    pub fn edit_entity(&mut self, id: u32, next: Option<Enemy>, physics: &mut Physics) -> bool {
        if next.as_ref().is_some_and(|e| {
            e.id != id
                || !e.position.into_iter().chain(e.velocity).all(f32::is_finite)
                || !e.health.is_finite()
        }) || (next.is_some()
            && !self.entities.iter().any(|e| e.id == id)
            && self.entities.len() >= MAX_ACTORS)
        {
            return false;
        }
        self.active.retain(|a| {
            if a.id == id {
                physics.scene.remove_body(a.body);
                false
            } else {
                true
            }
        });
        self.exposure.remove(&id);
        self.entities.retain(|e| e.id != id);
        if let Some(next) = next {
            self.next_id = self.next_id.max(id);
            self.entities.push(next);
        }
        true
    }
    pub fn clear_runtime(&mut self) {
        self.prop_impacts = Default::default();
        self.active.clear();
        self.exposure.clear();
        self.probes.clear();
        self.impacts.clear();
        self.bursts.clear();
    }
    pub fn spawn(&mut self, position: [f32; 2]) -> Option<u32> {
        self.spawn_kind(Kind::Kikimora, position)
    }
    pub fn spawn_kind(&mut self, kind: Kind, position: [f32; 2]) -> Option<u32> {
        if self.entities.len() >= MAX_ACTORS || !position.into_iter().all(f32::is_finite) {
            return None;
        }
        self.next_id = self.next_id.checked_add(1)?;
        let id = self.next_id;
        self.entities.push(Enemy {
            id,
            kind,
            shattered: false,
            pack: 0,
            flight: if kind.bird() {
                Some(crate::raven::Flight::new(position))
            } else {
                None
            },
            position,
            velocity: [0.0; 2],
            home: position,
            health: kind.settings().health,
            mode: Mode::Idle,
            mode_age: 0.0,
            age: 0.0,
            facing_right: false,
            grounded: false,
            cooldown: 0.0,
            hurt: 0.0,
            alert: 0.0,
            last_seen: position,
            attack_hit: false,
            lunge_launched: false,
            last_sickle: None,
            knockback: [0.0; 2],
            field_drive: Default::default(),
            thread: None,
            burning: 0.0,
            burn_fuel: burn_fuel(),
        });
        Some(id)
    }
    pub fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        self.entities.len() <= MAX_ACTORS
            && self
                .generated
                .iter()
                .chain(&self.leshy_generated)
                .chain(&self.fox_generated)
                .chain(&self.poludnitsa_generated)
                .chain(&self.hare_generated)
                .chain(&self.wolf_generated)
                .chain(&self.raven_generated)
                .chain(&self.magpie_generated)
                .all(|s| (0..32).contains(s))
            && self.entities.iter().all(|e| {
                e.id > 0
                    && e.id <= self.next_id
                    && ids.insert(e.id)
                    && e.position
                        .into_iter()
                        .chain(e.velocity)
                        .chain(e.home)
                        .chain(e.last_seen)
                        .chain(e.knockback)
                        .chain([e.field_drive.0])
                        .chain([e.health, e.mode_age, e.age, e.cooldown, e.hurt, e.alert])
                        .all(f32::is_finite)
                    && e.burning.is_finite()
                    && (0.0..=4.0).contains(&e.burning)
                    && e.burn_fuel.is_finite()
                    && (0.0..=6.0).contains(&e.burn_fuel)
                    && e.thread.as_ref().is_none_or(|t| {
                        t.valid() && e.mode == Mode::Attack && e.kind == Kind::Kikimora
                    })
                    && (!e.shattered || (e.kind != Kind::Leshy && e.mode == Mode::Dead))
                    && e.last_sickle.is_none_or(|p| {
                        e.kind == Kind::Poludnitsa
                            && p.into_iter().all(f32::is_finite)
                            && (p[0] - e.position[0]).hypot(p[1] - e.position[1]) < 64.0
                    })
                    && e.flight.as_ref().is_none_or(|f| e.kind.bird() && f.valid())
                    && e.health >= 0.0
                    && e.health <= 1000.0
                    && e.age >= 0.0
                    && e.mode_age >= 0.0
                    && e.cooldown >= 0.0
                    && e.hurt >= 0.0
                    && e.alert >= 0.0
                    && (e.health == 0.0) == (e.mode == Mode::Dead)
            })
    }
    pub fn populate(&mut self, world: &World, physics: &Physics, camera: [f32; 2]) {
        let noise = crate::noise::Noise(world.terrain.seed ^ 0x6b696b69);
        for section in (camera[0] as i32).div_euclid(512).max(0)
            ..=((camera[0] + 399.0) as i32).div_euclid(512).min(31)
        {
            for kind in [
                Kind::Kikimora,
                Kind::Leshy,
                Kind::Fox,
                Kind::Poludnitsa,
                Kind::Hare,
                Kind::Wolf,
                Kind::Raven,
                Kind::Magpie,
            ] {
                let generated = match kind {
                    Kind::Kikimora => &mut self.generated,
                    Kind::Leshy => &mut self.leshy_generated,
                    Kind::Fox => &mut self.fox_generated,
                    Kind::Poludnitsa => &mut self.poludnitsa_generated,
                    Kind::Hare => &mut self.hare_generated,
                    Kind::Wolf => &mut self.wolf_generated,
                    Kind::Raven => &mut self.raven_generated,
                    Kind::Magpie => &mut self.magpie_generated,
                };
                if generated.contains(&section) {
                    continue;
                }
                let base = match kind {
                    Kind::Kikimora => 160,
                    Kind::Leshy => 340,
                    Kind::Fox => 70,
                    Kind::Poludnitsa => 440,
                    Kind::Hare => 20,
                    Kind::Wolf => 250,
                    Kind::Raven => 300,
                    Kind::Magpie => 390,
                };
                let x = section * 512 + base + (noise.hash(section, 11) % 40) as i32;
                if world.terrain.island.is_some()
                    && world.terrain.hydrology.surface_line(x).is_some()
                {
                    generated.insert(section);
                    continue;
                }
                let surface = world.terrain.surface(x);
                if (surface as f32) < camera[1] - 32.0
                    || (surface as f32) > camera[1] + 330.0
                    || !world.chunks.contains_key(
                        &World::location(x, surface - if kind.bird() { 55 } else { 22 }).0,
                    )
                {
                    continue;
                }
                generated.insert(section);
                // The first 512 px introduce one hostile, rather than every species
                // and a full wolf pack at once. Peaceful wildlife is unaffected.
                if section
                    == if world.terrain.generation_version() >= 7 {
                        crate::game_data::initial().world.spawn_x.div_euclid(512)
                    } else {
                        0
                    }
                    && !kind.peaceful()
                    && kind != Kind::Kikimora
                {
                    continue;
                }
                if kind == Kind::Wolf && !(section as u32).is_multiple_of(4)
                    || kind == Kind::Hare && !(section as u32).is_multiple_of(2)
                    || kind == Kind::Raven && section != 0 && (section as u32).is_multiple_of(2)
                    || kind == Kind::Magpie && section != 0 && !(section as u32).is_multiple_of(2)
                {
                    continue;
                }
                if section != 0
                    && !matches!(kind, Kind::Wolf | Kind::Hare | Kind::Raven | Kind::Magpie)
                    && noise
                        .hash(
                            section,
                            match kind {
                                Kind::Kikimora => 27,
                                Kind::Leshy => 31,
                                Kind::Fox => 37,
                                Kind::Poludnitsa => 41,
                                _ => 47,
                            },
                        )
                        .is_multiple_of(3)
                {
                    continue;
                }
                let members: &[i32] = if kind == Kind::Wolf {
                    &[-32, 0, 32]
                } else {
                    &[0]
                };
                for member in members {
                    for offset in [0, 16, -16, 32, -32] {
                        let x = x + member + offset;
                        if !kind.bird()
                            && self.entities.iter().any(|e| {
                                !e.kind.bird()
                                    && (e.position[0] - x as f32).abs()
                                        < if kind == Kind::Wolf
                                            && e.kind == Kind::Wolf
                                            && e.pack == section as u32 + 1
                                        {
                                            22.0
                                        } else {
                                            48.0
                                        }
                            })
                        {
                            continue;
                        }
                        let half = kind.half() as i32;
                        let Some(floor) = ((surface - 30)..surface + 65).find(|&y| {
                            [-half, 0, half]
                                .into_iter()
                                .any(|dx| world.solid(x + dx, y))
                        }) else {
                            continue;
                        };
                        let top = floor - kind.height() as i32 - if kind.bird() { 46 } else { 1 };
                        let end = if kind.bird() {
                            top + kind.height() as i32
                        } else {
                            floor
                        };
                        if (top..end).all(|y| {
                            [-half, 0, half].into_iter().all(|dx| {
                                world.get(x + dx, y) == Some(0)
                                    && !physics.point_actor_solid((x + dx) as f32, y as f32)
                            })
                        }) {
                            if let Some(id) = self.spawn_kind(kind, [x as f32, top as f32])
                                && kind == Kind::Wolf
                            {
                                self.entities.iter_mut().find(|e| e.id == id).unwrap().pack =
                                    section as u32 + 1;
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
    pub fn feedback(&mut self, id: u32, position: [f32; 2], heat: f32, water: f32, tick: u64) {
        self.feedback_current(id, position, heat, water, [0.0; 2], tick);
    }
    pub fn feedback_current(
        &mut self,
        id: u32,
        position: [f32; 2],
        heat: f32,
        water: f32,
        velocity: [f32; 2],
        tick: u64,
    ) {
        if position
            .into_iter()
            .chain([heat, water])
            .all(f32::is_finite)
            && velocity.iter().all(|v| v.is_finite() && v.abs() <= 240.001)
            && self.exposure.get(&id).is_none_or(|old| tick >= old.tick)
        {
            self.exposure.insert(
                id,
                Exposure {
                    position,
                    heat,
                    water,
                    velocity,
                    tick,
                },
            );
        }
    }
    pub fn damage(&mut self, id: u32, amount: f32, push: [f32; 2]) -> bool {
        if !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        let Some(e) = self
            .entities
            .iter_mut()
            .find(|e| e.id == id && e.health > 0.0)
        else {
            return false;
        };
        e.health = (e.health - amount).max(0.0);
        e.hurt = 0.18;
        e.thread = None;
        e.mode(Mode::Idle);
        e.cooldown = e.cooldown.max(0.35);
        if self.impacts.len() < 64 {
            self.impacts.push((
                [
                    e.position[0],
                    e.position[1]
                        + if e.kind == Kind::Leshy {
                            3.0
                        } else {
                            e.kind.height() * 0.4
                        },
                ],
                push,
                e.kind,
            ));
        }
        e.alert = 2.0;
        if e.kind.peaceful() {
            e.last_seen = [e.position[0] - push[0].signum() * 32.0, e.position[1]];
        }
        for (v, p) in e.knockback.iter_mut().zip(push) {
            *v = (*v + p).clamp(-250.0, 250.0);
        }
        if e.health == 0.0 {
            e.velocity[0] += e.knockback[0];
            e.velocity[1] += e.knockback[1];
            e.knockback = [0.0; 2];
            e.die();
        }
        true
    }
    pub fn strike(&mut self, point: [f32; 2], radius: f32, damage: f32) {
        let ids: Vec<_> = self
            .entities
            .iter()
            .filter(|e| e.health > 0.0)
            .filter(|e| {
                let q = [
                    point[0].clamp(e.position[0] - e.kind.half(), e.position[0] + e.kind.half()),
                    point[1].clamp(e.position[1], e.position[1] + e.kind.height()),
                ];
                (q[0] - point[0]).hypot(q[1] - point[1]) <= radius
            })
            .map(|e| (e.id, (e.position[0] - point[0]).signum()))
            .collect();
        for (id, side) in ids {
            self.damage(id, damage, [side * 65.0, -32.0]);
        }
    }
    pub fn blast(&mut self, point: [f32; 2], radius: f32) {
        if radius <= 6.0 {
            return;
        }
        let hits: Vec<_> = self
            .entities
            .iter()
            .filter(|e| e.health > 0.0)
            .filter_map(|e| {
                let q = [
                    point[0].clamp(e.position[0] - e.kind.half(), e.position[0] + e.kind.half()),
                    point[1].clamp(e.position[1], e.position[1] + e.kind.height()),
                ];
                let distance = (q[0] - point[0]).hypot(q[1] - point[1]);
                (distance < radius * 1.4).then_some((
                    e.id,
                    (1.0 - distance / (radius * 1.4)) * radius * 2.4,
                    (e.position[0] - point[0]).signum(),
                ))
            })
            .collect();
        for (id, damage, side) in hits {
            if let Some(e) = self
                .entities
                .iter_mut()
                .find(|e| e.id == id && e.kind == Kind::Poludnitsa)
            {
                e.burning = 4.0;
            }
            let burst = self
                .entities
                .iter()
                .find(|e| e.id == id && e.kind != Kind::Leshy)
                .map(|e| crate::enemy_debris::Burst {
                    kind: e.kind,
                    position: e.position,
                    frame: e.frame(),
                    right: e.facing_right,
                    source: point,
                    radius,
                });
            self.damage(id, damage, [side * radius * 2.0, -radius * 2.0]);
            if let Some(burst) = burst
                && let Some(e) = self
                    .entities
                    .iter_mut()
                    .find(|e| e.id == id && e.health == 0.0)
            {
                e.shattered = true;
                if self.bursts.len() < 16 {
                    self.bursts.push(burst);
                }
            }
        }
    }
    pub fn trace(&self, from: [f32; 2], to: [f32; 2]) -> Option<(u32, [f32; 2], f32)> {
        self.entities
            .iter()
            .filter(|e| e.health > 0.0)
            .filter_map(|e| {
                let min = [e.position[0] - e.kind.half(), e.position[1]];
                let max = [
                    e.position[0] + e.kind.half(),
                    e.position[1] + e.kind.height(),
                ];
                let mut enter = 0.0f32;
                let mut exit = 1.0f32;
                for axis in 0..2 {
                    let d = to[axis] - from[axis];
                    if d.abs() < 0.00001 {
                        if from[axis] < min[axis] || from[axis] > max[axis] {
                            return None;
                        }
                    } else {
                        let a = (min[axis] - from[axis]) / d;
                        let b = (max[axis] - from[axis]) / d;
                        enter = enter.max(a.min(b));
                        exit = exit.min(a.max(b));
                    }
                }
                (enter <= exit && enter <= 1.0 && exit >= 0.0).then_some((
                    e.id,
                    [
                        from[0] + (to[0] - from[0]) * enter,
                        from[1] + (to[1] - from[1]) * enter,
                    ],
                    enter,
                ))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }
    pub fn before_physics(
        &mut self,
        world: &World,
        physics: &mut Physics,
        player: Option<&Player>,
        camera: [f32; 2],
        tick: u64,
        dt: f32,
    ) {
        self.before_physics_with_water(
            world,
            physics,
            player,
            camera,
            tick,
            dt,
            &mut Default::default(),
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub fn before_physics_with_water(
        &mut self,
        world: &World,
        physics: &mut Physics,
        player: Option<&Player>,
        camera: [f32; 2],
        tick: u64,
        dt: f32,
        water_contacts: &mut crate::water_contacts::WaterContacts,
    ) {
        let water_possible = water_contacts.region_possible(world, camera);
        for active in &mut self.active {
            active.field_step = None;
        }
        self.exposure
            .retain(|_, s| tick.saturating_sub(s.tick) <= 8);
        self.entities
            .retain(|e| e.mode != Mode::Dead || e.mode_age < 8.0);
        self.active.retain(|a| {
            let retain = self.entities.iter().any(|e| {
                e.id == a.id
                    && !e.shattered
                    && e.visible(camera, 48.0)
                    && (e.mode == Mode::Dead) == a.corpse
            }) && physics
                .scene
                .bodies
                .get(a.body)
                .is_some_and(|b| b.user_data == (TAG | a.id as u128));
            if !retain
                && physics
                    .scene
                    .bodies
                    .get(a.body)
                    .is_some_and(|b| b.user_data == (TAG | a.id as u128))
            {
                physics.scene.remove_body(a.body);
            }
            retain
        });
        let pack_signals = crate::wolf::signals(&self.entities, world, physics, player, camera, dt);
        for e in &mut self.entities {
            let config = e.kind.settings();
            if e.shattered {
                e.mode_age += dt;
                continue;
            }
            if !e.visible(camera, 48.0) {
                continue;
            }
            let handle = if let Some(a) = self.active.iter().find(|a| a.id == e.id) {
                a.body
            } else {
                if self.active.len() >= 16 {
                    continue;
                }
                let corpse = e.mode == Mode::Dead;
                let offset = if corpse {
                    e.kind.height() - e.kind.corpse_half()
                } else {
                    e.kind.height() * 0.5
                };
                let builder = RigidBodyBuilder::dynamic()
                    .translation(Vector::new(
                        e.position[0] / PX,
                        (e.position[1] + offset) / PX,
                    ))
                    .linvel(Vector::new(e.velocity[0] / PX, e.velocity[1] / PX))
                    .locked_axes(LockedAxes::ROTATION_LOCKED)
                    .ccd_enabled(true)
                    .gravity_scale(e.kind.physics().gravity_scale)
                    .user_data(TAG | e.id as u128);
                let collider = if corpse {
                    ColliderBuilder::cuboid(e.kind.half() * 1.4 / PX, e.kind.corpse_half() / PX)
                } else if e.kind.horizontal() {
                    ColliderBuilder::capsule_x(
                        (e.kind.half() - e.kind.height() * 0.5) / PX,
                        e.kind.height() * 0.5 / PX,
                    )
                } else {
                    ColliderBuilder::capsule_y(
                        (e.kind.height() * 0.5 - e.kind.half()) / PX,
                        e.kind.half() / PX,
                    )
                }
                .mass(e.kind.physics().mass)
                .friction(0.0)
                .restitution(0.0)
                .collision_groups(InteractionGroups::new(
                    if corpse {
                        Group::GROUP_3
                    } else {
                        Group::GROUP_2
                    },
                    if corpse {
                        Group::ALL & !Group::GROUP_2
                    } else {
                        Group::ALL
                    },
                    InteractionTestMode::And,
                ));
                let (body, _) = physics.scene.insert(builder, collider);
                physics.scene.bodies[body]
                    .recompute_mass_properties_from_colliders(&physics.scene.colliders);
                self.active.push(Active {
                    id: e.id,
                    body,
                    corpse,
                    field_step: None,
                });
                body
            };
            e.age += dt;
            e.mode_age += dt;
            e.cooldown = (e.cooldown - dt).max(0.0);
            e.hurt = (e.hurt - dt).max(0.0);
            if e.mode == Mode::Dead {
                continue;
            }
            let exposure = self.exposure.get(&e.id).filter(|s| {
                (s.position[0] - e.position[0])
                    .hypot(s.position[1] - e.position[1] - e.kind.height() * 0.5)
                    < 20.0
            });
            let water = exposure.map_or(0.0, |s| s.water).clamp(0.0, 1.0);
            let heat = exposure.map_or(0.0, |s| s.heat);
            let material = world
                .get(
                    e.position[0] as i32,
                    (e.position[1] + e.kind.height() * 0.67) as i32,
                )
                .unwrap_or(0);
            if water > 0.25 {
                e.burning = 0.0;
            } else if (heat > 0.35 || material == 18) && e.burn_fuel > 0.0 {
                e.burning = 4.0;
            }
            let burning = e.burning > 0.0 && e.burn_fuel > 0.0;
            if burning {
                e.burning = (e.burning - dt).max(0.0);
                e.burn_fuel = (e.burn_fuel - dt).max(0.0);
            } else {
                e.burning = 0.0;
            }
            let damage = if material == 18 {
                45.0
            } else if material == 19 {
                35.0
            } else {
                (heat - 0.2).max(0.0) * 20.0 + if burning { 18.0 } else { 0.0 }
            };
            if damage > 0.0 {
                e.health = (e.health - damage * dt).max(0.0);
                if e.health == 0.0 {
                    e.die();
                    continue;
                }
            }
            let field_acceleration =
                if !physics.fields.is_empty() && !e.flight.as_ref().is_some_and(|f| f.landed) {
                    let t = physics.scene.bodies[handle].center_of_mass() * PX;
                    physics
                        .fields
                        .acceleration([t.x, t.y], e.kind.physics().field_response, None)
                } else {
                    [0.0; 2]
                };
            if e.kind.bird() {
                e.field_drive = Default::default();
                crate::raven::step(e, world, physics, handle, player, dt);
                // Flying steering already retains velocity. Add only this step's impulse,
                // rather than accumulating it again through persistent hit knockback.
                let mut delta = field_acceleration.map(|a| a * dt);
                let profile = e.kind.physics();
                if profile.flow_resistance > 0.0
                    && !physics.flows.is_empty()
                    && !e.flight.as_ref().is_some_and(|f| f.landed)
                {
                    let b = &physics.scene.bodies[handle];
                    let t = b.center_of_mass() * PX;
                    let v = b.linvel() * PX;
                    let flow = physics.flows.sample([t.x, t.y], None);
                    let drag = flow.delta_velocity(
                        [v.x + delta[0], v.y + delta[1]],
                        profile.flow_resistance * dt / b.mass().max(0.0001),
                    );
                    delta[0] += drag[0];
                    delta[1] += drag[1];
                }
                if delta != [0.0; 2] {
                    let b = &mut physics.scene.bodies[handle];
                    b.apply_impulse(Vector::from(delta) * (b.mass() / PX), true);
                }
                continue;
            }
            let was_alert = e.alert > 0.0;
            e.alert = (e.alert - dt).max(0.0);
            let mut target = None;
            let mut near = false;
            if let Some(p) = player {
                let delta = [p.x - e.position[0], p.y - e.position[1]];
                let distance = delta[0].hypot(delta[1]);
                let clear = crate::raycast::trace(
                    [
                        e.position[0],
                        e.position[1] + if e.kind == Kind::Fox { 3.0 } else { 8.0 },
                    ],
                    [p.x, p.y + 8.0],
                    |q| {
                        world.solid(q[0], q[1])
                            || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                    },
                )
                .is_none();
                if distance < config.notice_radius && clear {
                    e.alert = 2.0;
                    if !e.kind.leaps() || e.mode != Mode::Attack {
                        e.last_seen = [p.x, p.y];
                    }
                }
                if distance > config.notice_radius + 100.0 {
                    e.alert = 0.0;
                }
                near = delta[0].abs() < config.attack_range
                    && (p.y + 19.0 - e.position[1] - e.kind.height()).abs() < 14.0
                    && clear;
                if e.alert > 0.0 {
                    target = Some(e.last_seen);
                }
            }
            if e.kind == Kind::Wolf
                && let Some(signal) = crate::wolf::shared(e, &pack_signals)
            {
                if signal.remaining > e.alert && !e.lunge_launched {
                    e.alert = signal.remaining;
                    e.last_seen = signal.target;
                }
                if e.alert > 0.0 {
                    target = Some(e.last_seen);
                    if !was_alert {
                        e.cooldown = e.cooldown.max((e.id % 3) as f32 * 0.16);
                    }
                }
            }
            if e.kind.peaceful() {
                near = false;
                if e.mode == Mode::Attack {
                    e.mode(Mode::Idle);
                    e.thread = None;
                }
            }
            if e.mode == Mode::Attack {
                if e.mode_age
                    >= if e.kind == Kind::Poludnitsa {
                        crate::poludnitsa::ATTACK_DURATION
                    } else if e.kind == Kind::Wolf {
                        crate::wolf::ATTACK_DURATION
                    } else {
                        crate::red_thread::RedThread::DURATION
                    }
                {
                    e.thread = None;
                    e.mode(Mode::Idle);
                }
            } else if near && e.cooldown == 0.0 && e.hurt <= 0.0 && (!e.kind.leaps() || e.grounded)
            {
                e.facing_right = target.is_some_and(|t| t[0] > e.position[0]);
                if e.kind == Kind::Kikimora {
                    e.thread = Some(crate::red_thread::RedThread::new(
                        e.facing_right,
                        config.attack_range,
                    ));
                }
                e.mode(Mode::Attack);
                e.cooldown = config.attack_cooldown;
            }
            let mut direction = 0.0f32;
            if e.mode != Mode::Attack {
                if let Some(t) = target.filter(|_| e.kind.peaceful()) {
                    direction = if (e.position[0] - t[0]).abs() < 0.1 {
                        if e.id.is_multiple_of(2) { 1.0 } else { -1.0 }
                    } else {
                        (e.position[0] - t[0]).signum()
                    };
                    e.mode(Mode::Walk);
                } else if let Some(t) = target {
                    if (t[0] - e.position[0]).abs() > config.attack_range * 0.8 {
                        direction = (t[0] - e.position[0]).signum();
                        e.mode(Mode::Walk);
                    } else {
                        e.mode(Mode::Idle);
                    }
                } else {
                    let phase = (e.age + e.id as f32 * 1.7) % 10.0;
                    if phase < 3.0 {
                        let target = e.home[0] + if e.id.is_multiple_of(2) { 24.0 } else { -24.0 };
                        if (target - e.position[0]).abs() > 3.0 {
                            direction = (target - e.position[0]).signum();
                            e.mode(Mode::Walk);
                        } else {
                            e.mode(Mode::Idle);
                        }
                    } else if phase > 7.0 {
                        e.mode(Mode::Rest);
                    } else {
                        e.mode(Mode::Idle);
                    }
                }
            }
            if e.kind == Kind::Wolf && e.mode != Mode::Attack {
                direction = crate::wolf::steer(e, &pack_signals, direction);
            }
            if e.hurt > 0.0 {
                direction = 0.0;
            }
            if direction != 0.0 {
                e.facing_right = direction > 0.0;
            }
            e.grounded = [-3.0, 0.0, 3.0].into_iter().any(|dx| {
                world.solid(
                    (e.position[0] + dx) as i32,
                    (e.position[1] + e.kind.height() + 0.7) as i32,
                ) || physics.actor_supported_at(
                    e.position[0] + dx,
                    e.position[1] + e.kind.height(),
                    e.position[1] + e.kind.height() + 0.7,
                )
            });
            let avoid_water = water_possible && e.kind.definition().avoid_water && !e.kind.bird();
            if avoid_water
                && direction != 0.0
                && !water_contacts.safe_step(
                    world,
                    physics,
                    e.position,
                    [e.kind.half(), e.kind.height()],
                    direction * (config.speed * dt + 3.0),
                    tick,
                )
            {
                direction = 0.0;
                e.mode(Mode::Idle);
            }
            let lunge_safe = !avoid_water
                || !e.kind.leaps()
                || e.mode != Mode::Attack
                || e.lunge_launched
                || water_contacts.safe_step(
                    world,
                    physics,
                    e.position,
                    [e.kind.half(), e.kind.height()],
                    if e.facing_right { 1.0 } else { -1.0 } * config.lunge_speed * 0.5,
                    tick,
                );
            let front = e.position[0] + direction * (e.kind.half() + 1.0);
            let obstacle = direction != 0.0
                && [0.14, 0.48, 0.81]
                    .into_iter()
                    .map(|t| t * e.kind.height())
                    .any(|dy| {
                        world.solid(front as i32, (e.position[1] + dy) as i32)
                            || physics.point_actor_barrier(front, e.position[1] + dy)
                    });
            let jump_safe = !avoid_water
                || !e.grounded
                || direction == 0.0
                || !(obstacle || e.kind == Kind::Hare && e.cooldown == 0.0)
                || water_contacts.safe_step(
                    world,
                    physics,
                    e.position,
                    [e.kind.half(), e.kind.height()],
                    direction
                        * config.speed
                        * (2.0 * config.jump_speed
                            / (1200.0 * e.kind.physics().gravity_scale).max(1.0)),
                    tick,
                );
            if e.kind == Kind::Hare && !jump_safe {
                direction = 0.0;
            }
            let tree_speed = physics.actor_tree_speed(e.position, [e.kind.half(), e.kind.height()]);
            let body = &mut physics.scene.bodies[handle];
            let mut v = body.linvel() * PX;
            v.x = direction
                * config.speed
                * if target.is_some() { 1.0 } else { 0.45 }
                * (1.0 - water * 0.55)
                * tree_speed
                + e.knockback[0];
            if e.kind.leaps()
                && e.mode == Mode::Attack
                && e.mode_age
                    >= if e.kind == Kind::Wolf {
                        crate::wolf::WINDUP
                    } else {
                        crate::poludnitsa::WINDUP
                    }
            {
                let side = if e.facing_right { 1.0 } else { -1.0 };
                if !e.lunge_launched && e.grounded && lunge_safe {
                    v.y = -config.jump_speed;
                    e.lunge_launched = true;
                }
                if e.lunge_launched && e.mode_age < 0.48 {
                    let distance = (e.last_seen[0]
                        - side * if e.kind == Kind::Wolf { 16.0 } else { 12.0 }
                        - e.position[0])
                        * side;
                    v.x = side * (distance / dt).clamp(0.0, config.lunge_speed) + e.knockback[0];
                }
            }
            if e.kind == Kind::Hare {
                if e.grounded {
                    if direction != 0.0 && e.cooldown == 0.0 && e.hurt <= 0.0 {
                        v.y = -config.jump_speed * if e.alert > 0.0 { 1.0 } else { 0.72 };
                        e.cooldown = if e.alert > 0.0 { 0.52 } else { 0.62 };
                    } else {
                        v.x = e.knockback[0];
                    }
                } else if direction == 0.0 {
                    v.x = body.linvel().x * PX + e.knockback[0];
                }
            }
            if obstacle && jump_safe && e.grounded && e.cooldown < 0.8 && e.kind != Kind::Hare {
                v.y = -config.jump_speed;
                e.cooldown = e.cooldown.max(0.6);
            }
            v.y += e.knockback[1];
            e.knockback[0] *= (-8.0 * dt).exp();
            e.knockback[1] = 0.0;
            if water > 0.4 {
                v.y *= (-5.0 * water * dt).exp();
            }
            body.set_gravity_scale(e.kind.physics().gravity_scale * (1.0 - water * 0.8), false);
            let profile = e.kind.physics();
            let liquid = crate::engine::flows::FlowSample {
                velocity: exposure.map_or([0.0; 2], |s| s.velocity),
                coverage: if profile.water_resistance > 0.0 {
                    water
                } else {
                    0.0
                },
            };
            let mut flow = if profile.flow_resistance > 0.0 && !physics.flows.is_empty() {
                let t = body.center_of_mass() * PX;
                physics.flows.sample([t.x, t.y], None)
            } else {
                Default::default()
            };
            flow.coverage *= 1.0 - liquid.coverage;
            let mut delta = field_acceleration.map(|a| a * dt);
            let driven = field_acceleration != [0.0; 2]
                || flow.coverage > 0.0
                || liquid.coverage > 0.0
                || !e.field_drive.is_zero();
            if driven {
                let old = e.field_drive.0;
                let retained = e.kind == Kind::Hare && !e.grounded && direction == 0.0;
                let command = v.x - if retained { old } else { 0.0 };
                let carry = e
                    .field_drive
                    .begin((-e.kind.physics().field_decay * dt).exp());
                v.x = command + carry;
            }
            if flow.coverage > 0.0 {
                let drag = flow.delta_velocity(
                    [v.x + delta[0], v.y + delta[1]],
                    profile.flow_resistance * dt / body.mass().max(0.0001),
                );
                delta[0] += drag[0];
                delta[1] += drag[1];
            }
            if liquid.coverage > 0.0 {
                let drag = liquid.delta_velocity(
                    [v.x + delta[0], v.y + delta[1]],
                    profile.water_resistance * dt / body.mass().max(0.0001),
                );
                delta[0] += drag[0];
                delta[1] += drag[1];
            }
            if driven {
                let command = v.x - e.field_drive.0;
                // v contains the decayed carry, including in the hare's inertial mode.
                self.active
                    .iter_mut()
                    .find(|a| a.id == e.id)
                    .unwrap()
                    .field_step = Some((command, delta[0]));
            }
            body.set_linvel(
                v / PX,
                direction != 0.0 || !e.grounded || e.knockback[0].abs() > 0.1 || driven,
            );
            if delta != [0.0; 2] {
                body.apply_impulse(Vector::from(delta) * (body.mass() / PX), true);
            }
        }
        self.prepare_prop_impacts(physics);
    }
    pub fn emit_effects(
        &mut self,
        sparks: &mut Vec<crate::weapons::Spark>,
        sources: &mut Vec<crate::fire::FireSource>,
        leaves: &mut Vec<crate::simulation::Grain>,
        camera: [f32; 2],
        tick: u64,
    ) {
        let noise = crate::noise::Noise(tick as u32 ^ 0xa741);
        for (p, push, kind) in self.impacts.drain(..) {
            if p[0] < camera[0] - 48.0
                || p[0] > camera[0] + 448.0
                || p[1] < camera[1] - 48.0
                || p[1] > camera[1] + 348.0
            {
                continue;
            }
            if kind == Kind::Leshy {
                for n in 0..12 {
                    if leaves.len() >= 24000 {
                        break;
                    }
                    let h = noise.hash(n, p[0] as i32);
                    leaves.push(crate::simulation::Grain {
                        x: p[0] + (h % 13) as f32 - 6.0,
                        y: p[1] - 5.0 + ((h >> 8) % 9) as f32,
                        vx: push[0] * 0.3 + ((h >> 16) % 121) as f32 - 60.0,
                        vy: -35.0 - ((h >> 24) % 75) as f32,
                        mat: 14,
                        color: 0,
                        seed: h.max(1),
                        ember: 0.0,
                        burning: 0.0,
                    });
                }
                continue;
            }
            for n in 0..5 {
                let h = noise.hash(n, p[0] as i32);
                if sparks.len() < 2048 {
                    sparks.push(crate::weapons::Spark {
                        water_id: 0,
                        x: p[0],
                        y: p[1],
                        vx: push[0] * 0.25 + (h % 61) as f32 - 30.0,
                        vy: -20.0 - ((h >> 8) % 60) as f32,
                        life: 0.2 + n as f32 * 0.025,
                        kind: 52,
                    });
                }
            }
        }
        for e in self.entities.iter().filter(|e| {
            e.visible(camera, 48.0) && e.burning > 0.0 && e.burn_fuel > 0.0 && e.mode != Mode::Dead
        }) {
            // Emit from the shoulders and above the head, not only inside the
            // opaque actor mask. Gas advection supplies the rising flame tongues.
            for offset in [[-4.5, 5.0], [4.5, 5.0], [0.0, -3.0]] {
                if sources.len() >= 256 {
                    break;
                }
                sources.push(crate::fire::FireSource {
                    position: [
                        e.position[0] + offset[0],
                        e.position[1] + offset[1],
                        5.5,
                        1.25,
                    ],
                    flow: [e.velocity[0] * 0.45, -38.0, 0.0, 0.0],
                });
            }
            if (tick + e.id as u64).is_multiple_of(4) && sparks.len() < 2048 {
                let h = noise.hash(e.id as i32, 3);
                sparks.push(crate::weapons::Spark {
                    water_id: 0,
                    x: e.position[0] + (h % 9) as f32 - 4.0,
                    y: e.position[1] + ((h >> 8) % 19) as f32,
                    vx: e.velocity[0] * 0.4 + ((h >> 16) % 71) as f32 - 35.0,
                    vy: -30.0 - ((h >> 24) % 65) as f32,
                    life: 0.45 + (h % 30) as f32 * 0.01,
                    kind: 49,
                });
            }
        }
    }
    pub fn after_physics(
        &mut self,
        world: &World,
        physics: &Physics,
        player: Option<&Player>,
        camera: [f32; 2],
        tick: u64,
    ) -> f32 {
        self.probes.clear();
        let mut damage = 0.0;
        for e in &mut self.entities {
            let config = e.kind.settings();
            if e.shattered {
                continue;
            }
            if !e.visible(camera, 48.0) {
                continue;
            }
            if let Some(a) = self.active.iter_mut().find(|a| a.id == e.id)
                && let Some(body) = physics.scene.bodies.get(a.body)
            {
                let t = body.translation() * PX;
                let v = body.linvel() * PX;
                e.position = [
                    t.x,
                    t.y - if a.corpse {
                        e.kind.height() - e.kind.corpse_half()
                    } else {
                        e.kind.height() * 0.5
                    },
                ];
                if let Some((command, delta)) = a.field_step.take() {
                    e.field_drive.finish(v.x, command, delta);
                    if e.field_drive.0.abs() < 0.01 {
                        e.field_drive.0 = 0.0;
                    }
                }
                e.velocity = [v.x, v.y];
            }
            if e.mode == Mode::Dead {
                continue;
            }
            if e.kind == Kind::Wolf
                && e.mode == Mode::Attack
                && e.lunge_launched
                && !e.attack_hit
                && (0.12..0.64).contains(&e.mode_age)
                && let Some(p) = player
            {
                let side = if e.facing_right { 1.0 } else { -1.0 };
                let from = [e.position[0] + side * 6.0, e.position[1] + 5.0];
                let to = [e.position[0] + side * 16.0, e.position[1] + 5.0];
                let wall = |q: [i32; 2]| {
                    world.solid(q[0], q[1])
                        || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                };
                let inside = |q: [i32; 2]| {
                    (q[0] as f32) >= p.x - 6.0
                        && (q[0] as f32) <= p.x + 6.0
                        && (q[1] as f32) >= p.y - 3.0
                        && (q[1] as f32) <= p.y + 22.0
                };
                if crate::raycast::trace(from, [p.x, p.y + 9.0], wall).is_none()
                    && crate::raycast::trace(from, to, |q| wall(q) || inside(q))
                        .is_some_and(|hit| !wall(hit.cell) && inside(hit.cell))
                {
                    e.attack_hit = true;
                    damage += config.damage;
                }
            }
            if e.kind == Kind::Poludnitsa && e.mode == Mode::Attack && e.lunge_launched {
                if let Some(blade) =
                    crate::poludnitsa::blade(e.position, e.facing_right, e.mode_age)
                {
                    if !e.attack_hit
                        && let Some(p) = player
                    {
                        let inside = |q: [i32; 2]| {
                            (q[0] as f32) >= p.x - 6.0
                                && (q[0] as f32) <= p.x + 6.0
                                && (q[1] as f32) >= p.y - 2.0
                                && (q[1] as f32) <= p.y + 21.0
                        };
                        let wall = |q: [i32; 2]| {
                            world.solid(q[0], q[1])
                                || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                        };
                        let segments = [
                            [blade[0], blade[1]],
                            [e.last_sickle.unwrap_or(blade[1]), blade[1]],
                        ];
                        if crate::raycast::trace(blade[0], [p.x, p.y + 9.0], wall).is_none()
                            && segments.iter().any(|s| {
                                crate::raycast::trace(s[0], s[1], |q| wall(q) || inside(q))
                                    .is_some_and(|hit| !wall(hit.cell) && inside(hit.cell))
                            })
                        {
                            e.attack_hit = true;
                            damage += config.damage;
                        }
                    }
                    e.last_sickle = Some(blade[1]);
                } else {
                    e.last_sickle = None;
                }
            }
            if e.kind == Kind::Leshy
                && e.mode == Mode::Attack
                && !e.attack_hit
                && e.mode_age >= 0.22
            {
                e.attack_hit = true;
                if let Some(p) = player
                    && (p.x - e.position[0]).abs() < config.attack_range + 3.0
                    && (p.y + 19.0 - e.position[1] - e.kind.height()).abs() < 14.0
                    && crate::raycast::trace(
                        [e.position[0], e.position[1] + 10.0],
                        [p.x, p.y + 8.0],
                        |q| {
                            world.solid(q[0], q[1])
                                || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                        },
                    )
                    .is_none()
                {
                    damage += config.damage;
                }
            }
            if let Some(thread) = &mut e.thread {
                let side = if thread.right { 1.0 } else { -1.0 };
                thread.update(
                    [e.position[0] + side * 5.0, e.position[1] + 10.0],
                    e.mode_age,
                    |q| {
                        world.solid(q[0], q[1])
                            || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                    },
                );
                if !e.attack_hit
                    && player
                        .is_some_and(|p| thread.hits([p.x - 4.0, p.y], [p.x + 4.0, p.y + 19.0]))
                {
                    e.attack_hit = true;
                    damage += config.damage;
                }
            }
            if self.probes.len() < 32 {
                self.probes.push([
                    e.position[0] as i32,
                    (e.position[1] + e.kind.height() * 0.5) as i32,
                    e.id as i32,
                    6,
                ]);
            }
        }
        self.resolve_prop_impacts(physics, tick);
        damage
    }
}
