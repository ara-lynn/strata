pub const FRAME_WIDTH: usize = 18;
pub const FRAME_HEIGHT: usize = 18;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    4, 4, 5, 6, 1, 1, 4, 3, 1, 5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/raven.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 20.0,
        speed: 84.0,
        notice_radius: 85.0,
        damage: 0.0,
        attack_cooldown: 1.0,
        jump_speed: 120.0,
        attack_range: 16.0,
        lunge_speed: 0.0,
    }
}

use crate::{
    kikimora::{Enemy, Mode},
    physics::{BodyKind, PX, Physics},
    simulation::Player,
    world::World,
};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub enum Perch {
    Body { id: u32, local: [f32; 2] },
    Canopy { id: u32, local: [f32; 2] },
    Ground { cell: [i32; 2] },
}
impl Perch {
    pub fn valid(&self) -> bool {
        match self {
            Self::Body { id, local } | Self::Canopy { id, local } => {
                *id > 0 && local.iter().all(|v| v.is_finite() && v.abs() <= 512.0)
            }
            Self::Ground { cell } => {
                cell[0] >= 0 && cell[0] < 16384 && cell[1] >= 0 && cell[1] < 5120
            }
        }
    }
    pub fn point(&self, world: &World, physics: &Physics) -> Option<[f32; 2]> {
        match self {
            Self::Ground { cell } => world
                .solid(cell[0], cell[1])
                .then_some([cell[0] as f32 + 0.5, cell[1] as f32]),
            Self::Body { id, local } | Self::Canopy { id, local } => {
                let p = physics.props.iter().find(|p| p.id == *id)?;
                if matches!(self, Self::Canopy { .. })
                    && (p.kind != BodyKind::Tree || p.raster.is_none())
                {
                    return None;
                }
                let b = physics.scene.bodies.get(p.handle)?;
                if !b.is_enabled() || (b.linvel() * PX).length() > 50.0 || b.angvel().abs() > 1.0 {
                    return None;
                }
                if let Some(r) = &p.raster {
                    let x = (local[0] + p.size[0] * 0.5).floor() as i32;
                    let y = (local[1] + p.size[1] * 0.5).floor() as i32;
                    if x < 0
                        || y < 0
                        || x >= r.width as i32
                        || y >= r.height as i32
                        || if matches!(self, Self::Canopy { .. }) {
                            canopy_density(r, x, y) < 4
                        } else {
                            matches!(r.cells[y as usize * r.width + x as usize], 0 | 14)
                                || (y > 0
                                    && !matches!(
                                        r.cells[(y as usize - 1) * r.width + x as usize],
                                        0 | 14
                                    ))
                        }
                    {
                        return None;
                    }
                }
                let q = p.skeleton.as_ref().map_or(*local, |rig| rig.bend(*local));
                let v = b
                    .position()
                    .transform_point(Vector::new(q[0] / PX, q[1] / PX))
                    * PX;
                Some([v.x, v.y])
            }
        }
    }
}
fn canopy_density(r: &crate::fracture::Raster, x: i32, y: i32) -> usize {
    [-3, 0, 3]
        .into_iter()
        .flat_map(|dy| [-3, 0, 3].map(|dx| (x + dx, y + dy)))
        .filter(|&(x, y)| {
            x >= 0
                && y >= 0
                && x < r.width as i32
                && y < r.height as i32
                && matches!(r.cells[y as usize * r.width + x as usize], 14 | 15)
        })
        .count()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Flight {
    pub target: [f32; 2],
    pub search_in: f32,
    pub rest: f32,
    pub landed: bool,
    #[serde(default)]
    pub burst: f32,
    pub perch: Option<Perch>,
}
impl Flight {
    pub fn new(position: [f32; 2]) -> Self {
        Self {
            target: [position[0] + 45.0, position[1] - 20.0],
            search_in: 0.7,
            rest: 0.0,
            landed: false,
            burst: 0.0,
            perch: None,
        }
    }
    pub fn valid(&self) -> bool {
        self.target.iter().all(|v| v.is_finite())
            && self.search_in.is_finite()
            && self.rest.is_finite()
            && self.burst.is_finite()
            && (0.0..=1.0).contains(&self.burst)
            && (0.0..=10.0).contains(&self.search_in)
            && (0.0..=10.0).contains(&self.rest)
            && self.perch.as_ref().is_none_or(Perch::valid)
            && (!self.landed || self.perch.is_some())
    }
    pub fn take_off(&mut self) {
        self.perch = None;
        self.landed = false;
        self.search_in = 1.0;
        self.rest = 0.0;
    }
}
// A short local spring impulse and a few real leaf particles, once per transition.
fn rustle(perch: &Perch, world: &World, physics: &mut Physics, side: f32, departing: bool) {
    let Perch::Canopy { id, local } = perch else {
        return;
    };
    let Some(point) = perch.point(world, physics) else {
        return;
    };
    if let Some(prop) = physics.props.iter_mut().find(|p| p.id == *id)
        && let Some(rig) = prop.skeleton.as_mut()
        && !rig.bones.is_empty()
    {
        let index = rig.nearest(*local);
        for (i, bone) in rig.bones.iter_mut().enumerate().skip(1) {
            if i == index || (bone.b[0] - local[0]).hypot(bone.b[1] - local[1]) < 28.0 {
                bone.velocity =
                    (bone.velocity + side * if departing { 0.9 } else { 0.4 }).clamp(-1.4, 1.4);
            }
        }
    }
    physics.shed_leaves(*id, point[0], point[1], if departing { 15.0 } else { 9.0 });
}
fn body_candidates(world: &World, physics: &Physics, from: [f32; 2]) -> Vec<Perch> {
    let mut result = Vec::with_capacity(48);
    for p in physics
        .props
        .iter()
        .filter(|p| {
            matches!(
                p.kind,
                BodyKind::Tree | BodyKind::Outcrop | BodyKind::Rock | BodyKind::StoneFragment
            )
        })
        .take(256)
    {
        let Some(b) = physics.scene.bodies.get(p.handle) else {
            continue;
        };
        let centre = b.translation() * PX;
        if ((centre.x - from[0]).abs() - p.size[0] * 0.5)
            .max(0.0)
            .hypot(((centre.y - from[1]).abs() - p.size[1] * 0.5).max(0.0))
            > 180.0
            || !b.is_enabled()
        {
            continue;
        }
        let Some(r) = &p.raster else {
            result.push(Perch::Body {
                id: p.id,
                local: [0.0, -p.size[1] * 0.5],
            });
            continue;
        };
        if p.kind == BodyKind::Tree {
            let mut added = 0;
            for y in (4..r.height.saturating_sub(4)).step_by((r.height / 18).max(4)) {
                for x in (4..r.width.saturating_sub(4)).step_by((r.width / 16).max(4)) {
                    if added < 12 && result.len() < 48 && canopy_density(r, x as i32, y as i32) >= 7
                    {
                        result.push(Perch::Canopy {
                            id: p.id,
                            local: [
                                x as f32 + 0.5 - p.size[0] * 0.5,
                                y as f32 + 0.5 - p.size[1] * 0.5,
                            ],
                        });
                        added += 1;
                    }
                }
            }
        }
        let points: Vec<_> = if p.kind == BodyKind::Tree {
            if let Some(rig) = &p.skeleton {
                rig.bones
                    .iter()
                    .step_by((rig.bones.len() / 12).max(1))
                    .take(12)
                    .map(|b| [b.b[0] + p.size[0] * 0.5, b.b[1] + p.size[1] * 0.5])
                    .collect()
            } else {
                vec![[p.size[0] * 0.5, 0.0]]
            }
        } else {
            vec![
                [p.size[0] * 0.25, 0.0],
                [p.size[0] * 0.5, 0.0],
                [p.size[0] * 0.75, 0.0],
            ]
        };
        for q in points {
            let x = (q[0] as i32).clamp(0, r.width as i32 - 1) as usize;
            let start = if p.kind == BodyKind::Tree {
                (q[1] as i32 - 12).max(0) as usize
            } else {
                0
            };
            let end = if p.kind == BodyKind::Tree {
                (q[1] as usize + 13).min(r.height)
            } else {
                r.height
            };
            if let Some(y) = (start..end).find(|&y| {
                !matches!(r.cells[y * r.width + x], 0 | 14)
                    && (y == 0 || matches!(r.cells[(y - 1) * r.width + x], 0 | 14))
            }) {
                let candidate = Perch::Body {
                    id: p.id,
                    local: [x as f32 + 0.5 - p.size[0] * 0.5, y as f32 - p.size[1] * 0.5],
                };
                if candidate.point(world, physics).is_some() {
                    result.push(candidate);
                }
            }
        }
        if result.len() >= 48 {
            break;
        }
    }
    result
}
pub fn choose_perch(
    world: &World,
    physics: &Physics,
    from: [f32; 2],
    player: Option<&Player>,
) -> Option<Perch> {
    let mut candidates = body_candidates(world, physics, from);
    if candidates.is_empty() {
        for dx in (-96..=96).step_by(24) {
            let x = (from[0] as i32 + dx).clamp(0, 16383);
            for y in (from[1] as i32 + 8)..(from[1] as i32 + 160).min(5119) {
                if world.solid(x, y) && !world.solid(x, y - 1) {
                    candidates.push(Perch::Ground { cell: [x, y] });
                    break;
                }
            }
        }
    }
    candidates
        .into_iter()
        .filter_map(|p| {
            let q = p.point(world, physics)?;
            let target = [q[0], q[1] - 6.2];
            if player.is_some_and(|v| (v.x - target[0]).hypot(v.y - target[1]) < 65.0) {
                return None;
            }
            if crate::raycast::trace(
                [from[0], from[1] + 3.0],
                [target[0], target[1] + 3.0],
                |c| {
                    world.solid(c[0], c[1])
                        || physics.point_actor_solid(c[0] as f32 + 0.5, c[1] as f32 + 0.5)
                },
            )
            .is_some()
            {
                return None;
            }
            let score = (target[0] - from[0]).hypot(target[1] - from[1]);
            if score > 200.0 {
                return None;
            }
            Some((
                score
                    - if matches!(p, Perch::Canopy { .. }) {
                        140.0
                    } else {
                        0.0
                    },
                p,
            ))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}
pub fn step(
    e: &mut Enemy,
    world: &World,
    physics: &mut Physics,
    handle: RigidBodyHandle,
    player: Option<&Player>,
    dt: f32,
) {
    let mut flight = e.flight.take().unwrap_or_else(|| Flight::new(e.position));
    let cfg = e.kind.settings();
    e.alert = (e.alert - dt).max(0.0);
    flight.search_in = (flight.search_in - dt).max(0.0);
    flight.burst = (flight.burst - dt).max(0.0);
    let canopy = flight.landed && matches!(flight.perch, Some(Perch::Canopy { .. }));
    if let Some(p) = player
        && (if canopy {
            (p.x - e.position[0]).abs() < 48.0 && (p.y - e.position[1]).abs() < 180.0
        } else {
            (p.x - e.position[0]).hypot(p.y - e.position[1]) < cfg.notice_radius
        })
        && crate::raycast::trace(e.position, [p.x, p.y + 8.0], |q| world.solid(q[0], q[1]))
            .is_none()
    {
        e.alert = 1.2;
        e.last_seen = [p.x, p.y];
    }
    if e.hurt > 0.0 || e.alert > 0.0 || e.burning > 0.0 {
        if flight.landed {
            if let Some(perch) = &flight.perch {
                rustle(
                    perch,
                    world,
                    physics,
                    if e.position[0] >= e.last_seen[0] {
                        1.0
                    } else {
                        -1.0
                    },
                    true,
                );
            }
            flight.burst = 0.45;
        }
        flight.take_off();
        let side = if (e.position[0] - e.last_seen[0]).abs() < 1.0 {
            if e.id.is_multiple_of(2) { 1.0 } else { -1.0 }
        } else {
            (e.position[0] - e.last_seen[0]).signum()
        };
        flight.target = [e.position[0] + side * 70.0, (e.position[1] - 30.0).max(4.0)];
    }
    if let Some(perch) = &flight.perch {
        if let Some(q) = perch.point(world, physics) {
            flight.target = [q[0], q[1] - 6.2];
        } else {
            flight.take_off();
        }
    }
    if flight.landed {
        flight.rest = (flight.rest - dt).max(0.0);
        if flight.rest == 0.0 {
            if let Some(perch) = &flight.perch {
                rustle(
                    perch,
                    world,
                    physics,
                    if e.id.is_multiple_of(2) { 1.0 } else { -1.0 },
                    true,
                );
            }
            flight.burst = 0.45;
            flight.take_off();
            flight.target = [
                e.position[0] + if e.id.is_multiple_of(2) { 65.0 } else { -65.0 },
                (e.position[1] - 35.0).max(4.0),
            ];
        }
    }
    if !flight.landed && flight.perch.is_none() && flight.search_in == 0.0 && e.alert == 0.0 {
        flight.perch = choose_perch(world, physics, e.position, player);
        flight.search_in = 2.0;
        if let Some(q) = flight.perch.as_ref().and_then(|p| p.point(world, physics)) {
            flight.target = [q[0], q[1] - 6.2];
        }
    }
    let delta = [
        flight.target[0] - e.position[0],
        flight.target[1] - e.position[1],
    ];
    let distance = delta[0].hypot(delta[1]);
    if !flight.landed && flight.perch.is_some() && distance < 1.5 {
        flight.landed = true;
        flight.rest =
            3.0 + (crate::noise::Noise(e.id).hash((e.age * 60.0) as i32, 47) % 600) as f32 / 100.0;
        if let Some(perch) = &flight.perch {
            rustle(
                perch,
                world,
                physics,
                if e.facing_right { 1.0 } else { -1.0 },
                false,
            );
        }
    }
    let mut desired = if flight.landed {
        [0.0; 2]
    } else {
        let speed = (distance * 4.0).min(cfg.speed);
        [
            delta[0] / distance.max(0.001) * speed,
            delta[1] / distance.max(0.001) * speed,
        ]
    };
    if !flight.landed {
        if flight.burst > 0.0 {
            desired = [
                (flight.target[0] - e.position[0]).signum() * cfg.speed * 2.0,
                -cfg.speed * 1.2,
            ];
        }
        let ahead = [
            e.position[0] + desired[0] * 0.25,
            e.position[1] + 3.0 + desired[1] * 0.25,
        ];
        if crate::raycast::trace([e.position[0], e.position[1] + 3.0], ahead, |q| {
            world.solid(q[0], q[1])
                || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
        })
        .is_some()
        {
            desired[0] *= 0.25;
            desired[1] = -cfg.speed;
        }
        if distance < 5.0 && flight.perch.is_none() {
            flight.target = [
                e.home[0] + (e.age * 0.7 + e.id as f32).sin() * 70.0,
                (e.home[1] - 15.0 + (e.age * 0.9).cos() * 15.0).max(4.0),
            ];
        }
    }
    let body = &mut physics.scene.bodies[handle];
    body.set_gravity_scale(0.0, false);
    if flight.landed {
        e.position = flight.target;
        body.set_translation(
            Vector::new(e.position[0] / PX, (e.position[1] + 3.0) / PX),
            true,
        );
        body.set_linvel(Vector::ZERO, true);
    } else {
        let old = body.linvel() * PX;
        let response = 1.0 - (-if flight.burst > 0.0 { 35.0 } else { 7.0 } * dt).exp();
        let v = Vector::new(
            old.x + (desired[0] - old.x) * response + e.knockback[0],
            old.y + (desired[1] - old.y) * response + e.knockback[1],
        );
        body.set_linvel(v / PX, true);
    }
    e.knockback[0] *= (-8.0 * dt).exp();
    e.knockback[1] = 0.0;
    e.grounded = flight.landed;
    if desired[0].abs() > 1.0 {
        e.facing_right = desired[0] > 0.0;
    }
    e.mode(if flight.landed {
        Mode::Rest
    } else {
        Mode::Walk
    });
    e.flight = Some(flight);
}
