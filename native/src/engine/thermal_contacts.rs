//! Reuse mechanical contacts for a bounded thermal graph; no raster/world scans.
use rapier2d::prelude::*;
use std::collections::HashMap;
#[derive(Default)]
pub struct ThermalContacts {
    handles: HashMap<RigidBodyHandle, usize>,
    ids: HashMap<u32, usize>,
    pairs: Vec<(usize, usize)>,
}
impl ThermalContacts {
    /// Slots belong to the caller; pair order is deterministic and duplicates
    /// from many collider manifolds / a simultaneous weld are counted once.
    pub fn rebuild(
        &mut self,
        scene: &PhysicsWorld,
        bodies: impl IntoIterator<Item = (u32, RigidBodyHandle, usize)>,
        welds: impl IntoIterator<Item = (u32, u32)>,
    ) -> &[(usize, usize)] {
        self.handles.clear();
        self.ids.clear();
        self.pairs.clear();
        for (id, h, slot) in bodies {
            if scene.bodies.get(h).is_some_and(|b| b.is_enabled()) {
                self.handles.insert(h, slot);
                self.ids.insert(id, slot);
            }
        }
        if self.handles.len() < 2 {
            return &self.pairs;
        }
        for (&h, &a) in &self.handles {
            for &c in scene.bodies[h].colliders() {
                if scene.colliders[c].is_sensor() || !scene.colliders[c].is_enabled() {
                    continue;
                }
                for pair in scene.narrow_phase.contact_pairs_with(c) {
                    if !pair.has_any_active_contact() {
                        continue;
                    }
                    let other = if pair.collider1 == c {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    let Some(collider) = scene.colliders.get(other) else {
                        continue;
                    };
                    if collider.is_sensor() || !collider.is_enabled() {
                        continue;
                    }
                    if let Some(&b) = collider.parent().and_then(|h| self.handles.get(&h))
                        && a < b
                    {
                        self.pairs.push((a, b));
                    }
                }
            }
        }
        // Fixed joints suppress collision contacts but still conduct heat.
        for (a, b) in welds {
            if let (Some(&a), Some(&b)) = (self.ids.get(&a), self.ids.get(&b))
                && a != b
            {
                self.pairs.push((a.min(b), a.max(b)));
            }
        }
        self.pairs.sort_unstable();
        self.pairs.dedup();
        &self.pairs
    }
}
