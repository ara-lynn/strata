//! Bounded lava contact sampling. No raster-area scan or GPU readback is needed.
use crate::{
    fire::Fuel,
    physics::{BodyKind, PX, Prop},
    reactive_liquids::LAVA,
    world::World,
};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Motion {
    pub drag: f32,
    pub angular_drag: f32,
    pub support: f32,
    pub actor_speed: f32,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            drag: 12.0,
            angular_drag: 8.0,
            support: 0.90,
            actor_speed: 0.25,
        }
    }
}
impl Motion {
    pub fn valid(self) -> bool {
        self.drag.is_finite()
            && (0.0..=120.0).contains(&self.drag)
            && self.angular_drag.is_finite()
            && (0.0..=120.0).contains(&self.angular_drag)
            && self.support.is_finite()
            && (0.0..=1.0).contains(&self.support)
            && self.actor_speed.is_finite()
            && (0.05..=1.0).contains(&self.actor_speed)
    }
    pub fn configured() -> Self {
        crate::catalog::get()
            .material(LAVA)
            .liquid
            .and_then(|l| l.motion)
            .unwrap_or_default()
    }
    pub fn apply(self, b: &mut RigidBody, fraction: f32, dt: f32) {
        if fraction <= 0.0 || dt <= 0.0 {
            return;
        }
        let f = fraction.clamp(0.0, 1.0);
        b.set_linvel(b.linvel() * (-self.drag * f * dt).exp(), false);
        b.set_angvel(b.angvel() * (-self.angular_drag * f * dt).exp(), false);
        b.add_force(
            Vector::new(
                0.0,
                -b.mass() * crate::physics::GRAVITY * b.gravity_scale() * self.support * f,
            ),
            false,
        );
    }
}
#[derive(Default)]
pub struct Contact {
    pub fraction: f32,
    pub fuel: [Option<Fuel>; 4],
}
pub fn near(world: &World, camera: [f32; 2]) -> bool {
    let x = (camera[0] as i32).div_euclid(128);
    let y = (camera[1] as i32).div_euclid(128);
    (y - 1..=y + 3).any(|cy| {
        (x - 1..=x + 4).any(|cx| world.chunks.get(&(cx, cy)).is_some_and(|c| c.may_have_lava))
    })
}
pub fn actor_fraction(world: &World, x: f32, y: f32) -> f32 {
    let mut wet = 0;
    for dy in [1.0, 5.0, 9.0, 14.0, 18.0] {
        for dx in [-3.0, 0.0, 3.0] {
            wet += usize::from(
                world.get((x + dx).floor() as i32, (y + dy).floor() as i32) == Some(LAVA),
            );
        }
    }
    wet as f32 / 15.0
}
pub fn prop_contact(world: &World, p: &Prop, b: &RigidBody) -> Contact {
    let mut out = Contact::default();
    let mut total = 0;
    let mut wet = 0;
    let mut fuels = 0;
    // Odd grid includes the narrow trunk centre as well as the outer hull.
    for iy in 0..7 {
        for ix in 0..5 {
            let q = [
                -p.size[0] * 0.5 + 0.5 + (p.size[0] - 1.0) * ix as f32 / 4.0,
                -p.size[1] * 0.5 + 0.5 + (p.size[1] - 1.0) * iy as f32 / 6.0,
            ];
            let mat = p.raster.as_ref().map_or_else(
                || {
                    if matches!(
                        p.kind,
                        BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
                    ) {
                        8
                    } else {
                        2
                    }
                },
                |r| r.at(q[0], q[1]),
            );
            if mat == 0 {
                continue;
            }
            let solid = if p.construction[0] > 0.0 {
                q[0].abs() <= p.construction[0] * 0.5 && q[1].abs() <= p.construction[1] * 0.5
            } else if let Some(r) = &p.raster {
                if r.trunk.is_empty() {
                    mat != 14
                } else {
                    r.actor_solid_at(q[0], q[1])
                }
            } else {
                p.kind != BodyKind::Rock || q[0] * q[0] + q[1] * q[1] <= (p.size[0] * 0.5).powi(2)
            };
            if solid {
                total += 1;
            }
            let bent = p.bend(q);
            let pos = b
                .position()
                .transform_point(Vector::new(bent[0] / PX, bent[1] / PX))
                * PX;
            if world.get(pos.x.floor() as i32, pos.y.floor() as i32) != Some(LAVA) {
                continue;
            }
            if solid {
                wet += 1;
            }
            if fuels < 4 && p.destructible && matches!(mat, 8 | 14 | 15) {
                out.fuel[fuels] = Some(Fuel::Body(
                    p.id,
                    (q[0] + p.size[0] * 0.5).floor() as i32,
                    (q[1] + p.size[1] * 0.5).floor() as i32,
                ));
                fuels += 1;
            }
        }
    }
    out.fraction = wet as f32 / (total.max(1) as f32);
    out
}
