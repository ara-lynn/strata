//! Vertical one-way contact policy for actors and one-way supports. Collision
//! groups and tolerances are supplied by the adapter, not material/species IDs.
use rapier2d::prelude::*;
pub struct OneWayContacts {
    pub actors: Group,
    pub platforms: Group,
    pub skin: f32,
    pub min_up_normal: f32,
    pub dt: f32,
}
impl PhysicsHooks for OneWayContacts {
    fn modify_solver_contacts(&self, ctx: &mut ContactModificationContext) {
        let a = &ctx.colliders[ctx.collider1];
        let b = &ctx.colliders[ctx.collider2];
        // Broad membership masks (ALL) are not actor identity. Only the
        // explicitly assigned classes participate in this one-way policy.
        let platform_first = if a
            .active_hooks()
            .contains(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            && a.collision_groups().memberships == self.platforms
            && b.collision_groups().memberships == self.actors
        {
            true
        } else if b
            .active_hooks()
            .contains(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            && b.collision_groups().memberships == self.platforms
            && a.collision_groups().memberships == self.actors
        {
            false
        } else {
            return;
        };
        let (actor, platform) = if platform_first { (b, a) } else { (a, b) };
        let motion = |c: &Collider| {
            c.parent()
                .and_then(|h| ctx.bodies.get(h))
                .map_or((Vector::ZERO, 0.0, Vector::ZERO), |b| {
                    (b.linvel(), b.angvel(), b.center_of_mass())
                })
        };
        let am = motion(actor);
        let pm = motion(platform);
        let Some(r) = ctx.rigid_mut() else {
            return;
        };
        let normal = if platform_first {
            *r.normal
        } else {
            -*r.normal
        };
        if normal.y > -self.min_up_normal {
            r.solver_contacts.clear();
            *r.user_data = 0;
            return;
        }
        let supported = *r.user_data == 1;
        r.solver_contacts.retain(|c| {
            let (ap, pp) = if platform_first {
                (c.anchor2, c.anchor1)
            } else {
                (c.anchor1, c.anchor2)
            };
            let velocity = |m: (Vector, Real, Vector), point: Vector| {
                let arm = point - m.2;
                m.0 + Vector::new(-arm.y, arm.x) * m.1
            };
            // Compare actual shape contact points along the surface normal.
            // A capsule's AABB bottom is not its contact point on a slope; that
            // vertical approximation dropped support at collider seams.
            let separating_speed = (velocity(am, ap) - velocity(pm, pp)).dot(normal);
            let previous_gap = c.dist - separating_speed * self.dt;
            previous_gap >= -self.skin || supported && c.dist >= -self.skin * 4.0
        });
        *r.user_data = u32::from(!r.solver_contacts.is_empty());
    }
}
