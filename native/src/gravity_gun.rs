//! STRATA's aimed tractor tool; only selection and game settings live here.
use crate::{
    physics::{PX, Physics},
    world::World,
};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnstickSettings {
    pub rocking: crate::engine::tractor::RockingProfile,
    pub occlusion_tolerance: f32,
}
fn legacy_unstick() -> UnstickSettings {
    static DATA: std::sync::OnceLock<UnstickSettings> = std::sync::OnceLock::new();
    *DATA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../games/strata/compat/gravity-gun-unstick-v1.json"
        ))
        .expect("legacy extraction")
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "legacy_unstick")]
    pub unstick: UnstickSettings,
    pub range: f32,
    pub hold_distance: f32,
    pub max_mass: f32,
    pub max_size: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_acceleration: f32,
    pub throw_speed: f32,
    pub break_distance: f32,
}
impl Default for Settings {
    fn default() -> Self {
        static DATA: std::sync::OnceLock<Settings> = std::sync::OnceLock::new();
        *DATA.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../games/strata/compat/gravity-gun-v1.json"
            ))
            .expect("gravity gun defaults")
        })
    }
}
impl Settings {
    pub fn valid(self) -> bool {
        [
            self.range,
            self.hold_distance,
            self.max_mass,
            self.max_size,
            self.stiffness,
            self.damping,
            self.max_acceleration,
            self.throw_speed,
            self.break_distance,
        ]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
            && self.range <= 400.0
            && self.hold_distance <= self.range
            && self.max_mass <= 10000.0
            && self.max_size <= 256.0
            && self.stiffness <= 200.0
            && self.damping <= 60.0
            && self.max_acceleration <= 10000.0
            && self.throw_speed <= 1000.0
            && self.break_distance >= self.range
            && self.break_distance <= 800.0
            && self.unstick.rocking.valid()
            && self.unstick.occlusion_tolerance.is_finite()
            && (0.0..=4.0).contains(&self.unstick.occlusion_tolerance)
    }
}
#[derive(Default)]
pub(crate) struct State {
    drive: Option<(RigidBodyHandle, Vector, f32)>,
    down: bool,
    held: Option<Held>,
}
struct Held {
    id: u32,
    body: RigidBodyHandle,
    player_joint: ImpulseJointHandle,
    settings: Settings,
    radius: f32,
    last_target: Option<Vector>,
    local_grip: Vector,
    rocking: crate::engine::tractor::RockingState,
    extracting: bool,
}
impl Physics {
    /// Apply once, after the usual force reset and before the rigid-body solve.
    pub fn apply_gravity_gun_force(&mut self) {
        if let Some((h, force, torque)) = self.gravity_gun.drive.take() {
            if let Some(b) = self.scene.bodies.get_mut(h) {
                b.add_force(force, true);
                b.add_torque(torque, true);
            }
        }
    }
    pub fn gravity_gun_info(&self) -> Option<(u32, [f32; 2])> {
        let g = self.gravity_gun.held.as_ref()?;
        let p = self
            .props
            .iter()
            .find(|p| p.id == g.id && p.handle == g.body && p.physics_enabled && !p.passable)?;
        let b = self.scene.bodies.get(p.handle)?;
        if !b.is_dynamic() || !b.is_enabled() {
            return None;
        }
        let q = b.center_of_mass() * PX;
        Some((g.id, [q.x, q.y]))
    }
    pub fn gravity_gun_grip(&self) -> Option<(u32, [f32; 2])> {
        let (id, _) = self.gravity_gun_info()?;
        let g = self.gravity_gun.held.as_ref()?;
        let p = self
            .scene
            .bodies
            .get(g.body)?
            .position()
            .transform_point(g.local_grip)
            * PX;
        Some((id, [p.x, p.y]))
    }
    pub fn gravity_gun_extracting(&self) -> bool {
        self.gravity_gun.held.as_ref().is_some_and(|g| g.extracting)
    }
    pub fn held_prop_id(&self) -> Option<u32> {
        self.grab_info()
            .or_else(|| self.gravity_gun_info())
            .map(|g| g.0)
    }
    pub fn cancel_gravity_gun(&mut self) {
        self.gravity_gun.drive = None;
        if let Some(g) = self.gravity_gun.held.take() {
            self.scene.remove_impulse_joint(g.player_joint);
        }
    }
    pub fn update_gravity_gun(
        &mut self,
        source: [f32; 2],
        aim: [f32; 2],
        active: bool,
        pressed: bool,
        world: &World,
        dt: f32,
    ) {
        // Pausing cannot acquire, throw or consume the button transition.
        if dt <= 0.0 {
            return;
        }
        self.gravity_gun.drive = None;
        if !active || !source.iter().chain(&aim).all(|v| v.is_finite()) {
            self.cancel_gravity_gun();
            self.gravity_gun.down = false;
            return;
        }
        let delta = Vector::new(aim[0] - source[0], aim[1] - source[1]);
        let length = delta.length();
        let dir = if length > 0.001 {
            delta / length
        } else {
            Vector::X
        };
        let rising = pressed && !self.gravity_gun.down;
        let falling = !pressed && self.gravity_gun.down;
        self.gravity_gun.down = pressed;
        if self.gravity_gun.held.is_some() && self.gravity_gun_info().is_none() {
            self.cancel_gravity_gun();
        }
        if falling {
            if let Some(g) = self.gravity_gun.held.take() {
                self.scene.remove_impulse_joint(g.player_joint);
                if let Some(b) = self.scene.bodies.get_mut(g.body) {
                    // Velocity change scales the impulse by actual mass. Never teleport the prop.
                    let desired = dir * (g.settings.throw_speed / PX);
                    b.apply_impulse((desired - b.linvel()) * b.mass(), true);
                }
            }
            return;
        }
        if rising && self.grab_info().is_none() {
            let settings = crate::game_data::live().gravity_gun;
            let end = Vector::from(source) + dir * length.min(settings.range);
            let wall_distance =
                crate::raycast::trace(source, [end.x, end.y], |c| world.solid(c[0], c[1]))
                    .map_or(length.min(settings.range), |h| {
                        (Vector::from(h.point) - Vector::from(source)).length()
                    });
            let ray = Ray::new(Vector::from(source) / PX, dir);
            // One bounded ray on the press edge; no scan while the tool is idle.
            let mut hit: Option<(f32, usize)> = None;
            for (i, p) in self.props.iter().enumerate() {
                if p.passable {
                    continue;
                }
                let Some(b) = self.scene.bodies.get(p.handle) else {
                    continue;
                };
                if !b.is_enabled() {
                    continue;
                }
                for &h in b.colliders() {
                    let Some(c) = self.scene.colliders.get(h) else {
                        continue;
                    };
                    if c.is_sensor() {
                        continue;
                    }
                    if let Some(t) =
                        c.shape()
                            .cast_ray(c.position(), &ray, wall_distance / PX, true)
                    {
                        if hit.is_none_or(|old| t < old.0) {
                            hit = Some((t, i));
                        }
                    }
                }
            }
            if let Some((hit_t, i)) = hit {
                let p = &self.props[i];
                let b = &self.scene.bodies[p.handle];
                if p.physics_enabled
                    && b.is_dynamic()
                    && b.mass() <= settings.max_mass
                    && p.size[0].max(p.size[1]) <= settings.max_size
                {
                    let (id, body, radius) = (p.id, p.handle, p.size[0].hypot(p.size[1]) * 0.5);
                    let local_grip = b.position().inverse_transform_point(
                        (Vector::from(source) + dir * (hit_t * PX - 0.6)) / PX,
                    );
                    let player_joint = self.scene.insert_impulse_joint(
                        self.player,
                        body,
                        GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false),
                    );
                    self.gravity_gun.held = Some(Held {
                        id,
                        body,
                        player_joint,
                        settings,
                        radius,
                        last_target: None,
                        local_grip,
                        rocking: Default::default(),
                        extracting: false,
                    });
                    self.scene.bodies[body].wake_up(true);
                }
            }
        }
        if let Some(g) = self.gravity_gun.held.as_mut() {
            let b = &self.scene.bodies[g.body];
            let q = b.center_of_mass() * PX;
            let distance = (q - Vector::from(source)).length();
            // A newly interposed terrain wall severs the link, rather than pulling through it.
            let grip = b.position().transform_point(g.local_grip) * PX;
            let mut blocked =
                crate::raycast::trace(source, [grip.x, grip.y], |c| world.solid(c[0], c[1]))
                    .is_some_and(|hit| {
                        (grip - Vector::from(hit.point)).length()
                            > g.settings.unstick.occlusion_tolerance
                    });
            if blocked && distance <= g.settings.break_distance {
                // Rotation can bury the original grip while another face is exposed.
                // Reattach only to an actual visible collider point of this same body.
                let from = Vector::from(source);
                let mut nearest = f32::INFINITY;
                let mut replacement = None;
                for &h in b.colliders() {
                    let Some(c) = self.scene.colliders.get(h) else {
                        continue;
                    };
                    if c.is_sensor() {
                        continue;
                    }
                    let to = c.shape().project_point(c.position(), from / PX, true).point * PX;
                    let d = (to - from).length();
                    if d >= nearest {
                        continue;
                    }
                    let exposed = to - (to - from) * (0.6 / d.max(0.6));
                    let occluded = crate::raycast::trace(source, [exposed.x, exposed.y], |q| {
                        world.solid(q[0], q[1])
                    })
                    .is_some_and(|hit| {
                        (exposed - Vector::from(hit.point)).length()
                            > g.settings.unstick.occlusion_tolerance
                    });
                    if !occluded {
                        nearest = d;
                        replacement = Some(b.position().inverse_transform_point(exposed / PX));
                    }
                }
                if let Some(local) = replacement {
                    g.local_grip = local;
                    blocked = false;
                }
            }
            if distance > g.settings.break_distance || blocked {
                self.cancel_gravity_gun();
                return;
            }
            let hold = g.settings.hold_distance + g.radius;
            let end = Vector::from(source) + dir * hold;
            let target = crate::raycast::trace(source, [end.x, end.y], |c| world.solid(c[0], c[1]))
                .map_or(end, |h| Vector::from(h.point) - dir * (g.radius + 1.0));
            let error = target - q;
            let target_velocity = g.last_target.map_or(Vector::ZERO, |last| {
                let v = (target - last) / dt;
                v * ((g.settings.max_acceleration / g.settings.damping) / v.length().max(0.001))
                    .min(1.0)
            });
            g.last_target = Some(target);
            let v = b.linvel() * PX - target_velocity;
            let assistance = g.rocking.step(
                &g.settings.unstick.rocking,
                [error.x, error.y],
                [v.x, v.y],
                dt,
            );
            g.extracting = assistance.active;
            let mut a = crate::engine::tractor::acceleration(
                [error.x, error.y],
                [v.x, v.y],
                g.settings.stiffness * assistance.pull_scale,
                g.settings.damping * assistance.pull_scale.sqrt(),
                g.settings.max_acceleration * assistance.pull_scale,
            );
            a[0] += assistance.acceleration[0];
            a[1] += assistance.acceleration[1];
            let mass = b.mass();
            let gravity = self.scene.gravity * b.gravity_scale();
            let inertia = mass * g.radius * g.radius / (3.0 * PX * PX);
            self.gravity_gun.drive = Some((
                g.body,
                (Vector::from(a) / PX - gravity) * mass,
                assistance.angular_acceleration * inertia,
            ));
        }
    }
}
