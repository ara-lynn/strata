//! Rebuilt after body motion/destruction; immutable during the particle phase.
//! Buckets preserve prop order, including which moving surface wins a contact.
use crate::engine::cell_contacts::{CellContacts, overlaps_cell};
use crate::physics::{PX, Physics};
use std::collections::HashMap;
const SIDE: f32 = 32.0;
pub trait SolidQuery {
    /// False must prove that no cell in the inclusive rectangle overlaps a body.
    /// Unknown implementations retain exact probing through a conservative true.
    fn may_overlap_cells(&self, _min: [i32; 2], _max: [i32; 2]) -> bool {
        true
    }
    fn point_solid(&self, x: f32, y: f32) -> bool;
    /// A settled grain occupies a whole pixel, not just its centre.
    fn cell_overlap(&self, x: i32, y: i32) -> bool {
        [0.01, 0.5, 0.99].into_iter().any(|dx| {
            [0.01, 0.5, 0.99]
                .into_iter()
                .any(|dy| self.point_solid(x as f32 + dx, y as f32 + dy))
        })
    }
}
impl SolidQuery for Physics {
    fn may_overlap_cells(&self, min: [i32; 2], max: [i32; 2]) -> bool {
        self.props
            .iter()
            .filter(|p| !p.passable && p.physics_enabled)
            .any(|p| {
                let b = &self.scene.bodies[p.handle];
                b.is_enabled()
                    && b.colliders().iter().any(|&h| {
                        let c = &self.scene.colliders[h];
                        if c.is_sensor() {
                            return false;
                        }
                        crate::engine::cell_contacts::may_overlap_rect(&self.scene, h, min, max, PX)
                    })
            })
    }
    fn point_solid(&self, x: f32, y: f32) -> bool {
        Physics::point_solid(self, x, y)
    }
    fn cell_overlap(&self, x: i32, y: i32) -> bool {
        self.props
            .iter()
            .filter(|p| !p.passable && p.physics_enabled)
            .any(|p| {
                let b = &self.scene.bodies[p.handle];
                b.is_enabled()
                    && b.colliders().iter().any(|&h| {
                        !self.scene.colliders[h].is_sensor()
                            && overlaps_cell(&self.scene, h, x, y, PX)
                    })
            })
    }
}
#[derive(Default)]
pub struct ParticleIndex {
    bins: HashMap<(i32, i32), Vec<usize>>,
    signatures: Vec<u64>,
    solids: CellContacts,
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
        self.signatures.clear();
        for (i, p) in physics.props.iter().enumerate() {
            self.signatures.push(0);
            if !chemical && (p.passable || !p.physics_enabled) {
                continue;
            }
            let b = &physics.scene.bodies[p.handle];
            // Chemical queries never use sleep signatures. Passable trees are absent
            // from granular contacts, so do not walk their skeleton colliders here.
            if !chemical {
                let mut hash = p.id as u64;
                for v in [b.translation().x, b.translation().y, b.rotation().angle()] {
                    hash = hash.rotate_left(9) ^ v.to_bits() as u64;
                }
                for &h in b.colliders() {
                    let c = &physics.scene.colliders[h];
                    if !c.is_sensor() {
                        let (index, generation) = h.into_raw_parts();
                        hash = hash.rotate_left(11) ^ (index as u64 | ((generation as u64) << 32));
                        if let Some(pose) = c.position_wrt_parent() {
                            for v in [
                                pose.translation.x,
                                pose.translation.y,
                                pose.rotation.angle(),
                            ] {
                                hash = hash.rotate_left(7) ^ v.to_bits() as u64;
                            }
                        }
                    }
                }
                self.signatures[i] = hash;
            }
            let t = b.translation() * PX;
            // Match both reference narrow-phase bounds, including deformation
            // the 1.5px moving-surface probes and up to 6px of attached snow.
            let extent = ((p.size[0] + p.size[1]) * 0.5
                + p.skeleton.as_ref().map_or(0.0, |r| r.displacement_extent())
                + 8.0)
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
        self.solids.rebuild(
            &physics.scene,
            physics
                .props
                .iter()
                .filter(|p| !p.passable && p.physics_enabled)
                .map(|p| &physics.scene.bodies[p.handle])
                .filter(|b| b.is_enabled())
                .flat_map(|b| b.colliders().iter().copied()),
            PX,
        );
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
    pub fn support_stamp(&self, x: i32, y: i32) -> u64 {
        self.candidates(x as f32, y as f32)
            .iter()
            .fold(0u64, |h, &i| h.rotate_left(13) ^ self.index.signatures[i])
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
            self.physics.snow_at_prop(p, x, y).map(|q| (p.id, q))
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
    fn may_overlap_cells(&self, min: [i32; 2], max: [i32; 2]) -> bool {
        self.index.solids.may_overlap_cells(min, max)
    }
    fn cell_overlap(&self, x: i32, y: i32) -> bool {
        self.index.solids.overlaps(&self.physics.scene, x, y)
    }
    fn point_solid(&self, x: f32, y: f32) -> bool {
        self.candidates(x, y).iter().any(|&i| {
            let p = &self.physics.props[i];
            self.physics.prop_solid(p, x, y, false) || self.physics.prop_snow_solid(p, x, y)
        })
    }
}
