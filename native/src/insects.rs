//! Persistent lightweight flying entities. No Rapier bodies or frame-time spawning.
use crate::{
    engine::{
        drive::DrivenAxis,
        fields::Fields,
        flows::{FlowResponse, Flows},
        material::FieldResponse,
    },
    glow::Glow,
    noise::Noise,
    particle_contacts::SolidQuery,
    simulation::Player,
    world::World,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
pub const MAX_INSECTS: usize = 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Fly,
    Firefly,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Species {
    pub speed: f32,
    pub roam_speed: f32,
    pub reaction_radius: f32,
    pub slow_player_speed: f32,
    pub memory_seconds: f32,
    pub glow: Glow,
    pub burn_seconds: f32,
    pub shelter_radius: f32,
    pub flow_response: FlowResponse,
    pub field_response: FieldResponse,
}
impl Default for Species {
    fn default() -> Self {
        crate::game_data::insect_defaults("fly")
    }
}
impl Species {
    pub fn valid(&self) -> bool {
        [
            self.speed,
            self.roam_speed,
            self.reaction_radius,
            self.slow_player_speed,
            self.memory_seconds,
            self.burn_seconds,
            self.shelter_radius,
        ]
        .into_iter()
        .all(f32::is_finite)
            && (1.0..=70.0).contains(&self.speed)
            && (1.0..=self.speed).contains(&self.roam_speed)
            && (8.0..=200.0).contains(&self.reaction_radius)
            && (0.0..=70.0).contains(&self.slow_player_speed)
            && (0.0..=5.0).contains(&self.memory_seconds)
            && (0.1..=3.0).contains(&self.burn_seconds)
            && (16.0..=256.0).contains(&self.shelter_radius)
            && self.glow.valid()
            && self.flow_response.valid()
            && self.field_response.valid()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub fly: Species,
    pub firefly: Species,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            fly: crate::game_data::insect_defaults("fly"),
            firefly: crate::game_data::insect_defaults("firefly"),
        }
    }
}
impl Settings {
    pub fn species(&self, kind: Kind) -> &Species {
        match kind {
            Kind::Fly => &self.fly,
            Kind::Firefly => &self.firefly,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Insect {
    pub id: u32,
    #[serde(default)]
    pub glow: Glow,
    pub kind: Kind,
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    #[serde(default, skip_serializing_if = "no_external_velocity")]
    pub field_drive: [DrivenAxis; 2],
    pub home: [f32; 2],
    pub age: f32,
    pub pursuit: f32,
    pub reacting: bool,
    #[serde(default)]
    pub raining: bool,
    #[serde(default)]
    pub sheltered: bool,
    #[serde(default)]
    pub shelter: Option<[f32; 2]>,
    #[serde(default)]
    pub burning: f32,
    #[serde(default)]
    pub heat: f32,
}
fn no_external_velocity(v: &[DrivenAxis; 2]) -> bool {
    v.iter().all(DrivenAxis::is_zero)
}
/// Borrowed registries, never cloned or serialized per insect.
#[derive(Clone, Copy)]
pub struct FlightForces<'a> {
    pub fields: &'a Fields,
    pub flows: &'a Flows,
}
impl Insect {
    pub fn appearance(&self) -> Glow {
        if self.burning <= 0.0 {
            return self.glow;
        }
        let profile = crate::catalog::get().fire_glow;
        Glow {
            intensity: profile.intensity * 1.3,
            color: std::array::from_fn(|i| {
                ([255u16, 126, 30][i] * profile.color[i] as u16 / 255) as u8
            }),
            radius: profile.radius.min(4.0),
        }
    }
    pub fn pulse(&self) -> f32 {
        if self.burning > 0.0 {
            return 1.0;
        }
        0.3 + 0.7 * (self.age * 2.3 + self.id as f32 * 1.73).sin().powi(2)
    }
    pub fn visible(&self, camera: [f32; 2], margin: f32) -> bool {
        self.position[0] >= camera[0] - margin
            && self.position[0] < camera[0] + 400.0 + margin
            && self.position[1] >= camera[1] - margin
            && self.position[1] < camera[1] + 300.0 + margin
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Insects {
    pub entities: Vec<Insect>,
    pub generated: BTreeSet<i32>,
    next_id: u32,
    #[serde(skip)]
    pub probes: Vec<[i32; 4]>,
    #[serde(skip)]
    pub force_queries: [usize; 2],
    #[serde(skip)]
    pub ashes: Vec<[f32; 2]>,
    #[serde(skip)]
    pub(crate) shelters: Vec<crate::insect_environment::Shelter>,
    #[serde(skip)]
    pub(crate) shelter_tick: u64,
    #[serde(skip)]
    pub(crate) exposure: std::collections::HashMap<u32, crate::insect_environment::Exposure>,
    #[serde(skip)]
    pub(crate) probe_cursor: usize,
    #[serde(skip)]
    pub(crate) flame_sources: Vec<crate::fire::FireSource>,
}
fn direction(delta: [f32; 2], phase: f32) -> [f32; 2] {
    let len = delta[0].hypot(delta[1]);
    if len < 0.001 {
        [phase.cos(), phase.sin()]
    } else {
        [delta[0] / len, delta[1] / len]
    }
}
impl Insects {
    pub fn spawn(&mut self, kind: Kind, position: [f32; 2]) -> Option<u32> {
        if self.entities.len() >= MAX_INSECTS || !position.into_iter().all(f32::is_finite) {
            return None;
        }
        self.next_id = self.next_id.checked_add(1)?;
        let id = self.next_id;
        self.entities.push(Insect {
            id,
            glow: crate::catalog::get().insects.species(kind).glow,
            kind,
            position,
            home: position,
            velocity: [0.0; 2],
            field_drive: Default::default(),
            age: 0.0,
            pursuit: 0.0,
            reacting: false,
            raining: false,
            sheltered: false,
            shelter: None,
            burning: 0.0,
            heat: 0.0,
        });
        Some(id)
    }
    pub fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        self.entities.len() <= MAX_INSECTS
            && self.generated.iter().all(|&s| (0..128).contains(&s))
            && self.entities.iter().all(|e| {
                e.glow.valid()
                    && e.id > 0
                    && e.id <= self.next_id
                    && ids.insert(e.id)
                    && e.position
                        .into_iter()
                        .chain(e.velocity)
                        .chain(e.field_drive.map(|v| v.0))
                        .chain(e.home)
                        .chain([e.age, e.pursuit, e.burning, e.heat])
                        .chain(e.shelter.into_iter().flatten())
                        .all(f32::is_finite)
                    && e.field_drive.iter().all(|v| v.0.abs() <= 240.0)
                    && e.age >= 0.0
                    && (0.0..=3.0).contains(&e.burning)
                    && (0.0..=1.0).contains(&e.heat)
                    && (0.0..=5.0).contains(&e.pursuit)
            })
    }
    pub fn populate(&mut self, world: &World, camera: [f32; 2], contacts: &impl SolidQuery) {
        let noise = Noise(world.terrain.seed ^ 0xf17e09);
        for section in ((camera[0] - 48.0) as i32).div_euclid(128).max(0)
            ..=((camera[0] + 448.0) as i32).div_euclid(128).min(127)
        {
            if self.generated.contains(&section) {
                continue;
            }
            let ground = world.terrain.surface(section * 128 + 64);
            if (ground as f32) < camera[1] - 80.0 || (ground as f32) > camera[1] + 380.0 {
                continue;
            }
            if !world
                .chunks
                .contains_key(&World::location(section * 128 + 64, ground - 24).0)
            {
                continue;
            }
            self.generated.insert(section);
            for j in 0..5 {
                let x = section * 128 + 10 + (noise.hash(section, j) % 108) as i32;
                let mut y =
                    world.terrain.surface(x) - 18 - (noise.hash(section, j + 29) % 60) as i32;
                for _ in 0..8 {
                    if !world.solid(x, y) && !contacts.point_solid(x as f32, y as f32) {
                        break;
                    }
                    y -= 6;
                }
                if !world.solid(x, y) && !contacts.point_solid(x as f32, y as f32) {
                    self.spawn(
                        if j < 3 { Kind::Fly } else { Kind::Firefly },
                        [x as f32, y as f32],
                    );
                }
            }
        }
    }
    pub fn step(
        &mut self,
        world: &World,
        contacts: &impl SolidQuery,
        player: Option<&Player>,
        camera: [f32; 2],
        wind: f32,
        dt: f32,
    ) {
        self.step_with_forces(world, contacts, player, camera, (wind, dt), None);
    }
    pub fn step_with_forces(
        &mut self,
        world: &World,
        contacts: &impl SolidQuery,
        player: Option<&Player>,
        camera: [f32; 2],
        (wind, dt): (f32, f32),
        forces: Option<FlightForces<'_>>,
    ) {
        self.force_queries = [0; 2];
        if self.entities.is_empty() || dt <= 0.0 || !dt.is_finite() {
            return;
        }
        let config = &crate::catalog::get().insects;
        let profiles = [&config.fly, &config.firefly];
        // Enclose the visible rectangle with its 48px simulation margin.
        let center = [camera[0] + 200.0, camera[1] + 150.0];
        let radial = profiles.map(|p| {
            forces.is_some_and(|f| {
                f.fields
                    .intersects_circle(center, 320.0, p.field_response, None)
            })
        });
        let flowing = forces.is_some_and(|f| f.flows.intersects_circle(center, 320.0, None));
        let rates = profiles.map(|p| p.flow_response.linear_drag * dt);
        let response = 1.0 - (-7.0 * dt).exp();
        let carry_decay = (-2.0 * dt).exp();
        for e in &mut self.entities {
            if !e.visible(camera, 48.0) {
                continue;
            }
            e.age += dt;
            let kind = match e.kind {
                Kind::Fly => 0,
                Kind::Firefly => 1,
            };
            let p = profiles[kind];
            let driven = radial[kind]
                || (flowing && rates[kind] > 0.0)
                || !no_external_velocity(&e.field_drive);
            if driven {
                // Recover the self-propelled component before applying its speed cap.
                for (v, carry) in e.velocity.iter_mut().zip(e.field_drive) {
                    *v -= carry.0;
                }
            }
            let phase = e.age * 2.9 + e.id as f32 * 2.399;
            let wander = [
                e.home[0] + phase.cos() * 18.0,
                e.home[1] + (phase * 0.73).sin() * 12.0,
            ];
            let mut delta = [wander[0] - e.position[0], wander[1] - e.position[1]];
            let mut speed = p.roam_speed;
            e.reacting = false;
            e.pursuit = (e.pursuit - dt).max(0.0);
            if let Some(player) = player.filter(|_| !e.raining && e.burning <= 0.0) {
                let target = [player.x, player.y + 5.0];
                let to = [target[0] - e.position[0], target[1] - e.position[1]];
                let distance = to[0].hypot(to[1]);
                if distance < p.reaction_radius
                    && crate::raycast::trace(e.position, target, |q| world.solid(q[0], q[1]))
                        .is_none()
                {
                    match e.kind {
                        Kind::Fly => {
                            if player.vx.hypot(player.vy) <= p.slow_player_speed {
                                e.pursuit = p.memory_seconds;
                            }
                            if e.pursuit > 0.0 {
                                delta = [to[0] + phase.cos() * 9.0, to[1] + phase.sin() * 7.0];
                                speed = p.speed;
                                e.reacting = true;
                            }
                        }
                        Kind::Firefly => {
                            delta = [-to[0] + phase.cos() * 3.0, -to[1] + phase.sin() * 3.0];
                            speed = p.speed;
                            e.reacting = true;
                        }
                    }
                } else {
                    e.pursuit = 0.0;
                }
            }
            if e.raining {
                e.pursuit = 0.0;
                e.reacting = false;
                if let Some(target) = e.shelter {
                    delta = [
                        target[0] - e.position[0] + phase.cos() * 1.2,
                        target[1] - e.position[1] + phase.sin() * 0.8,
                    ];
                    speed = if delta[0].hypot(delta[1]) < 5.0 {
                        p.roam_speed * 0.25
                    } else {
                        p.speed
                    };
                } else {
                    speed = p.roam_speed * 0.5;
                }
            }
            if e.burning > 0.0 {
                delta = [(phase * 3.0).sin() * 9.0, 18.0];
                speed = p.speed;
                e.pursuit = 0.0;
            }
            let dir = direction(delta, phase);
            let desired = [
                dir[0] * speed + wind.clamp(-40.0, 40.0) * 0.08,
                dir[1] * speed,
            ];
            for (v, want) in e.velocity.iter_mut().zip(desired) {
                *v += (want - *v) * response;
            }
            let length = e.velocity[0].hypot(e.velocity[1]);
            if length > p.speed {
                e.velocity = e.velocity.map(|v| v * p.speed / length);
            }
            let command = e.velocity;
            if driven {
                let carry = e.field_drive.each_mut().map(|v| v.begin(carry_decay));
                let mut velocity = std::array::from_fn(|i| command[i] + carry[i]);
                let acceleration = if radial[kind] {
                    self.force_queries[0] += 1;
                    forces
                        .unwrap()
                        .fields
                        .acceleration(e.position, p.field_response, None)
                } else {
                    [0.0; 2]
                };
                for i in 0..2 {
                    velocity[i] += acceleration[i] * dt;
                }
                let medium = if flowing && rates[kind] > 0.0 {
                    self.force_queries[1] += 1;
                    forces.unwrap().flows.sample(e.position, None)
                } else {
                    Default::default()
                };
                let delta = medium.delta_velocity(velocity, rates[kind]);
                for i in 0..2 {
                    // Bound only externally carried velocity, not the flight command.
                    let external = (velocity[i] + delta[i] - command[i]).clamp(-240.0, 240.0);
                    let external = if external.abs() < 0.01 { 0.0 } else { external };
                    e.field_drive[i].finish(command[i] + external, command[i], external - carry[i]);
                    e.velocity[i] = command[i] + e.field_drive[i].0;
                }
            }
            let next = [
                e.position[0] + e.velocity[0] * dt,
                e.position[1] + e.velocity[1] * dt,
            ];
            let blocked = |q: [i32; 2]| {
                world.solid(q[0], q[1])
                    || contacts.point_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
            };
            if let Some(hit) = crate::raycast::trace(e.position, next, blocked) {
                e.position = [
                    hit.point[0] + hit.normal[0] * 0.25,
                    hit.point[1] + hit.normal[1] * 0.25,
                ];
                if driven {
                    // Steering may turn at a wall; wind momentum must not rotate with it.
                    let turned = [-command[1], command[0]];
                    for (i, value) in turned.into_iter().enumerate() {
                        if hit.normal[i] != 0.0 {
                            e.field_drive[i] = Default::default();
                        }
                        e.velocity[i] = value + e.field_drive[i].0;
                    }
                } else {
                    e.velocity = [-e.velocity[1], e.velocity[0]];
                }
            } else {
                e.position = next;
            }
        }
    }
}
