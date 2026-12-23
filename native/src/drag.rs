//! Nearby pickup toggled with G. A soft physical joint carries the object overhead.
use crate::{
    physics::{PX, Physics},
    world::World,
};
use rapier2d::prelude::*;

#[derive(Default)]
pub(crate) struct DragState {
    down: bool,
    grab: Option<Grab>,
}
struct Grab {
    id: u32,
    body: RigidBodyHandle,
    carrier: RigidBodyHandle,
    joint: ImpulseJointHandle,
    player_joint: ImpulseJointHandle,
    local: Vector,
    radius: f32,
    lifted: bool,
}
impl Physics {
    pub fn release_drag(&mut self) {
        if let Some(g) = self.drag.grab.take() {
            self.scene.remove_impulse_joint(g.joint);
            self.scene.remove_impulse_joint(g.player_joint);
            self.scene.remove_body(g.carrier);
        }
    }
    pub fn grab_info(&self) -> Option<(u32, [f32; 2])> {
        let g = self.drag.grab.as_ref()?;
        let p = self
            .props
            .iter()
            .find(|p| p.id == g.id && p.handle == g.body && !p.passable && p.physics_enabled)?;
        let b = self.scene.bodies.get(p.handle)?;
        if !b.is_dynamic() || !b.is_enabled() || self.scene.impulse_joints.get(g.joint).is_none() {
            return None;
        }
        let q = b.position().transform_point(g.local) * PX;
        Some((g.id, [q.x, q.y]))
    }
    pub fn update_drag(&mut self, player: [f32; 2], pressed: bool, world: &World, dt: f32) {
        let rising = pressed && !self.drag.down;
        self.drag.down = pressed;
        if !player.iter().all(|x| x.is_finite()) {
            self.release_drag();
            return;
        }
        if self.drag.grab.is_some() && self.grab_info().is_none() {
            self.release_drag();
        }
        if rising {
            if self.drag.grab.is_some() {
                self.release_drag();
                return;
            }
            // Measure reach from the player's capsule to actual solid colliders,
            // rather than object centres or empty regions in a raster's bounds.
            let selected = self
                .props
                .iter()
                .filter(|p| !p.passable && p.physics_enabled)
                .filter_map(|p| {
                    let b = self.scene.bodies.get(p.handle)?;
                    if !b.is_dynamic() || !b.is_enabled() {
                        return None;
                    }
                    let mut nearest = f32::INFINITY;
                    for &h in b.colliders() {
                        let c = self.scene.colliders.get(h)?;
                        if c.is_sensor() {
                            continue;
                        }
                        for dy in [4.0, 9.5, 15.0] {
                            let from = Vector::new(player[0], player[1] + dy);
                            let to =
                                c.shape().project_point(c.position(), from / PX, true).point * PX;
                            let distance = (to - from).length();
                            if distance > 16.0 || distance >= nearest {
                                continue;
                            }
                            let steps = distance.ceil().max(1.0) as usize;
                            let clear = (1..steps).all(|i| {
                                let q = from + (to - from) * (i as f32 / steps as f32);
                                !world.solid(q.x.floor() as i32, q.y.floor() as i32)
                            });
                            if clear {
                                nearest = distance;
                            }
                        }
                    }
                    nearest
                        .is_finite()
                        .then_some((nearest, p.id, p.handle, p.size, b.mass()))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            if let Some((_, id, body, size, mass)) = selected {
                let b = &self.scene.bodies[body];
                let centre = b.center_of_mass();
                let local = b.position().inverse_transform_point(centre);
                let carrier = self
                    .scene
                    .insert_body(RigidBodyBuilder::kinematic_position_based().translation(centre));
                let mass = mass.clamp(1.0, 70.0);
                let joint = GenericJointBuilder::new(JointAxesMask::empty())
                    .local_anchor1(Vector::ZERO)
                    .local_anchor2(local)
                    .motor_position(JointAxis::LinX, 0.0, mass * 1600.0, mass * 80.0)
                    .motor_position(JointAxis::LinY, 0.0, mass * 1600.0, mass * 80.0)
                    .motor_model(JointAxis::LinX, MotorModel::ForceBased)
                    .motor_model(JointAxis::LinY, MotorModel::ForceBased)
                    .motor_max_force(JointAxis::LinX, 6000.0)
                    .motor_max_force(JointAxis::LinY, 6000.0);
                let joint = self.scene.insert_impulse_joint(carrier, body, joint);
                // While carried, the item must not lift the player by pushing
                // from below. This empty joint only disables their mutual contacts.
                let player_joint = self.scene.insert_impulse_joint(
                    self.player,
                    body,
                    GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false),
                );
                self.drag.grab = Some(Grab {
                    id,
                    body,
                    carrier,
                    joint,
                    player_joint,
                    local,
                    radius: size[0].hypot(size[1]) * 0.5 + local.length() * PX,
                    lifted: false,
                });
                self.scene.bodies[body].wake_up(true);
            }
        }
        if let Some(g) = &mut self.drag.grab {
            let anchor = self.scene.bodies[g.body]
                .position()
                .transform_point(g.local)
                * PX;
            // First lift vertically beside the player, then move over the head.
            // This avoids pulling a crate sideways through the character's body.
            if anchor.y + g.radius < player[1] - 1.0 {
                g.lifted = true;
            }
            let target = Vector::new(
                if g.lifted { player[0] } else { anchor.x },
                player[1] - g.radius - 6.0,
            ) / PX;
            let carrier = &mut self.scene.bodies[g.carrier];
            let delta = target - carrier.translation();
            let delta = delta * (200.0 * dt.max(0.0) / PX / delta.length().max(0.001)).min(1.0);
            carrier.set_next_kinematic_translation(carrier.translation() + delta);
            if (anchor / PX - target).length() * PX > 120.0 {
                self.release_drag();
            }
        }
    }
}
