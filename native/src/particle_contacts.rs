//! Rebuilt after body motion/destruction; immutable during the particle phase.
//! Buckets preserve prop order, including which moving surface wins a contact.
use crate::physics::{PX, Physics};
use std::collections::HashMap;
const SIDE: f32 = 32.0;
pub trait SolidQuery {
    fn point_solid(&self, x: f32, y: f32) -> bool;
}
impl SolidQuery for Physics {
    fn point_solid(&self, x: f32, y: f32) -> bool {
        Physics::point_solid(self, x, y)
    }
}
#[derive(Default)]
pub struct ParticleIndex {
    bins: HashMap<(i32, i32), Vec<usize>>,
}
pub struct ParticleContacts<'a> {
    index: &'a ParticleIndex,
    physics: &'a Physics,
}
impl ParticleIndex {
    pub fn rebuild(&mut self, physics: &Physics) {
        self.rebuild_for(physics, false);
    }
    pub fn rebuild_chemical(&mut self, physics: &Physics) {
        self.rebuild_for(physics, true);
    }
    fn rebuild_for(&mut self, physics: &Physics, chemical: bool) {
        for bin in self.bins.values_mut() {
            bin.clear();
        }
        for (i, p) in physics.props.iter().enumerate() {
            if !chemical && (p.passable || !p.physics_enabled) {
                continue;
            }
            let b = &physics.scene.bodies[p.handle];
            let t = b.translation() * PX;
            // Match both reference narrow-phase bounds, including deformation
            // and the 1.5px moving-surface contact probes.
            let extent = ((p.size[0] + p.size[1]) * 0.5
                + p.skeleton.as_ref().map_or(0.0, |r| r.displacement_extent())
                + 1.0)
                .max(p.size[0].hypot(p.size[1]) * 0.5 + 2.0);
            let min = (
                ((t.x - extent) / SIDE).floor() as i32,
                ((t.y - extent) / SIDE).floor() as i32,
            );
            let max = (
                ((t.x + extent) / SIDE).floor() as i32,
                ((t.y + extent) / SIDE).floor() as i32,
            );
            for y in min.1..=max.1 {
                for x in min.0..=max.0 {
                    self.bins.entry((x, y)).or_default().push(i);
                }
            }
        }
        self.bins.retain(|_, bin| !bin.is_empty());
    }
    pub fn contacts<'a>(&'a self, physics: &'a Physics) -> ParticleContacts<'a> {
        ParticleContacts {
            index: self,
            physics,
        }
    }
}
impl ParticleContacts<'_> {
    fn candidates(&self, x: f32, y: f32) -> &[usize] {
        self.index
            .bins
            .get(&(((x / SIDE).floor() as i32), ((y / SIDE).floor() as i32)))
            .map_or(&[], Vec::as_slice)
    }
    pub fn chemical_at(&self, x: f32, y: f32) -> Option<(u32, i32, i32, u8)> {
        self.candidates(x, y)
            .iter()
            .find_map(|&i| self.physics.chemical_at_prop(&self.physics.props[i], x, y))
    }
    /// Raster-aware precipitation query includes passable foliage on all object planes.
    pub fn snow_at(&self, x: f32, y: f32) -> Option<(u32, [f32; 2])> {
        self.candidates(x, y).iter().rev().find_map(|&i| {
            let p = &self.physics.props[i];
            let b = self.physics.scene.bodies.get(p.handle)?;
            if !b.is_enabled() {
                return None;
            }
            let q = b
                .position()
                .inverse_transform_point(rapier2d::prelude::Vector::new(x / PX, y / PX))
                * PX;
            let q = p.unbend([q.x, q.y]);
            let hit = p.raster.as_ref().map_or_else(
                || self.physics.prop_solid(p, x, y, false),
                |r| r.at(q[0], q[1]) != 0,
            );
            hit.then_some((p.id, q))
        })
    }
    pub fn rain_solid(&self, x: f32, y: f32) -> bool {
        self.candidates(x, y).iter().any(|&i| {
            let p = &self.physics.props[i];
            p.render_layer() == 0 && self.physics.prop_solid(p, x, y, false)
        })
    }
    pub fn contact_velocity(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        self.candidates(x, y).iter().find_map(|&i| {
            self.physics
                .prop_contact_velocity(&self.physics.props[i], x, y)
        })
    }
    pub fn moving_contact(&self, x: f32, y: f32) -> bool {
        self.contact_velocity(x, y).is_some()
    }
    pub fn spark_surface(&self, x: f32, y: f32) -> Option<(u8, [f32; 2])> {
        self.candidates(x, y).iter().find_map(|&i| {
            let p = &self.physics.props[i];
            if !self.physics.prop_solid(p, x, y, false) {
                return None;
            }
            let b = &self.physics.scene.bodies[p.handle];
            let centre = b.translation() * PX;
            let local = b
                .position()
                .inverse_transform_point(rapier2d::prelude::Vector::new(x / PX, y / PX))
                * PX;
            let material = if p.construction[0] > 0.0 {
                p.construction[2] as u8
            } else if let Some(r) = &p.raster {
                let q = p.unbend([local.x, local.y]);
                r.at(q[0], q[1])
            } else if matches!(
                p.kind,
                crate::physics::BodyKind::Crate
                    | crate::physics::BodyKind::Beam
                    | crate::physics::BodyKind::WoodFragment
            ) {
                8
            } else {
                2
            };
            Some((
                material,
                [
                    b.linvel().x * PX - b.angvel() * (y - centre.y),
                    b.linvel().y * PX + b.angvel() * (x - centre.x),
                ],
            ))
        })
    }
}
impl SolidQuery for ParticleContacts<'_> {
    fn point_solid(&self, x: f32, y: f32) -> bool {
        self.candidates(x, y)
            .iter()
            .any(|&i| self.physics.prop_solid(&self.physics.props[i], x, y, false))
    }
}
