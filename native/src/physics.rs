//! Rapier rigid bodies in global coordinates. 16 world pixels = one physics metre.
use crate::fracture::{Raster, ReleasedPixel, debris, density};
use crate::{simulation::Player, terrain::CHUNK, world::World};
use bytemuck::{Pod, Zeroable};
use rapier2d::prelude::*;
use std::collections::HashMap;
#[cfg(test)]
#[path = "terrain_lifecycle_checks.rs"]
mod terrain_lifecycle_checks;
pub const PX: f32 = 16.0;
pub const GRAVITY: f32 = 1200.0 / PX;
pub const WATER_DENSITY: f32 = 30.0;
pub fn enabled_by_default() -> bool {
    true
}
pub const MAX_BODIES: usize = 256;
pub const MAX_STORED_BODIES: usize = 16_384;
pub const MAX_BODY_PIXELS: usize = 16_777_216;
// Standing wood is a sensor. Fallen trunks are one-way supports for actors.
fn wood_groups(tree: bool, actor: bool) -> InteractionGroups {
    let mut filter = Group::ALL;
    if !actor {
        filter &= !Group::GROUP_2;
    }
    InteractionGroups::new(
        if tree { Group::GROUP_3 } else { Group::GROUP_1 },
        filter,
        InteractionTestMode::And,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum BodyKind {
    Crate,
    Rock,
    Beam,
    WoodFragment,
    TerrainChunk,
    Tree,
    Stalactite,
    Outcrop,
    StoneFragment,
}
impl BodyKind {
    fn density(self) -> f32 {
        crate::catalog::get().body(self).density
    }
    pub fn size(self) -> [f32; 2] {
        crate::catalog::get().body(self).size
    }
    pub fn code(self) -> f32 {
        match self {
            Self::Crate => 0.0,
            Self::Rock => 1.0,
            Self::Beam => 2.0,
            Self::WoodFragment => 3.0,
            Self::TerrainChunk => 4.0,
            Self::Tree => 5.0,
            Self::Stalactite => 6.0,
            Self::Outcrop => 7.0,
            Self::StoneFragment => 8.0,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct BodyInstance {
    pub pose: [f32; 4],  // centre xy, cos, sin
    pub shape: [f32; 4], // dimensions, circle flag, material style
    pub meta: [f32; 4],  // stable ID, aabb half extents, reserved
    pub art: [f32; 4],   // packed raster offset, width, height, enabled
    pub motion: [f32; 4],
    pub construction: [f32; 4],
    pub texture: [f32; 4], // original material texture coordinates
    pub flex_left: [f32; 4],
    pub flex_right: [f32; 4],
    pub foliage_area: [f32; 4],
    pub foliage_motion: [f32; 4],
    pub skeleton: [f32; 4],
    pub glow: [f32; 4],
    pub glow_shape: [f32; 4],
}
#[derive(Clone, Copy)]
pub struct FluidSample {
    pub id: u32,
    pub area: f32,
    pub moment: f32,
    /// Mean exterior liquid velocity, world pixels per second.
    pub velocity: [f32; 2],
    pub x: f32,
    pub y: f32,
    pub tick: u64,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedProp {
    #[serde(default)]
    pub thermal: Option<crate::engine::thermal::ThermalState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<crate::glow::Glow>,
    #[serde(default)]
    pub wood_damage: Vec<[u16; 2]>,
    #[serde(default = "enabled_by_default")]
    pub physics_enabled: bool,
    #[serde(default = "enabled_by_default")]
    pub destructible: bool,
    pub id: u32,
    pub kind: BodyKind,
    pub size: [f32; 2],
    pub position: [f32; 2],
    pub angle: f32,
    pub velocity: [f32; 2],
    pub omega: f32,
    pub fixed: bool,
    pub sleeping: bool,
    pub passable: bool,
    pub foreground: bool,
    pub root: Option<[usize; 2]>,
    #[serde(default)]
    pub construction: [f32; 4],
    #[serde(default)]
    pub flex: [f32; 8],
    #[serde(default)]
    pub foliage: [f32; 8],
    #[serde(default)]
    pub skeleton: Option<crate::skeleton::Skeleton>,
    pub raster: Option<crate::save::PackedRaster>,
    #[serde(default)]
    pub fracture_cooldown: f32,
}
pub struct Prop {
    pub thermal: Option<crate::engine::thermal::ThermalState>,
    field_composition: crate::engine::material::ResponseMass,
    last_field_acceleration: [f32; 2],
    last_field_revision: u64,
    last_field_position: [f32; 2],
    pub glow: crate::glow::Glow,
    pub wood_damage: Vec<[u16; 2]>,
    pub physics_enabled: bool,
    pub destructible: bool,
    pub id: u32,
    pub kind: BodyKind,
    pub size: [f32; 2],
    pub handle: RigidBodyHandle,
    pub raster: Option<Raster>,
    pub passable: bool,
    pub foreground: bool,
    pub root: Option<[usize; 2]>,
    pub construction: [f32; 4],
    pub flex: [f32; 8],
    /// Local canopy contact: centre, radius, reserved, displacement and velocity.
    pub foliage: [f32; 8],
    pub skeleton: Option<crate::skeleton::Skeleton>,
    pub fracture_cooldown: f32,
    fluid: Option<FluidSample>,
    fluid_fraction: f32,
    fluid_drag: crate::engine::medium_drag::MediumDrag,
    fluid_load: crate::engine::medium_drag::LoadTracker,
}
impl Prop {
    #[inline]
    fn flow_rate(&self, mass: f32) -> f32 {
        self.field_composition.flow_response().linear_drag
            * (self.field_composition.reference_mass() as f32 / (PX * PX * mass.max(0.0001)))
            * 0.5
            * (self.size[0].recip() + self.size[1].recip())
            * (1.0 - self.fluid_fraction)
    }
    // Attachment state determines depth independently of creation order.
    // Detached solids share the actor plane; only attached scenery keeps depth.
    pub fn render_layer(&self) -> i8 {
        if matches!(self.kind, BodyKind::Crate | BodyKind::Rock | BodyKind::Beam) {
            return 0;
        }
        if self.kind == BodyKind::Outcrop && self.passable {
            return if self.foreground { 1 } else { -1 };
        }
        if self.kind == BodyKind::Tree || self.raster.as_ref().is_some_and(|r| !r.trunk.is_empty())
        {
            return if !self.passable {
                0
            } else if self.foreground {
                1
            } else {
                -1
            };
        }
        if self.passable { -1 } else { 0 }
    }
    pub fn unbend(&self, q: [f32; 2]) -> [f32; 2] {
        self.skeleton.as_ref().map_or_else(
            || crate::branches::unbend(q, self.size, self.flex),
            |s| s.unbend(q),
        )
    }
    pub fn bend(&self, q: [f32; 2]) -> [f32; 2] {
        self.skeleton.as_ref().map_or_else(
            || {
                [
                    q[0],
                    q[1] + crate::branches::offset(q, self.size, self.flex),
                ]
            },
            |s| s.bend(q),
        )
    }
}
struct Tile {
    revision: Option<u64>,
    rects: Vec<[i32; 4]>,
    colliders: Vec<ColliderHandle>,
}
struct SnowBody {
    rects: Vec<[f32; 4]>,
    colliders: Vec<ColliderHandle>,
}
struct FlowLoad {
    revision: u64,
    position: [f32; 2],
    sample: crate::engine::flows::FlowSample,
    acceleration: [f32; 2],
}
struct StreamTile {
    key: (i32, i32),
    solid: [u32; 32],
    resident: bool,
}
// Runtime-only evidence of an unchanged streamed equilibrium, never serialized.
struct StreamPartner {
    id: u32,
    position: [f32; 2],
    angle: f32,
    layout: crate::engine::restore_contacts::CollisionLayout,
}
struct StreamRest {
    terrain: Vec<StreamTile>,
    partners: Vec<StreamPartner>,
    gravity: Vector,
}
pub struct Physics {
    pub welds: crate::engine::welds::Welds,
    player_water_motion: Option<crate::engine::medium_drag::MediumSample>,
    pub flows: crate::engine::flows::Flows,
    flow_loads: HashMap<u32, FlowLoad>,
    flow_generation: u32,
    restored_flow_revision: Option<u64>,
    pub player_field_drive: crate::engine::drive::DrivenAxis,
    pub fields: crate::engine::fields::Fields,
    fields_applied_revision: u64,
    pub scene: PhysicsWorld,
    pub props: Vec<Prop>,
    dormant: crate::shared_map::SharedMap<crate::world::Key, Vec<SavedProp>>,
    stream_rest: HashMap<u32, StreamRest>,
    pending_stream_rest: Vec<(u32, StreamRest)>,
    pub player: RigidBodyHandle,
    terrain_needed: Vec<(i32, i32)>,
    terrain_seen: std::collections::HashSet<(i32, i32)>,
    tiles: HashMap<(i32, i32), Tile>,
    next_id: u32,
    snow_bodies: HashMap<u32, SnowBody>,
    pub released_pixels: Vec<ReleasedPixel>,
    pub debris_store: crate::debris_store::DebrisStore,
    leaf_event: u32,
    wood_support_checks: std::collections::VecDeque<u32>,
    pub(crate) gravity_gun: crate::gravity_gun::State,
    pub(crate) drag: crate::drag::DragState,
}
pub struct PhysicsStep {
    pub camera: [f32; 2],
    pub direction: f32,
    pub jump: bool,
    pub free_camera: bool,
    pub tick: u64,
    pub dt: f32,
}
struct FragmentMotion {
    centre: [f32; 2],
    angle: f32,
    velocity: Vector,
    omega: f32,
    old_com: Vector,
}
impl Physics {
    /// Explicit catalogue revision: retain geometry/poses and refresh affected
    /// active bodies only. Unchanged material/colour edits do no physical work.
    pub fn refresh_material_properties(&mut self, previous: &crate::catalog::Catalog) {
        let catalog = crate::catalog::get();
        let changed: [bool; 256] = std::array::from_fn(|i| {
            let a = previous.material(i as u8);
            let b = catalog.material(i as u8);
            a.density != b.density
                || a.friction != b.friction
                || previous.material_profile(i as u8) != catalog.material_profile(i as u8)
        });
        if !changed.iter().any(|v| *v) {
            return;
        }
        for p in &mut self.props {
            let fallback = catalog.body(p.kind).material.unwrap_or(2);
            let affected = p.raster.as_ref().map_or(changed[fallback as usize], |r| {
                r.cells.iter().any(|m| changed[*m as usize])
            });
            if !affected {
                continue;
            }
            p.field_composition = Default::default();
            if let Some(r) = &p.raster {
                for &m in &r.cells {
                    if m != 0 {
                        p.field_composition.add_profile(
                            f64::from(catalog.material(m).density),
                            catalog.material_profile(m),
                        );
                    }
                }
                if let Some(rig) = &mut p.skeleton {
                    rig.bind(r);
                }
            } else {
                p.field_composition.add_profile(
                    f64::from(p.size[0] * p.size[1] * catalog.material(fallback).density),
                    catalog.material_profile(fallback),
                );
            }
            p.last_field_revision = u64::MAX;
            for &handle in self.scene.bodies[p.handle].colliders() {
                let collider = &mut self.scene.colliders[handle];
                let mat = p.raster.as_ref().map_or(fallback, |r| {
                    let at = collider
                        .position_wrt_parent()
                        .map(|p| p.translation)
                        .unwrap_or_default();
                    let x = (at.x * PX + r.width as f32 * 0.5)
                        .floor()
                        .clamp(0.0, r.width as f32 - 1.0) as usize;
                    let y = (at.y * PX + r.height as f32 * 0.5)
                        .floor()
                        .clamp(0.0, r.height as f32 - 1.0) as usize;
                    let m = r.cells[y * r.width + x];
                    if m != 0 {
                        m
                    } else {
                        r.cells
                            .iter()
                            .copied()
                            .find(|m| *m != 0)
                            .unwrap_or(fallback)
                    }
                });
                if changed[mat as usize] {
                    let old = previous.material(mat).density;
                    let new = catalog.material(mat);
                    let density = if old > 0.0 {
                        collider.density() * new.density / old
                    } else {
                        new.density
                    };
                    collider.set_density(density);
                    collider.set_friction(new.friction);
                }
            }
            let body = &mut self.scene.bodies[p.handle];
            body.recompute_mass_properties_from_colliders(&self.scene.colliders);
            body.wake_up(true);
        }
    }

    fn surface_friction(&self, world: &World, feet: [f32; 2]) -> f32 {
        let mut result = 0.85f32;
        for dx in [-3.0, 0.0, 3.0] {
            let point = [feet[0] + dx, feet[1]];
            if let Some(mat) = world.get(point[0].floor() as i32, point[1].floor() as i32)
                && crate::reactive_liquids::solid_material(mat)
            {
                result = result.min(crate::catalog::get().material(mat).friction);
            }
            for p in self
                .props
                .iter()
                .filter(|p| p.physics_enabled && !p.passable)
            {
                let body = &self.scene.bodies[p.handle];
                if !body.is_enabled() {
                    continue;
                }
                let centre = body.translation() * PX;
                let reach = (p.size[0] + p.size[1]) * 0.5 + 1.0;
                if (centre.x - point[0]).abs() > reach || (centre.y - point[1]).abs() > reach {
                    continue;
                }
                let local = body
                    .position()
                    .inverse_transform_point(Vector::new(point[0], point[1]) / PX)
                    * PX;
                let mat = if let Some(r) = &p.raster {
                    if r.actor_solid_at(local.x, local.y) {
                        r.at(local.x, local.y)
                    } else {
                        0
                    }
                } else if local.x.abs() <= p.size[0] * 0.5 && local.y.abs() <= p.size[1] * 0.5 {
                    crate::catalog::get().body(p.kind).material.unwrap_or(2)
                } else {
                    0
                };
                if mat != 0 {
                    result = result.min(crate::catalog::get().material(mat).friction);
                }
            }
        }
        result
    }
    /// Validate an editor replacement before removing its current live body.
    pub fn check_restore(&self, saved: &SavedProp, replacing: Option<u32>) -> anyhow::Result<()> {
        let removed = self.props.iter().find(|p| Some(p.id) == replacing);
        anyhow::ensure!(
            self.props.len() - usize::from(removed.is_some()) < MAX_BODIES,
            "body storage limit exceeded"
        );
        anyhow::ensure!(
            !self
                .props
                .iter()
                .any(|p| p.id == saved.id && Some(p.id) != replacing),
            "duplicate body ID"
        );
        let mut staged = Self::new(0.0, 0.0);
        staged.restore_prop(saved.clone())?;
        let used: usize = self
            .props
            .iter()
            .filter(|p| Some(p.id) != replacing)
            .filter_map(|p| p.raster.as_ref())
            .map(|r| r.cells.len())
            .sum();
        let required = staged.props[0].raster.as_ref().map_or(0, |r| r.cells.len());
        anyhow::ensure!(
            used + required <= MAX_BODY_PIXELS,
            "body pixel storage limit exceeded"
        );
        Ok(())
    }
    pub fn stored_body_count(&self) -> usize {
        self.props.len() + self.dormant.values().map(Vec::len).sum::<usize>()
    }
    pub fn fresh_prop_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    pub fn delete_prop(&mut self, id: u32) -> bool {
        self.stream_rest.remove(&id);
        self.pending_stream_rest.retain(|(queued, _)| *queued != id);
        let Some(index) = self.props.iter().position(|p| p.id == id) else {
            for bodies in self.dormant.values_mut() {
                if let Some(i) = bodies.iter().position(|p| p.id == id) {
                    bodies.swap_remove(i);
                    return true;
                }
            }
            return false;
        };
        if self.gravity_gun_info().is_some_and(|g| g.0 == id) {
            self.cancel_gravity_gun();
        }
        if self.grab_info().is_some_and(|g| g.0 == id) {
            self.release_drag();
        }
        let p = self.props.swap_remove(index);
        self.wood_support_checks.retain(|&queued| queued != id);
        self.scene.remove_body(p.handle);
        true
    }
    fn save_prop(&self, p: &Prop) -> SavedProp {
        let b = &self.scene.bodies[p.handle];
        SavedProp {
            thermal: p.thermal,
            glow: Some(p.glow),
            wood_damage: p.wood_damage.clone(),
            id: p.id,
            physics_enabled: p.physics_enabled,
            destructible: p.destructible,
            kind: p.kind,
            fracture_cooldown: p.fracture_cooldown,
            size: p.size,
            position: [b.translation().x * PX, b.translation().y * PX],
            angle: b.rotation().angle(),
            velocity: [b.linvel().x, b.linvel().y],
            omega: b.angvel(),
            fixed: b.is_fixed(),
            sleeping: b.is_sleeping(),
            passable: p.passable,
            foreground: p.foreground,
            root: p.root,
            construction: p.construction,
            flex: p.flex,
            foliage: p.foliage,
            skeleton: p.skeleton.clone(),
            raster: p.raster.as_ref().map(crate::save::PackedRaster::pack),
        }
    }
    pub fn saved_prop(&self, id: u32) -> Option<SavedProp> {
        self.props
            .iter()
            .find(|p| p.id == id)
            .map(|p| self.save_prop(p))
            .or_else(|| {
                self.dormant
                    .values()
                    .flatten()
                    .find(|p| p.id == id)
                    .cloned()
            })
    }
    pub fn has_prop(&self, id: u32) -> bool {
        self.props.iter().any(|p| p.id == id) || self.dormant.values().flatten().any(|p| p.id == id)
    }
    pub fn saved_props(&self) -> Vec<SavedProp> {
        self.props
            .iter()
            .map(|p| self.save_prop(p))
            .chain(self.dormant.values().flatten().cloned())
            .collect()
    }
    /// A paused edit can change support after the last Rapier step. Do not
    /// serialize that stale sleep bit as a claim of solved equilibrium.
    fn snapshot_sleep_valid(
        &self,
        p: &Prop,
        world: &World,
        checked: &mut HashMap<(i32, i32), bool>,
    ) -> bool {
        let b = &self.scene.bodies[p.handle];
        let halo = self.scene.integration_parameters.prediction_distance() * PX + 1.0;
        let t = b.center_of_mass() * PX;
        let pos = [t.x, t.y];
        if p.last_field_revision != self.fields.revision() || p.last_field_position != pos {
            let a = self
                .fields
                .acceleration(pos, p.field_composition.response(), Some(p.id));
            if (a[0] - p.last_field_acceleration[0]).abs()
                + (a[1] - p.last_field_acceleration[1]).abs()
                > 0.01
            {
                return false;
            }
        }
        let old_flow = self.flow_loads.get(&p.id);
        if self
            .restored_flow_revision
            .is_some_and(|r| r != self.flows.revision())
            && old_flow.is_none()
        {
            return false;
        }
        if self.restored_flow_revision != Some(self.flows.revision())
            && old_flow.is_none_or(|c| c.revision != self.flows.revision() || c.position != pos)
            && (!self.flows.is_empty() || old_flow.is_some())
        {
            let dt = self.scene.integration_parameters.dt;
            if dt <= 0.0 || !dt.is_finite() {
                return false;
            }
            let v = b.linvel() * PX;
            let sample = self.flows.sample(pos, Some(p.id));
            let a = sample
                .delta_velocity([v.x, v.y], p.flow_rate(b.mass()) * dt)
                .map(|x| x / dt);
            let previous = old_flow.map_or([0.0; 2], |c| c.acceleration);
            if (a[0] - previous[0]).abs() + (a[1] - previous[1]).abs() > 0.01 {
                return false;
            }
        }
        let mut valid = b
            .colliders()
            .iter()
            .filter(|&&h| !self.scene.colliders[h].is_sensor())
            .all(|&h| {
                let c = &self.scene.colliders[h];
                let pose = *b.position() * *c.position_wrt_parent().unwrap();
                let aabb = c.shape().compute_aabb(&pose);
                let x0 = ((aabb.mins.x * PX - halo).floor() as i32).div_euclid(32);
                let x1 = ((aabb.maxs.x * PX + halo).floor() as i32).div_euclid(32);
                let y0 = ((aabb.mins.y * PX - halo).floor() as i32).div_euclid(32);
                let y1 = ((aabb.maxs.y * PX + halo).floor() as i32).div_euclid(32);
                (y0..=y1).all(|y| {
                    (x0..=x1).all(|x| {
                        *checked.entry((x, y)).or_insert_with(|| {
                            self.tiles
                                .get(&(x, y))
                                .is_some_and(|t| t.revision == Self::revision(world, x, y))
                        })
                    })
                })
            });
        if valid {
            valid = b.colliders().iter().all(|&h| {
                self.scene
                    .narrow_phase
                    .contact_pairs_with(h)
                    .filter(|pair| pair.has_any_active_contact())
                    .all(|pair| {
                        let other = if pair.collider1 == h {
                            pair.collider2
                        } else {
                            pair.collider1
                        };
                        let Some(c) = self.scene.colliders.get(other) else {
                            return false;
                        };
                        if c.is_sensor() || !c.is_enabled() {
                            return false;
                        }
                        c.parent().is_none_or(|owner| {
                            let body = &self.scene.bodies[owner];
                            body.is_enabled()
                                && c.position()
                                    == &(*body.position() * *c.position_wrt_parent().unwrap())
                        })
                    })
            });
        }
        valid
    }
    pub(crate) fn saved_props_for_snapshot(&self, world: &World) -> Vec<SavedProp> {
        let mut checked = HashMap::new();
        let invalid: std::collections::HashSet<_> = self
            .props
            .iter()
            .filter_map(|p| {
                let b = &self.scene.bodies[p.handle];
                (b.is_enabled()
                    && b.is_dynamic()
                    && b.is_sleeping()
                    && !self.snapshot_sleep_valid(p, world, &mut checked))
                .then_some(p.id)
            })
            .collect();
        let mut props = self.saved_props();
        for p in &mut props {
            if invalid.contains(&p.id) {
                p.sleeping = false;
            }
        }
        props
    }
    fn near_saved(p: &SavedProp, camera: [f32; 2], margin: f32) -> bool {
        let radius = p.size[0].hypot(p.size[1]) * 0.5
            + p.skeleton.as_ref().map_or(0.0, |s| s.displacement_extent());
        p.position[0] + radius >= camera[0] - margin
            && p.position[0] - radius <= camera[0] + 400.0 + margin
            && p.position[1] + radius >= camera[1] - margin
            && p.position[1] - radius <= camera[1] + 300.0 + margin
    }
    pub fn restore_for_view(&mut self, p: SavedProp, camera: [f32; 2]) -> anyhow::Result<()> {
        anyhow::ensure!(!self.has_prop(p.id), "duplicate body ID");
        anyhow::ensure!(
            self.stored_body_count() < MAX_STORED_BODIES,
            "persistent body limit exceeded"
        );
        if Self::near_saved(&p, camera, 160.0) && self.props.len() < MAX_BODIES - 16 {
            return self.restore_prop(p);
        }
        let mut check = Self::new(0.0, 0.0);
        check.restore_prop(p.clone())?;
        self.next_id = self.next_id.max(p.id + 1);
        let key = crate::world::World::location(p.position[0] as i32, p.position[1] as i32).0;
        self.dormant.entry(key).or_default().push(p);
        Ok(())
    }
    pub fn stream_bodies(&mut self, camera: [f32; 2]) {
        self.stream_bodies_inner(None, camera);
    }
    pub fn stream_bodies_in_world(&mut self, world: &World, camera: [f32; 2]) {
        self.stream_bodies_inner(Some(world), camera);
    }
    fn stream_bodies_inner(&mut self, world: Option<&World>, camera: [f32; 2]) {
        let held = self.held_prop_id();
        let ids: Vec<_> = self
            .props
            .iter()
            .filter(|p| Some(p.id) != held)
            .filter_map(|p| {
                let b = &self.scene.bodies[p.handle];
                let radius = p.size[0].hypot(p.size[1]) * 0.5
                    + p.skeleton.as_ref().map_or(0.0, |s| s.displacement_extent());
                let t = b.translation() * PX;
                (t.x + radius < camera[0] - 240.0
                    || t.x - radius > camera[0] + 640.0
                    || t.y + radius < camera[1] - 240.0
                    || t.y - radius > camera[1] + 540.0)
                    .then_some(p.id)
            })
            .take(16)
            .collect();
        // Capture the whole batch before removal can invalidate a partner's contacts.
        let outgoing: Vec<_> = ids
            .into_iter()
            .map(|id| {
                (
                    id,
                    world.and_then(|world| self.capture_stream_rest(id, world)),
                )
            })
            .collect();
        for (id, rest) in outgoing {
            let mut saved = self.saved_prop(id).unwrap();
            if rest.is_none() {
                saved.sleeping = false;
            }
            self.delete_prop(id);
            if let Some(rest) = rest {
                self.stream_rest.insert(id, rest);
            }
            let key =
                crate::world::World::location(saved.position[0] as i32, saved.position[1] as i32).0;
            self.dormant.entry(key).or_default().push(saved);
        }
        let mut waking = Vec::new();
        let available = (MAX_BODIES - 16).saturating_sub(self.props.len()).min(16);
        for bodies in self.dormant.values_mut() {
            let mut i = 0;
            while i < bodies.len() && waking.len() < available {
                if !Self::near_saved(&bodies[i], camera, 160.0) {
                    i += 1;
                    continue;
                }
                let ready = self.stream_rest.get(&bodies[i].id).is_none_or(|rest| {
                    world.is_none_or(|w| {
                        rest.terrain.iter().all(|tile| {
                            !tile.resident || Self::revision(w, tile.key.0, tile.key.1).is_some()
                        })
                    })
                });
                if ready {
                    waking.push(bodies.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            if waking.len() == available {
                break;
            }
        }
        self.dormant.retain(|_, v| !v.is_empty());
        for mut p in waking {
            let rest = self.stream_rest.remove(&p.id).filter(|_| world.is_some());
            if rest.is_none() {
                p.sleeping = false;
            }
            if self.restore_prop(p.clone()).is_err() {
                if let Some(rest) = rest {
                    self.stream_rest.insert(p.id, rest);
                }
                let key =
                    crate::world::World::location(p.position[0] as i32, p.position[1] as i32).0;
                self.dormant.entry(key).or_default().push(p);
            } else if let Some(rest) = rest {
                self.pending_stream_rest.push((p.id, rest));
            }
        }
    }
    fn capture_stream_rest(&self, id: u32, world: &World) -> Option<StreamRest> {
        let p = self.props.iter().find(|p| p.id == id)?;
        let b = &self.scene.bodies[p.handle];
        if !b.is_enabled()
            || !b.is_dynamic()
            || !b.is_sleeping()
            || !self.fields.is_empty()
            || !self.flows.is_empty()
        {
            return None;
        }
        let mut checked = HashMap::new();
        if !self.snapshot_sleep_valid(p, world, &mut checked) {
            return None;
        }
        let mut partners: Vec<StreamPartner> = Vec::new();
        for &h in b.colliders() {
            for pair in self
                .scene
                .narrow_phase
                .contact_pairs_with(h)
                .filter(|p| p.has_any_active_contact())
            {
                let other = if pair.collider1 == h {
                    pair.collider2
                } else {
                    pair.collider1
                };
                if let Some(owner) = self.scene.colliders[other].parent() {
                    if owner == p.handle {
                        continue;
                    }
                    let q = self.props.iter().find(|q| q.handle == owner)?;
                    if partners.iter().any(|partner| partner.id == q.id) {
                        continue;
                    }
                    let body = &self.scene.bodies[owner];
                    let t = body.translation() * PX;
                    partners.push(StreamPartner {
                        id: q.id,
                        position: [t.x, t.y],
                        angle: body.rotation().angle(),
                        layout: crate::engine::restore_contacts::collision_layout(
                            &self.scene,
                            owner,
                        )?,
                    });
                }
            }
        }
        partners.sort_by_key(|p| p.id);
        partners.dedup_by_key(|p| p.id);
        Some(StreamRest {
            terrain: checked
                .keys()
                .map(|&(x, y)| {
                    let mut solid = [0u32; 32];
                    for &[rx, ry, rw, rh] in &self.tiles[&(x, y)].rects {
                        let bits = (u32::MAX >> (32 - rw as u32)) << rx;
                        for row in &mut solid[ry as usize..(ry + rh) as usize] {
                            *row |= bits;
                        }
                    }
                    StreamTile {
                        key: (x, y),
                        solid,
                        resident: Self::revision(world, x, y).is_some(),
                    }
                })
                .collect(),
            partners,
            gravity: self.scene.gravity,
        })
    }
    fn stream_tile_unchanged(tile: &StreamTile, world: &World) -> bool {
        let mut materials = [0; 32];
        tile.solid.iter().enumerate().all(|(y, &expected)| {
            world.material_row(
                tile.key.0 * 32,
                tile.key.1 * 32 + y as i32,
                &mut materials,
                2,
            );
            let actual = materials.iter().enumerate().fold(0u32, |mask, (x, &mat)| {
                mask | (u32::from(crate::reactive_liquids::solid_material(mat)) << x)
            });
            actual == expected
        })
    }
    fn initialize_streamed_contacts(&mut self, world: &World) {
        if self.pending_stream_rest.is_empty() {
            return;
        }
        let mut candidates = Vec::new();
        for (id, rest) in std::mem::take(&mut self.pending_stream_rest) {
            let Some(p) = self.props.iter().find(|p| p.id == id) else {
                continue;
            };
            let valid = self.fields.is_empty()
                && self.flows.is_empty()
                && self.scene.gravity == rest.gravity
                && rest
                    .terrain
                    .iter()
                    .all(|tile| Self::stream_tile_unchanged(tile, world))
                && rest.partners.iter().all(|partner| {
                    self.props
                        .iter()
                        .find(|p| p.id == partner.id)
                        .is_some_and(|p| {
                            let b = &self.scene.bodies[p.handle];
                            let t = b.translation() * PX;
                            b.is_enabled()
                                && [t.x, t.y] == partner.position
                                && b.rotation().angle() == partner.angle
                                && crate::engine::restore_contacts::collision_layout(
                                    &self.scene,
                                    p.handle,
                                )
                                .is_some_and(|layout| layout == partner.layout)
                        })
                });
            if valid {
                candidates.push(p.handle);
            } else {
                self.scene.bodies[p.handle].wake_up(true);
            }
        }
        if !candidates.is_empty() {
            crate::engine::restore_contacts::initialize_selected(&mut self.scene, &candidates);
        }
    }
    pub fn restore_prop(&mut self, p: SavedProp) -> anyhow::Result<()> {
        anyhow::ensure!(p.glow.is_none_or(|g| g.valid()), "invalid object glow");
        anyhow::ensure!(
            p.id > 0 && p.id < u32::MAX && !self.has_prop(p.id),
            "duplicate body ID"
        );
        anyhow::ensure!(
            p.position
                .into_iter()
                .chain(p.velocity)
                .chain(p.size)
                .chain([p.angle, p.omega])
                .chain(p.flex)
                .chain(p.foliage)
                .all(f32::is_finite)
                && p.size.into_iter().all(|n| n > 0.0 && n <= 512.0),
            "invalid body pose"
        );
        let mut raster = p.raster.map(|r| r.unpack()).transpose()?;
        anyhow::ensure!(
            p.wood_damage.len() <= 256
                && p.wood_damage.iter().all(|xy| raster
                    .as_ref()
                    .is_some_and(|r| (xy[0] as usize) < r.width && (xy[1] as usize) < r.height)),
            "invalid wood damage history"
        );
        if let Some(r) = &mut raster
            && p.kind == BodyKind::Tree
        {
            r.infer_trunk();
        }
        if let Some(r) = &mut raster
            && r.colors.is_empty()
            && (p.kind == BodyKind::Tree
                || p.kind == BodyKind::TerrainChunk
                    && r.cells.iter().all(|m| matches!(*m, 0 | 8 | 14 | 15)))
        {
            crate::tree_art::paint_existing(r, 137);
        }

        if let (Some(root), Some(r)) = (p.root, raster.as_ref()) {
            anyhow::ensure!(root[0] < r.width && root[1] < r.height, "invalid tree root");
        }
        let circle_mask = if p.kind == BodyKind::Rock {
            raster.take()
        } else {
            None
        };
        let id = if let Some(r) = raster {
            self.insert_raster(
                r,
                FragmentMotion {
                    centre: p.position,
                    angle: p.angle,
                    velocity: Vector::ZERO,
                    omega: 0.0,
                    old_com: Vector::ZERO,
                },
            )
        } else {
            self.spawn_sized(p.kind, p.position[0], p.position[1], p.size, p.angle, None)
        }
        .ok_or_else(|| anyhow::anyhow!("body storage limit exceeded"))?;
        let prop = self.props.iter_mut().find(|q| q.id == id).unwrap();
        prop.thermal = p.thermal;
        if let Some(glow) = p.glow {
            anyhow::ensure!(glow.valid(), "invalid object glow");
            prop.glow = glow;
        }
        prop.id = p.id;
        prop.kind = p.kind;
        anyhow::ensure!(
            p.fracture_cooldown.is_finite() && p.fracture_cooldown >= 0.0,
            "invalid fracture cooldown"
        );
        prop.fracture_cooldown = p.fracture_cooldown;
        prop.passable = p.passable;
        prop.foreground = p.foreground;
        prop.root = p.root;
        prop.wood_damage = p.wood_damage.clone();
        prop.construction = p.construction;
        prop.flex = p.flex;
        prop.foliage = p.foliage;
        if let Some(r) = circle_mask {
            prop.field_composition = Default::default();
            for &mat in &r.cells {
                if mat != 0 {
                    let catalog_lease = crate::catalog::get();
                    let m = catalog_lease.material(mat);
                    prop.field_composition.add_profile(
                        f64::from(m.density),
                        crate::catalog::get().material_profile(mat),
                    );
                }
            }
            prop.raster = Some(r);
        }
        let b = &mut self.scene.bodies[prop.handle];
        if p.fixed {
            b.set_body_type(RigidBodyType::Fixed, true);
        }
        for &h in b.colliders() {
            let c = &mut self.scene.colliders[h];
            c.set_sensor(p.passable || c.user_data == 1);
        }
        self.configure_construction(p.id, p.construction);
        let b = &mut self.scene.bodies[self.props.iter().find(|q| q.id == p.id).unwrap().handle];
        b.set_linvel(Vector::new(p.velocity[0], p.velocity[1]), true);
        b.set_angvel(p.omega, true);
        if p.sleeping {
            b.sleep();
        }
        self.enable_skeleton(p.id, p.skeleton)?;
        self.configure_behavior(p.id, p.physics_enabled, p.destructible);
        self.next_id = self.next_id.max(p.id + 1);
        if p.kind == BodyKind::Tree
            && p.fixed
            && p.passable
            && p.physics_enabled
            && !p.wood_damage.is_empty()
        {
            self.wood_support_checks.push_back(p.id);
        }
        Ok(())
    }
    pub fn configure_glow(&mut self, id: u32, glow: crate::glow::Glow) {
        if !glow.valid() {
            return;
        }
        if let Some(p) = self.props.iter_mut().find(|p| p.id == id) {
            p.glow = glow;
            return;
        }
        for props in self.dormant.values_mut() {
            if let Some(p) = props.iter_mut().find(|p| p.id == id) {
                p.glow = Some(glow);
                return;
            }
        }
    }
    pub fn configure_behavior(&mut self, id: u32, physics_enabled: bool, destructible: bool) {
        if self.gravity_gun_info().is_some_and(|g| g.0 == id) {
            self.cancel_gravity_gun();
        }
        if self.grab_info().is_some_and(|g| g.0 == id) {
            self.release_drag();
        }
        if let Some(p) = self.props.iter_mut().find(|p| p.id == id) {
            if physics_enabled
                && !p.physics_enabled
                && p.kind == BodyKind::Tree
                && p.passable
                && !p.wood_damage.is_empty()
            {
                self.wood_support_checks.push_back(id);
            }
            p.physics_enabled = physics_enabled;
            p.destructible = destructible;
            let b = &mut self.scene.bodies[p.handle];
            b.set_enabled(physics_enabled);
            if !physics_enabled {
                b.set_linvel(Vector::ZERO, false);
                b.set_angvel(0.0, false);
            }
        }
    }
    pub fn uproot(&mut self, id: u32) {
        let Some(p) = self
            .props
            .iter_mut()
            .find(|p| p.id == id && p.passable && p.physics_enabled)
        else {
            return;
        };
        p.passable = false;
        p.root = None;
        let b = &mut self.scene.bodies[p.handle];
        b.set_body_type(RigidBodyType::Dynamic, true);
        for &h in b.colliders() {
            let c = &mut self.scene.colliders[h];
            c.set_sensor(c.user_data == 1);
            c.set_collision_groups(wood_groups(true, c.user_data != 1));
            c.set_active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS);
        }
        b.set_angvel(0.12, true);
        if let Some(rig) = &mut p.skeleton {
            rig.make_fallen();
            rig.update_colliders(&mut self.scene);
        }
    }
    pub fn configure_construction(&mut self, id: u32, data: [f32; 4]) {
        if data[0] <= 0.0 {
            return;
        }
        let Some(p) = self.props.iter_mut().find(|p| p.id == id) else {
            return;
        };
        p.construction = data;
        let handles = self.scene.bodies[p.handle].colliders().to_vec();
        for h in handles {
            self.scene.remove_collider(h);
        }
        let mass = p.raster.as_ref().map_or(1.0, |r| r.mass());
        let mut collider = ColliderBuilder::cuboid(data[0] * 0.5 / PX, data[1] * 0.5 / PX)
            .mass(mass)
            .friction(0.65)
            .restitution(0.0);
        if data[3] > 0.5 {
            collider = collider.collision_groups(InteractionGroups::new(
                Group::GROUP_4,
                Group::ALL & !Group::GROUP_2,
                InteractionTestMode::And,
            ));
        }
        self.scene.insert_collider(collider, Some(p.handle));
        self.scene.bodies[p.handle].recompute_mass_properties_from_colliders(&self.scene.colliders);
    }
    pub fn construction_fragment(&mut self, r: Raster, style: f32, passable: bool) -> Option<u32> {
        let core = [
            (r.width as f32 * 0.65).clamp(1.0, if passable { 3.0 } else { 12.0 }),
            (r.height as f32 * 0.65).clamp(1.0, if passable { 2.0 } else { 5.0 }),
            style,
            if passable { 1.0 } else { 0.0 },
        ];
        let id = self.spawn_raster(r)?;
        self.configure_construction(id, core);
        Some(id)
    }
    pub fn background_target(&self, x: f32, y: f32) -> Option<u32> {
        self.props.iter().rev().find_map(|p| {
            if !p.passable && p.physics_enabled {
                return None;
            }
            let b = &self.scene.bodies[p.handle];
            let local = b
                .position()
                .inverse_transform_point(Vector::new(x / PX, y / PX))
                * PX;
            let local = Vector::from(p.unbend([local.x, local.y]));
            let hit = p.raster.as_ref().map_or_else(
                || local.x.abs() <= p.size[0] * 0.5 && local.y.abs() <= p.size[1] * 0.5,
                |r| crate::branches::foliage_material(r, [local.x, local.y], p.foliage) != 0,
            );
            hit.then_some(p.id)
        })
    }
    pub fn background_hit(&self, id: u32, x: f32, y: f32) -> bool {
        self.props
            .iter()
            .find(|p| p.id == id)
            .is_some_and(|p| self.prop_hit(p, x, y))
    }
    /// Shared precise hit test for a known live prop; no repeated ID scan.
    pub fn prop_hit(&self, p: &Prop, x: f32, y: f32) -> bool {
        let local = self.scene.bodies[p.handle]
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let local = Vector::from(p.unbend([local.x, local.y]));
        p.raster.as_ref().map_or_else(
            || local.x.abs() <= p.size[0] * 0.5 && local.y.abs() <= p.size[1] * 0.5,
            |r| crate::branches::foliage_material(r, [local.x, local.y], p.foliage) != 0,
        )
    }
    /// Test only moving solid pixels near a loose cell; foliage has no contact force.
    pub fn contact_velocity(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        self.props
            .iter()
            .find_map(|p| self.prop_contact_velocity(p, x, y))
    }
    pub(crate) fn prop_contact_velocity(&self, p: &Prop, x: f32, y: f32) -> Option<[f32; 2]> {
        if p.passable || !p.physics_enabled {
            return None;
        }
        let b = &self.scene.bodies[p.handle];
        if b.linvel().length() * PX + b.angvel().abs() * p.size[0].max(p.size[1]) < 3.0 {
            return None;
        }
        let t = b.translation() * PX;
        if (t.x - x).abs().max((t.y - y).abs()) > p.size[0].hypot(p.size[1]) * 0.5 + 2.0 {
            return None;
        }
        let q = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let touching = if let Some(r) = &p.raster {
            [(0.0, 0.0), (-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)]
                .iter()
                .any(|&(dx, dy)| {
                    let local = if p.skeleton.as_ref().is_some_and(|s| s.fallen) {
                        [q.x + dx, q.y + dy]
                    } else {
                        p.unbend([q.x + dx, q.y + dy])
                    };
                    r.actor_solid_at(local[0], local[1])
                })
        } else if p.kind == BodyKind::Rock {
            (q.x / (p.size[0] * 0.5 + 1.5)).powi(2) + (q.y / (p.size[1] * 0.5 + 1.5)).powi(2) <= 1.0
        } else {
            q.x.abs() <= p.size[0] * 0.5 + 1.5 && q.y.abs() <= p.size[1] * 0.5 + 1.5
        };
        touching
            .then(|| {
                [
                    b.linvel().x * PX - b.angvel() * (y - t.y),
                    b.linvel().y * PX + b.angvel() * (x - t.x),
                ]
            })
            .filter(|v| v[0].hypot(v[1]) >= 3.0)
    }
    pub fn moving_contact(&self, x: f32, y: f32) -> bool {
        self.contact_velocity(x, y).is_some()
    }
    pub fn shed_leaves(&mut self, id: u32, x: f32, y: f32, radius: f32) {
        let bark = &crate::game_data::initial().appearance.foliage.bark;
        self.leaf_event = self.leaf_event.wrapping_add(1);
        let event = self.leaf_event;
        let mut budget = (radius * 0.9).clamp(3.0, 24.0) as usize;
        let Some(p) = self.props.iter_mut().find(|p| p.id == id) else {
            return;
        };
        if !p.destructible {
            return;
        }
        let b = &self.scene.bodies[p.handle];
        let pose = *b.position();
        let local = pose.inverse_transform_point(Vector::new(x / PX, y / PX)) * PX;
        let local = Vector::from(p.unbend([local.x, local.y]));
        let local = Vector::from(crate::branches::foliage_unbend(
            [local.x, local.y],
            p.foliage,
        ));
        let Some(r) = &mut p.raster else { return };
        let q = local + Vector::new(r.width as f32, r.height as f32) * 0.5;

        for yy in (q.y - radius).floor() as i32..=(q.y + radius).ceil() as i32 {
            for xx in (q.x - radius).floor() as i32..=(q.x + radius).ceil() as i32 {
                if xx < 0
                    || yy < 0
                    || xx >= r.width as i32
                    || yy >= r.height as i32
                    || (xx as f32 - q.x).hypot(yy as f32 - q.y) > radius
                {
                    continue;
                }
                let i = yy as usize * r.width + xx as usize;
                let d = (xx as f32 - q.x).hypot(yy as f32 - q.y) / radius.max(1.0);
                let chance = 0.12 + (1.0 - d) * 0.3;
                let roll = crate::noise::Noise(id ^ event.wrapping_mul(7919)).hash(xx, yy) as f64
                    / u32::MAX as f64;
                if budget == 0 || roll > chance as f64 {
                    continue;
                }
                if matches!(r.cells[i], 14 | 15) {
                    budget -= 1;
                    let leaf_color = r.colors.get(i).copied().unwrap_or(0);
                    let covered = r.cells[i] == 15;
                    let catalog_lease = crate::catalog::get();
                    let old = catalog_lease.material(r.cells[i]);
                    if let Some(rig) = &mut p.skeleton {
                        rig.material_changed(
                            r.width,
                            i,
                            r.cells[i],
                            if r.cells[i] == 15 { 8 } else { 0 },
                        );
                    }
                    p.field_composition.add_profile(
                        -f64::from(old.density),
                        crate::catalog::get().material_profile(r.cells[i]),
                    );
                    r.cells[i] = if r.cells[i] == 15 { 8 } else { 0 };
                    if r.cells[i] != 0 {
                        let catalog_lease = crate::catalog::get();
                        let new = catalog_lease.material(r.cells[i]);
                        p.field_composition.add_profile(
                            f64::from(new.density),
                            crate::catalog::get().material_profile(r.cells[i]),
                        );
                    }
                    p.last_field_revision = u64::MAX;
                    if covered && !r.colors.is_empty() {
                        r.colors[i] = crate::tree_art::inferred_bark_palette(r, xx, yy, id, bark);
                    }

                    {
                        let rest = [
                            xx as f32 + 0.5 - r.width as f32 * 0.5,
                            yy as f32 + 0.5 - r.height as f32 * 0.5,
                        ];
                        let offset = if covered {
                            [0.0; 2]
                        } else {
                            crate::branches::foliage_offset(rest, p.foliage)
                        };
                        let q = [rest[0] + offset[0], rest[1] + offset[1]];
                        let q = p.skeleton.as_ref().map_or_else(
                            || [q[0], q[1] + crate::branches::offset(q, p.size, p.flex)],
                            |rig| rig.bend(q),
                        );
                        let point = pose.transform_point(Vector::from(q) / PX) * PX;
                        self.released_pixels.push(ReleasedPixel {
                            color: leaf_color,
                            x: point.x,
                            y: point.y,
                            vx: (xx % 7 - 3) as f32 * 6.0,
                            vy: -14.0,
                            mat: 14,
                        });
                    }
                }
            }
        }
    }
    /// Chemical contact includes standing wood and metal pixels, independently of aiming.
    pub fn chemical_at(&self, x: f32, y: f32) -> Option<(u32, i32, i32, u8)> {
        self.props
            .iter()
            .find_map(|p| self.chemical_at_prop(p, x, y))
    }
    pub(crate) fn chemical_at_prop(&self, p: &Prop, x: f32, y: f32) -> Option<(u32, i32, i32, u8)> {
        if !p.destructible {
            return None;
        }
        let b = &self.scene.bodies[p.handle];
        let centre = b.translation() * PX;
        let extent = p.size[0].hypot(p.size[1]) * 0.5
            + p.skeleton.as_ref().map_or(0.0, |s| s.displacement_extent());
        if (centre.x - x).abs() > extent || (centre.y - y).abs() > extent {
            return None;
        }
        let local = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let q = p.unbend([local.x, local.y]);
        let lx = (q[0] + p.size[0] * 0.5).floor() as i32;
        let ly = (q[1] + p.size[1] * 0.5).floor() as i32;
        let mat = p.raster.as_ref().map_or_else(
            || {
                if lx >= 0
                    && ly >= 0
                    && (lx as f32) < p.size[0]
                    && (ly as f32) < p.size[1]
                    && matches!(
                        p.kind,
                        BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
                    )
                {
                    8
                } else {
                    0
                }
            },
            |r| r.at(q[0], q[1]),
        );
        matches!(mat, 8 | 14 | 15 | 20).then_some((p.id, lx, ly, mat))
    }
    pub fn wood_at(&self, x: f32, y: f32) -> Option<(u32, i32, i32)> {
        self.wood_matching(x, y, false, |_| true)
    }
    pub fn flammable_at(&self, x: f32, y: f32, allowed: Option<u32>) -> Option<(u32, i32, i32)> {
        self.wood_matching(x, y, true, |p| !p.passable || allowed == Some(p.id))
    }
    fn wood_matching(
        &self,
        x: f32,
        y: f32,
        foliage: bool,
        include: impl Fn(&Prop) -> bool,
    ) -> Option<(u32, i32, i32)> {
        self.props
            .iter()
            .filter(|p| p.destructible && include(p))
            .find_map(|p| self.fuel_at_prop(p, x, y, foliage))
    }
    pub(crate) fn fuel_at_prop(
        &self,
        p: &Prop,
        x: f32,
        y: f32,
        foliage: bool,
    ) -> Option<(u32, i32, i32)> {
        if !p.destructible {
            return None;
        }
        let b = &self.scene.bodies[p.handle];
        let local = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let local = Vector::from(p.unbend([local.x, local.y]));
        let local = if foliage
            && p.raster
                .as_ref()
                .is_some_and(|r| matches!(r.at(local.x, local.y), 0 | 14))
        {
            let rest = crate::branches::foliage_unbend([local.x, local.y], p.foliage);
            Vector::from(crate::branches::canopy_source(
                p.raster.as_ref().unwrap(),
                rest,
            )?)
        } else {
            local
        };
        let q = [
            (local.x + p.size[0] * 0.5).floor() as i32,
            (local.y + p.size[1] * 0.5).floor() as i32,
        ];
        let wood = if let Some(r) = &p.raster {
            matches!(r.at(local.x, local.y), 8 | 15) || foliage && r.at(local.x, local.y) == 14
        } else {
            matches!(
                p.kind,
                BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
            ) && local.x.abs() < p.size[0] * 0.5
                && local.y.abs() < p.size[1] * 0.5
        };
        wood.then_some((p.id, q[0], q[1]))
    }
    pub fn wood_position(&self, id: u32, x: i32, y: i32) -> Option<[f32; 2]> {
        self.fuel_position_inner(id, x, y, false)
    }
    pub fn fuel_position(&self, id: u32, x: i32, y: i32) -> Option<[f32; 2]> {
        self.fuel_position_inner(id, x, y, true)
    }
    fn fuel_position_inner(&self, id: u32, x: i32, y: i32, foliage: bool) -> Option<[f32; 2]> {
        let p = self.props.iter().find(|p| p.id == id)?;
        if !p.destructible {
            return None;
        }
        if x < 0 || y < 0 || x as f32 >= p.size[0] || y as f32 >= p.size[1] {
            return None;
        }
        let wood = if let Some(r) = &p.raster {
            matches!(r.cells[y as usize * r.width + x as usize], 8 | 15)
                || foliage && r.cells[y as usize * r.width + x as usize] == 14
        } else {
            matches!(
                p.kind,
                BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
            )
        };
        if !wood {
            return None;
        }
        let b = &self.scene.bodies[p.handle];
        let mut local = [
            x as f32 + 0.5 - p.size[0] * 0.5,
            y as f32 + 0.5 - p.size[1] * 0.5,
        ];
        if foliage
            && p.raster
                .as_ref()
                .is_some_and(|r| r.cells[y as usize * r.width + x as usize] == 14)
        {
            let d = crate::branches::foliage_offset(local, p.foliage);
            local[0] += d[0];
            local[1] += d[1];
        }
        let q = p.bend(local);
        let point = b.position().transform_point(Vector::from(q) / PX) * PX;
        Some([point.x, point.y])
    }
    pub fn wood_probe(&self, id: u32, x: i32, y: i32) -> Option<[f32; 2]> {
        self.wood_position(id, x, y)?;
        let p = self.props.iter().find(|p| p.id == id)?;
        let start = Vector::new(x as f32 + 0.5, y as f32 + 0.5);
        let mut q = start;
        'search: for d in 1..=64 {
            for (dx, dy) in [(0.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                let test = start + Vector::new(dx, dy) * d as f32;
                let local = test - Vector::new(p.size[0], p.size[1]) * 0.5;
                let inside = if let Some(r) = &p.raster {
                    matches!(r.at(local.x, local.y), 8 | 15)
                } else {
                    local.x.abs() < p.size[0] * 0.5 && local.y.abs() < p.size[1] * 0.5
                };
                if !inside {
                    q = test;
                    break 'search;
                }
            }
        }
        let local = q - Vector::new(p.size[0], p.size[1]) * 0.5;
        let q = p.bend([local.x, local.y]);
        let point = self.scene.bodies[p.handle]
            .position()
            .transform_point(Vector::from(q) / PX)
            * PX;
        Some([point.x, point.y])
    }
    pub fn fuel_probe(&self, id: u32, x: i32, y: i32) -> Option<[f32; 2]> {
        let position = self.fuel_position(id, x, y)?;
        if self
            .props
            .iter()
            .find(|p| p.id == id)?
            .raster
            .as_ref()
            .is_some_and(|r| r.cells[y as usize * r.width + x as usize] == 14)
        {
            Some(position)
        } else {
            self.wood_probe(id, x, y)
        }
    }
    pub fn scorch(&mut self, id: u32, x: i32, y: i32) {
        let Some(p) = self.props.iter_mut().find(|p| p.id == id && p.destructible) else {
            return;
        };
        if let Some(r) = &mut p.raster {
            if r.colors.len() != r.cells.len() {
                crate::tree_art::paint_existing(r, id);
            }
            let noise = crate::noise::Noise(id);
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx < 0 || yy < 0 || xx as usize >= r.width || yy as usize >= r.height {
                        continue;
                    }
                    let distance = (dx as f32).hypot(dy as f32);
                    let radius =
                        2.8 + noise.sample(xx as f64 * 0.45, yy as f64 * 0.45) as f32 * 0.8;
                    let t = ((radius + 0.8 - distance) / 2.0).clamp(0.0, 1.0);
                    let strength = t * t * (3.0 - 2.0 * t);
                    if strength <= 0.0 {
                        continue;
                    }
                    let i = yy as usize * r.width + xx as usize;
                    let target = if r.cells[i] == 14 {
                        0x303b22u32
                    } else {
                        0x3b2e22u32
                    };
                    if matches!(r.cells[i], 8 | 14 | 15) {
                        let old = r.colors[i];
                        r.colors[i] = (0..3)
                            .map(|c| {
                                // A fixed ceiling is idempotent: repeated heat cannot turn
                                // the feathered edge into an opaque black stamp.
                                let charred = (target >> (c * 8) & 255) as f32;
                                let ceiling = (255.0 + (charred - 255.0) * strength) as u32;
                                (old >> (c * 8) & 255).min(ceiling) << (c * 8)
                            })
                            .sum();
                    }
                }
            }
        } else {
            let q = [
                x as f32 + 0.5 - p.size[0] * 0.5,
                y as f32 + 0.5 - p.size[1] * 0.5,
            ];
            if p.foliage[3] >= 0.0 {
                p.foliage = [q[0], q[1], 3.0, -1.0, 0.0, 0.0, 0.0, 0.0];
            } else {
                let d = (p.foliage[0] - q[0]).hypot(p.foliage[1] - q[1]);
                p.foliage[2] = p.foliage[2].max(d + 2.0).min(p.size[0].hypot(p.size[1]));
            }
        }
    }
    pub fn leaf_fuel(&self, id: u32, x: i32, y: i32) -> bool {
        self.props
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.raster.as_ref())
            .is_some_and(|r| {
                x >= 0
                    && y >= 0
                    && (x as usize) < r.width
                    && (y as usize) < r.height
                    && r.cells[y as usize * r.width + x as usize] == 14
            })
    }
    pub fn burn_wood(&mut self, id: u32, cuts: &[(i32, i32)]) -> usize {
        let mut leaves = 0;
        let mut wood = Vec::new();
        if let Some(p) = self.props.iter_mut().find(|p| p.id == id && p.destructible) {
            if let Some(r) = &mut p.raster {
                for &(x, y) in cuts {
                    if x >= 0 && y >= 0 && (x as usize) < r.width && (y as usize) < r.height {
                        let i = y as usize * r.width + x as usize;
                        if r.cells[i] == 14 {
                            if let Some(rig) = &mut p.skeleton {
                                rig.material_changed(r.width, i, 14, 0);
                            }
                            let catalog_lease = crate::catalog::get();
                            let m = catalog_lease.material(14);
                            p.field_composition.add_profile(
                                -f64::from(m.density),
                                crate::catalog::get().material_profile(14),
                            );
                            p.last_field_revision = u64::MAX;
                            r.cells[i] = 0;
                            leaves += 1;
                        } else if matches!(r.cells[i], 8 | 15 | 20) {
                            wood.push((x, y));
                        }
                    }
                }
            } else {
                wood.extend_from_slice(cuts);
            }
        }
        leaves
            + if wood.is_empty() {
                0
            } else {
                self.cut_wood(id, &wood).len()
            }
    }
    pub fn cut_wood(&mut self, id: u32, cuts: &[(i32, i32)]) -> Vec<ReleasedPixel> {
        let Some(index) = self.props.iter().position(|p| p.id == id) else {
            return Vec::new();
        };
        let p = &self.props[index];
        if !p.destructible {
            return Vec::new();
        }
        let mut raster = p.raster.clone().unwrap_or_else(|| Raster {
            width: p.size[0] as usize,
            height: p.size[1] as usize,
            origin: [0, 0],
            cells: vec![8; p.size[0] as usize * p.size[1] as usize],
            colors: Vec::new(),
            trunk: Vec::new(),
        });
        let used: usize = self
            .props
            .iter()
            .filter_map(|p| p.raster.as_ref())
            .map(|r| r.cells.len())
            .sum();
        let old = p.raster.as_ref().map_or(0, |r| r.cells.len());
        if used - old + raster.cells.len() > MAX_BODY_PIXELS {
            return Vec::new();
        }
        let body = &self.scene.bodies[p.handle];
        let pose = *body.position();
        let old_com = body.center_of_mass();
        let velocity = body.linvel();
        let omega = body.angvel();
        let angle = body.rotation().angle();
        let t = body.translation() * PX;
        let fixed = body.is_fixed();
        let mut damage = p.wood_damage.clone();
        let mut removed = Vec::new();
        let half = Vector::new(raster.width as f32 * 0.5, raster.height as f32 * 0.5);
        let released_at = |x: i32, y: i32, color: u32, mat: u8| {
            let local = (Vector::new(x as f32 + 0.5, y as f32 + 0.5) - half) / PX;
            let local = Vector::from(p.bend([local.x * PX, local.y * PX])) / PX;
            let world = pose.transform_point(local);
            let d = world - old_com;
            let v = (velocity + Vector::new(-d.y, d.x) * omega) * PX;
            ReleasedPixel {
                color,
                x: world.x * PX,
                y: world.y * PX,
                vx: v.x,
                vy: v.y,
                mat,
            }
        };
        for &(x, y) in cuts {
            if x < 0 || y < 0 || x as usize >= raster.width || y as usize >= raster.height {
                continue;
            }
            let i = y as usize * raster.width + x as usize;
            if !matches!(raster.cells[i], 8 | 15 | 20) {
                continue;
            }
            let removed_material = raster.cells[i];
            raster.cells[i] = 0;
            let scar = [x as u16, y as u16];
            if !damage.contains(&scar) {
                if damage.len() == 256 {
                    damage.remove(0);
                }
                damage.push(scar);
            }
            removed.push(released_at(
                x,
                y,
                raster.colors.get(i).copied().unwrap_or(0),
                removed_material,
            ));
        }
        if fixed
            && p.passable
            && p.physics_enabled
            && let Some(root) = p.root
        {
            let broken = crate::support::break_weak_wood(&mut raster, root, &damage);
            for (x, y) in broken {
                let color = raster
                    .colors
                    .get(y as usize * raster.width + x as usize)
                    .copied()
                    .unwrap_or(0);
                removed.push(released_at(x, y, color, 8));
            }
        }
        if removed.is_empty() {
            return removed;
        }
        let wood = raster
            .voxels()
            .into_iter()
            .filter(|p| matches!(p.mat, 8 | 15 | 20))
            .collect();
        let groups = crate::fracture::components(wood);
        let mut labels = vec![usize::MAX; raster.cells.len()];
        let mut queue = std::collections::VecDeque::new();
        for (i, group) in groups.iter().enumerate() {
            for v in group {
                let index = (v.y - raster.origin[1]) as usize * raster.width
                    + (v.x - raster.origin[0]) as usize;
                labels[index] = i;
                queue.push_back(index);
            }
        }
        while let Some(i) = queue.pop_front() {
            let x = i % raster.width;
            let y = i / raster.width;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let xx = x as i32 + dx;
                let yy = y as i32 + dy;
                if xx < 0 || yy < 0 || xx >= raster.width as i32 || yy >= raster.height as i32 {
                    continue;
                }
                let j = yy as usize * raster.width + xx as usize;
                if raster.cells[j] == 14 && labels[j] == usize::MAX {
                    labels[j] = labels[i];
                    queue.push_back(j);
                }
            }
        }
        let root = p.root.unwrap_or([raster.width / 2, raster.height - 1]);
        let root_label =
            labels[root[1].min(raster.height - 1) * raster.width + root[0].min(raster.width - 1)];
        let keep = if fixed && root_label != usize::MAX {
            Some(root_label)
        } else {
            groups
                .iter()
                .enumerate()
                .max_by_key(|(_, g)| g.len())
                .map(|(i, _)| i)
        };
        let p = self.props.swap_remove(index);
        self.scene.remove_body(p.handle);
        for (i, _) in groups.iter().enumerate() {
            let values: Vec<_> = raster
                .cells
                .iter()
                .enumerate()
                .filter(|&(j, m)| *m != 0 && labels[j] == i)
                .map(|(j, &mat)| crate::fracture::Voxel {
                    x: raster.origin[0] + (j % raster.width) as i32,
                    y: raster.origin[1] + (j / raster.width) as i32,
                    mat,
                })
                .collect();
            let is_keep = keep == Some(i);
            let mut r = if is_keep {
                let mut r = raster.clone();
                for (j, mat) in r.cells.iter_mut().enumerate() {
                    if labels[j] != i {
                        *mat = 0;
                    }
                }
                r
            } else {
                Raster::from_full_voxels(&values).unwrap()
            };
            r.copy_colors_from(&raster);
            let local = Vector::new(
                (r.origin[0] - raster.origin[0]) as f32 + r.width as f32 * 0.5
                    - raster.width as f32 * 0.5,
                (r.origin[1] - raster.origin[1]) as f32 + r.height as f32 * 0.5
                    - raster.height as f32 * 0.5,
            );
            let posed = if is_keep {
                [local.x, local.y]
            } else {
                p.bend([local.x, local.y])
            };
            let next = p.bend([local.x + 1.0, local.y]);
            let branch_angle = if is_keep {
                0.0
            } else {
                (next[1] - posed[1]).atan2(next[0] - posed[0])
            };
            let offset = Vector::new(
                posed[0] * angle.cos() - posed[1] * angle.sin(),
                posed[0] * angle.sin() + posed[1] * angle.cos(),
            );
            let motion = FragmentMotion {
                centre: [t.x + offset.x, t.y + offset.y],
                angle: angle + branch_angle,
                velocity,
                omega,
                old_com,
            };
            if let Some(new) = self.insert_raster(r, motion) {
                let child = self.props.iter_mut().find(|p| p.id == new).unwrap();
                child.foreground = p.foreground;
                child.glow = p.glow;
                if is_keep {
                    child.id = id;
                    child.wood_damage = damage.clone();
                    child.kind = if p.passable && root_label != i {
                        BodyKind::TerrainChunk
                    } else {
                        p.kind
                    };
                    child.passable = p.passable && root_label == i;
                    child.root = if child.passable { p.root } else { None };
                    if fixed && root_label == i {
                        self.scene.bodies[child.handle].set_body_type(RigidBodyType::Fixed, true);
                    }
                    if child.passable {
                        for &c in self.scene.bodies[child.handle].colliders() {
                            self.scene.colliders[c].set_sensor(true);
                        }
                    }
                }
                if p.passable && root_label != i {
                    self.scene.bodies[child.handle]
                        .set_angvel(omega + if local.x < 0.0 { -0.22 } else { 0.22 }, true);
                }
                let child_id = child.id;
                let mut data = p.construction;
                data[0] = data[0].min(child.size[0]);
                data[1] = data[1].min(child.size[1]);
                self.configure_construction(child_id, data);
                if p.skeleton.is_some() {
                    let old = if is_keep { p.skeleton.clone() } else { None };
                    let _ = self.enable_skeleton(child_id, old);
                }
            } else {
                for v in values {
                    let local = Vector::new(
                        (v.x - raster.origin[0]) as f32 + 0.5 - raster.width as f32 * 0.5,
                        (v.y - raster.origin[1]) as f32 + 0.5 - raster.height as f32 * 0.5,
                    ) / PX;
                    let local = Vector::from(p.bend([local.x * PX, local.y * PX])) / PX;
                    let world = pose.transform_point(local);
                    self.released_pixels.push(ReleasedPixel {
                        color: raster
                            .colors
                            .get(
                                (v.y - raster.origin[1]) as usize * raster.width
                                    + (v.x - raster.origin[0]) as usize,
                            )
                            .copied()
                            .unwrap_or(0),
                        x: world.x * PX,
                        y: world.y * PX,
                        vx: velocity.x * PX,
                        vy: velocity.y * PX,
                        mat: if v.mat == 14 { 14 } else { 8 },
                    });
                }
            }
        }
        for (j, &mat) in raster.cells.iter().enumerate() {
            if mat == 14 && labels[j] == usize::MAX {
                let local = Vector::new(
                    (j % raster.width) as f32 + 0.5 - raster.width as f32 * 0.5,
                    (j / raster.width) as f32 + 0.5 - raster.height as f32 * 0.5,
                ) / PX;
                let local = Vector::from(p.bend([local.x * PX, local.y * PX])) / PX;
                let world = pose.transform_point(local);
                self.released_pixels.push(ReleasedPixel {
                    color: raster.colors.get(j).copied().unwrap_or(0),
                    x: world.x * PX,
                    y: world.y * PX,
                    vx: 8.0,
                    vy: -5.0,
                    mat: 14,
                });
            }
        }
        removed
    }
    pub fn make_formation(&mut self, raster: Raster) -> Option<u32> {
        let id = self.spawn_raster(raster)?;
        let p = self.props.iter_mut().find(|p| p.id == id).unwrap();
        p.kind = BodyKind::Stalactite;
        p.passable = true;
        let b = &mut self.scene.bodies[p.handle];
        b.set_body_type(RigidBodyType::Fixed, true);
        for &h in b.colliders() {
            self.scene.colliders[h].set_sensor(true);
        }
        Some(id)
    }
    pub fn crumble_soft_slivers(&mut self) {
        let ids = self
            .props
            .iter()
            .filter(|p| {
                p.kind == BodyKind::TerrainChunk
                    && p.construction[0] == 0.0
                    && self.scene.bodies[p.handle].is_enabled()
            })
            .filter(|p| {
                p.raster.as_ref().is_some_and(|r| {
                    r.width.min(r.height) < 3
                        && r.width.max(r.height) > r.width.min(r.height) * 4
                        && r.cells.iter().all(|m| matches!(*m, 0 | 1 | 6 | 10 | 12))
                })
            })
            .map(|p| p.id)
            .collect::<Vec<_>>();
        for id in ids {
            self.shatter_formation(id);
        }
    }
    pub fn shatter_formation(&mut self, id: u32) {
        let Some(index) = self.props.iter().position(|p| p.id == id) else {
            return;
        };
        if !self.props[index].destructible {
            return;
        }
        let p = self.props.swap_remove(index);
        let b = &self.scene.bodies[p.handle];
        let pose = *b.position();
        let speed = b.linvel() * PX;
        let raster = p.raster.unwrap();
        for v in raster.voxels() {
            let local = Vector::new(
                (v.x - raster.origin[0]) as f32 + 0.5 - raster.width as f32 * 0.5,
                (v.y - raster.origin[1]) as f32 + 0.5 - raster.height as f32 * 0.5,
            ) / PX;
            let q = pose.transform_point(local) * PX;
            self.released_pixels.push(ReleasedPixel {
                color: 0,
                x: q.x,
                y: q.y,
                vx: speed.x + ((v.x * 7 + v.y * 3).rem_euclid(13) - 6) as f32 * 3.0,
                vy: speed.y * 0.5 - 12.0,
                mat: debris(v.mat),
            });
        }
        self.scene.remove_body(p.handle);
    }
    pub fn enable_skeleton(
        &mut self,
        id: u32,
        saved: Option<crate::skeleton::Skeleton>,
    ) -> anyhow::Result<()> {
        let p = self
            .props
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("missing tree"))?;
        let Some(r) = &p.raster else { return Ok(()) };
        let rig = if let Some(mut rig) = saved {
            anyhow::ensure!(
                !rig.bones.is_empty() && rig.bones.len() <= 240,
                "invalid skeleton size"
            );
            for (i, b) in rig.bones.iter().enumerate() {
                anyhow::ensure!(
                    (b.parent == usize::MAX || b.parent < i)
                        && b.a
                            .into_iter()
                            .chain(b.b)
                            .chain([b.angle, b.velocity, b.radius])
                            .all(f32::is_finite),
                    "invalid tree bone"
                );
            }
            rig.bind(r);
            rig
        } else if p.kind == BodyKind::Tree || p.skeleton.is_some() || r.cells.contains(&14) {
            let Some(rig) = crate::skeleton::Skeleton::from_raster(r, p.root) else {
                return Ok(());
            };
            rig
        } else {
            return Ok(());
        };
        self.install_tree_rig(id, rig)
    }
    fn install_tree_rig(
        &mut self,
        id: u32,
        mut rig: crate::skeleton::Skeleton,
    ) -> anyhow::Result<()> {
        let p = self
            .props
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("missing tree"))?;
        rig.attach_colliders(&self.scene, p.handle);
        for c in &rig.colliders {
            let collider = &mut self.scene.colliders[c.handle];
            collider.set_sensor(p.passable || collider.user_data == 1);
            let tree =
                p.kind == BodyKind::Tree || p.raster.as_ref().is_some_and(|r| !r.trunk.is_empty());
            collider.set_collision_groups(wood_groups(tree, collider.user_data != 1));
            collider.set_active_hooks(if tree {
                ActiveHooks::MODIFY_SOLVER_CONTACTS
            } else {
                ActiveHooks::empty()
            });
        }
        if !p.passable {
            rig.make_fallen();
        }
        rig.update_colliders(&mut self.scene);
        p.flex = [0.0; 8];
        p.skeleton = Some(rig);
        Ok(())
    }
    fn fold_support_stamp(&self) -> u64 {
        let mut stamp = 0u64;
        for (&(x, y), tile) in &self.tiles {
            let mut h = ((x as u32 as u64) << 32 | y as u32 as u64)
                ^ tile
                    .revision
                    .unwrap_or(u64::MAX)
                    .wrapping_mul(0x9e3779b97f4a7c15);
            h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
            stamp = stamp.wrapping_add(h ^ (h >> 31));
        }
        for p in &self.props {
            if p.passable {
                continue;
            }
            let b = &self.scene.bodies[p.handle];
            if !b.is_enabled() {
                continue;
            }
            let mut h = p.id as u64;
            for v in [b.translation().x, b.translation().y, b.rotation().angle()] {
                h = h.rotate_left(11) ^ v.to_bits() as u64;
            }
            for &c in b.colliders() {
                let (index, generation) = c.into_raw_parts();
                h = h.rotate_left(7) ^ (index as u64 | ((generation as u64) << 32));
                if let Some(local) = self.scene.colliders[c].position_wrt_parent() {
                    for v in [
                        local.translation.x,
                        local.translation.y,
                        local.rotation.angle(),
                    ] {
                        h = h.rotate_left(11) ^ v.to_bits() as u64;
                    }
                }
            }
            stamp = stamp.wrapping_add(h);
        }
        stamp
    }
    pub fn step_skeletons(
        &mut self,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        shakes: &[(u32, f32)],
    ) {
        let stamp = if self
            .props
            .iter()
            .any(|p| p.physics_enabled && !p.passable && p.skeleton.is_some())
        {
            self.fold_support_stamp()
        } else {
            0
        };
        let mut shed = Vec::new();
        let shakes: HashMap<_, _> = shakes.iter().copied().collect();
        for p in &mut self.props {
            if !p.physics_enabled {
                continue;
            }
            let Some(rig) = &mut p.skeleton else { continue };
            let body = &self.scene.bodies[p.handle];
            let centre = body.translation() * PX;
            let radius = p.size[0].hypot(p.size[1]) * 0.5 + rig.displacement_extent() + 25.0;
            if centre.x + radius < camera[0]
                || centre.x - radius > camera[0] + 400.0
                || centre.y + radius < camera[1]
                || centre.y - radius > camera[1] + 300.0
            {
                continue;
            }
            let inv = body.rotation().inverse();
            if !p.passable {
                // Soft contacts modify only the skin. They never apply a support
                // impulse to the log or move its rigid trunk colliders.
                rig.fold_against(&self.scene, p.handle, self.player, stamp);
                continue;
            }
            rig.prepare_forces(
                crate::engine::fields::ForceSources {
                    fields: &self.fields,
                    flows: &self.flows,
                },
                *body.position(),
                p.id,
                tick,
            );
            let local_wind = inv
                * Vector::new(
                    wind * (1.0 + (tick as f32 * 0.031 + p.id as f32).sin() * 0.45),
                    0.0,
                );
            let gravity = inv * Vector::new(0.0, 1200.0);
            let mut loads = vec![[0.0; 2]; rig.bones.len()];
            let mut peers = std::collections::HashSet::new();
            let mut quiet = body.linvel().length() * PX + body.angvel().abs() * radius < 2.0;
            for c in &rig.colliders {
                for pair in self.scene.narrow_phase.contact_pairs_with(c.handle) {
                    let other = if pair.collider1 == c.handle {
                        pair.collider2
                    } else {
                        pair.collider1
                    };
                    // Destruction replaces bodies before the next Rapier step.
                    // Narrow-phase pairs may still reference a removed collider;
                    // generation-aware lookup must precede reading its parent.
                    let Some(collider) = self.scene.colliders.get(other) else {
                        continue;
                    };
                    if let Some(parent) = collider.parent() {
                        let Some(peer) = self.scene.bodies.get(parent) else {
                            continue;
                        };
                        quiet &= peer.linvel().length() * PX + peer.angvel().abs() * radius < 2.0;
                        let (index, generation) = parent.into_raw_parts();
                        peers.insert(index as u64 | ((generation as u64) << 32));
                    } else {
                        peers.insert(u64::MAX);
                    }
                    let sign = if pair.collider1 == c.handle {
                        -1.0
                    } else {
                        1.0
                    };
                    let force = inv * (pair.total_impulse() * sign * 60.0 * 0.03);
                    loads[c.bone][0] += force.x;
                    loads[c.bone][1] += force.y;
                }
            }
            let shake = shakes.get(&p.id).copied().unwrap_or(0.0);
            let signature = peers.iter().fold(0_u64, |hash, &id| {
                hash.wrapping_add(id.wrapping_mul(0x9e3779b97f4a7c15))
            }) ^ peers.len() as u64;
            if rig.rest_contacts(
                quiet
                    && !peers.is_empty()
                    && wind.abs() < 0.1
                    && shake.abs() < 0.0001
                    && !rig.external_active(),
                signature,
            ) {
                continue;
            }
            rig.step(
                [local_wind.x, local_wind.y],
                [gravity.x, gravity.y],
                &loads,
                shake,
            );
            let pose = *body.position();
            rig.update_colliders(&mut self.scene);
            if rig.shed_cooldown == 0
                && let Some(b) = rig.bones.iter().find(|b| b.velocity.abs() > 0.55)
            {
                let point = pose.transform_point(Vector::from(rig.bend(b.b)) / PX) * PX;
                shed.push((p.id, point.x, point.y));
                rig.shed_cooldown = 35;
            }
        }
        for (id, x, y) in shed {
            self.shed_leaves(id, x, y, 6.0);
        }
    }
    pub(crate) fn make_prepared_tree(
        &mut self,
        tree: crate::tree_prefetch::PreparedTree,
        root: [f32; 2],
        foreground: bool,
    ) -> Option<u32> {
        self.make_tree_inner(tree.raster, root, foreground, tree.skeleton)
    }
    pub fn make_tree(&mut self, raster: Raster, root: [f32; 2], foreground: bool) -> Option<u32> {
        self.make_tree_inner(raster, root, foreground, None)
    }
    fn make_tree_inner(
        &mut self,
        mut raster: Raster,
        root: [f32; 2],
        foreground: bool,
        rig: Option<crate::skeleton::Skeleton>,
    ) -> Option<u32> {
        raster.infer_trunk();
        let local = [
            (root[0] - raster.origin[0] as f32).max(0.0) as usize,
            (root[1] - raster.origin[1] as f32 - 1.0).max(0.0) as usize,
        ];
        let id = self.spawn_raster(raster)?;
        let p = self.props.iter_mut().find(|p| p.id == id).unwrap();
        p.kind = BodyKind::Tree;
        p.passable = true;
        p.foreground = foreground;
        p.root = Some(local);
        self.scene.bodies[p.handle].set_body_type(RigidBodyType::Fixed, true);
        for &c in self.scene.bodies[p.handle].colliders() {
            self.scene.colliders[c].set_sensor(true);
        }
        if let Some(rig) = rig {
            self.install_tree_rig(id, rig).ok()?;
        } else {
            self.enable_skeleton(id, None).ok()?;
        }
        Some(id)
    }
    pub fn damage_wood(&mut self, id: u32, x: f32, y: f32, radius: f32) -> Vec<ReleasedPixel> {
        if self
            .props
            .iter()
            .any(|p| p.id == id && matches!(p.kind, BodyKind::Outcrop | BodyKind::StoneFragment))
        {
            return self.damage_outcrop(id, x, y, radius);
        }
        let Some(p) = self.props.iter().find(|p| p.id == id) else {
            return Vec::new();
        };
        let local = self.scene.bodies[p.handle]
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let local = Vector::from(p.unbend([local.x, local.y]));
        let q = local + Vector::new(p.size[0] * 0.5, p.size[1] * 0.5);
        let mut cuts = Vec::new();
        for yy in (q.y - radius).floor() as i32..=(q.y + radius).ceil() as i32 {
            for xx in (q.x - radius).floor() as i32..=(q.x + radius).ceil() as i32 {
                if (xx as f32 - q.x).hypot(yy as f32 - q.y) <= radius {
                    cuts.push((xx, yy));
                }
            }
        }
        self.cut_wood(id, &cuts)
    }
    pub fn mineral_units(&self) -> usize {
        self.props
            .iter()
            .filter_map(|p| p.raster.as_ref())
            .map(Raster::count)
            .sum()
    }
    pub fn kick_fragment(&mut self, id: u32, source: [f32; 2]) {
        if let Some(p) = self.props.iter().find(|p| p.id == id) {
            let b = &mut self.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let d = t - Vector::new(source[0], source[1]);
            let n = d / d.length().max(1.0);
            b.apply_impulse_at_point(
                Vector::new(n.x * 24.0, n.y * 24.0 - 38.0) * (b.mass() / PX),
                Vector::new(source[0] / PX, source[1] / PX),
                true,
            );
        }
    }
    pub fn spawn_raster(&mut self, raster: Raster) -> Option<u32> {
        let centre = [
            raster.origin[0] as f32 + raster.width as f32 * 0.5,
            raster.origin[1] as f32 + raster.height as f32 * 0.5,
        ];
        self.insert_raster(
            raster,
            FragmentMotion {
                centre,
                angle: 0.0,
                velocity: Vector::ZERO,
                omega: 0.0,
                old_com: Vector::new(centre[0] / PX, centre[1] / PX),
            },
        )
    }
    fn insert_raster(&mut self, mut raster: Raster, motion: FragmentMotion) -> Option<u32> {
        if raster.colors.is_empty()
            && raster.cells.iter().any(|m| matches!(*m, 8 | 14 | 15))
            && raster.cells.iter().all(|m| matches!(*m, 0 | 8 | 14 | 15))
        {
            crate::tree_art::paint_existing(&mut raster, 137);
        }
        if self.props.len() >= MAX_BODIES
            || self.stored_body_count() >= MAX_STORED_BODIES
            || raster.count() == 0
            || raster.width == 0
            || raster.height == 0
            || raster.width > 512
            || raster.height > 512
            || raster.cells.len() != raster.width * raster.height
            || self
                .props
                .iter()
                .filter_map(|p| p.raster.as_ref())
                .map(|r| r.cells.len())
                .sum::<usize>()
                + raster.cells.len()
                > MAX_BODY_PIXELS
        {
            return None;
        }
        let size = [raster.width as f32, raster.height as f32];
        let handle = self.scene.insert_body(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(motion.centre[0] / PX, motion.centre[1] / PX))
                .rotation(motion.angle)
                .linear_damping(0.15)
                .angular_damping(0.5)
                .ccd_enabled(true),
        );
        raster.normalize_trunk_mask();
        let mut rects: Vec<(usize, usize, usize, usize, u8, bool)> = Vec::new();
        let mut previous: HashMap<(usize, usize, u8, bool), usize> = HashMap::new();
        for y in 0..raster.height {
            let mut current = HashMap::new();
            let mut x = 0;
            while x < raster.width {
                let mat = raster.cells[y * raster.width + x];
                if matches!(mat, 0 | 14) {
                    x += 1;
                    continue;
                }
                let start = x;
                let actor = raster.trunk.is_empty() || raster.trunk[y * raster.width + x] != 0;
                while x < raster.width
                    && raster.cells[y * raster.width + x] == mat
                    && (raster.trunk.is_empty() || raster.trunk[y * raster.width + x] != 0) == actor
                {
                    x += 1;
                }
                let key = (start, x - start, mat, actor);
                let i = if let Some(&i) = previous.get(&key) {
                    rects[i].3 += 1;
                    i
                } else {
                    rects.push((start, y, x - start, 1, mat, actor));
                    rects.len() - 1
                };
                current.insert(key, i);
            }
            previous = current;
        }
        let mut field_composition = crate::engine::material::ResponseMass::default();
        let catalog_lease = crate::catalog::get();
        let materials = catalog_lease.material_table();
        let catalog_lease = crate::catalog::get();
        let profiles = catalog_lease.material_profiles();
        for (x, y, w, h, mat, actor) in rects {
            let m = materials[mat as usize];
            field_composition.add_profile(
                (w * h) as f64 * f64::from(m.density),
                &profiles[mat as usize],
            );
            self.scene.insert_collider(
                ColliderBuilder::cuboid(w as f32 * 0.5 / PX, h as f32 * 0.5 / PX)
                    .translation(Vector::new(
                        (x as f32 + w as f32 * 0.5 - size[0] * 0.5) / PX,
                        (y as f32 + h as f32 * 0.5 - size[1] * 0.5) / PX,
                    ))
                    .user_data(u128::from(!actor))
                    .sensor(!actor)
                    .collision_groups(wood_groups(!raster.trunk.is_empty(), actor))
                    .active_hooks(if !raster.trunk.is_empty() {
                        ActiveHooks::MODIFY_SOLVER_CONTACTS
                    } else {
                        ActiveHooks::empty()
                    })
                    .density(density(mat))
                    .friction(materials[mat as usize].friction)
                    .friction_combine_rule(CoefficientCombineRule::Min)
                    .restitution(0.0),
                Some(handle),
            );
        }
        let b = &mut self.scene.bodies[handle];
        b.recompute_mass_properties_from_colliders(&self.scene.colliders);
        let d = b.center_of_mass() - motion.old_com;
        b.set_linvel(
            motion.velocity + Vector::new(-d.y, d.x) * motion.omega,
            true,
        );
        b.set_angvel(motion.omega, true);
        let id = self.next_id;
        self.next_id += 1;
        self.props.push(Prop {
            thermal: None,
            field_composition,
            last_field_acceleration: [0.0; 2],
            last_field_revision: u64::MAX,
            last_field_position: [0.0; 2],
            glow: Default::default(),
            wood_damage: Vec::new(),
            physics_enabled: true,
            destructible: true,
            id,
            kind: BodyKind::TerrainChunk,
            size,
            handle,
            raster: Some(raster),
            passable: false,
            foreground: false,
            root: None,
            construction: [0.0; 4],
            flex: [0.0; 8],
            foliage: [0.0; 8],
            skeleton: None,
            fracture_cooldown: 0.0,
            fluid: None,
            fluid_fraction: 0.0,
            fluid_drag: Default::default(),
            fluid_load: Default::default(),
        });
        Some(id)
    }
    pub fn crack_rocks(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        mut debris_budget: usize,
    ) -> Vec<ReleasedPixel> {
        let catalog = crate::catalog::get();
        let materials = catalog.material_table();
        let ids: Vec<_> = self
            .props
            .iter()
            .filter(|p| {
                p.destructible
                    && !p.passable
                    && p.kind != BodyKind::Outcrop
                    && p.fracture_cooldown <= 0.0
                    && p.raster.as_ref().is_some_and(|r| {
                        r.cells.iter().any(|m| {
                            matches!(m, 1 | 2 | 6 | 10)
                                || materials[*m as usize].stone_structure.is_some()
                        })
                    })
            })
            .filter(|p| {
                let b = &self.scene.bodies[p.handle];
                let d = (b.translation() * PX - Vector::new(x, y)).length();
                1.0 - d / (radius + p.size[0] * 0.5) > 0.55
            })
            .map(|p| p.id)
            .collect();
        let mut debris_out = Vec::new();
        for id in ids {
            let i = self.props.iter().position(|p| p.id == id).unwrap();
            let p = &self.props[i];
            let raster = p.raster.as_ref().unwrap();
            let patterned = p.kind == BodyKind::StoneFragment
                && raster.colors.len() == raster.cells.len()
                && raster
                    .cells
                    .iter()
                    .filter(|m| **m != 0)
                    .all(|m| materials[*m as usize].stone_structure.is_some());
            let pieces = if raster.count() > 32 && !patterned {
                raster.split()
            } else {
                Vec::new()
            };
            let keep = pieces.len() > 1
                && self.props.len() + pieces.len() - 1 <= MAX_BODIES
                && pieces.iter().all(|r| r.count() >= 8);
            if !keep && raster.count() > debris_budget {
                continue;
            }
            let p = self.props.swap_remove(i);
            let raster = p.raster.unwrap();
            let b = &self.scene.bodies[p.handle];
            let centre = b.translation() * PX;
            let angle = b.rotation().angle();
            let velocity = b.linvel();
            let omega = b.angvel();
            let old_com = b.center_of_mass();
            self.scene.remove_body(p.handle);
            if keep {
                for mut r in pieces {
                    r.copy_colors_from(&raster);
                    let local = Vector::new(
                        (r.origin[0] - raster.origin[0]) as f32 + r.width as f32 * 0.5
                            - raster.width as f32 * 0.5,
                        (r.origin[1] - raster.origin[1]) as f32 + r.height as f32 * 0.5
                            - raster.height as f32 * 0.5,
                    );
                    let offset = Vector::new(
                        local.x * angle.cos() - local.y * angle.sin(),
                        local.x * angle.sin() + local.y * angle.cos(),
                    );
                    let mut data = p.construction;
                    data[0] = data[0].min(r.width as f32);
                    data[1] = data[1].min(r.height as f32);
                    let new_id = self
                        .insert_raster(
                            r,
                            FragmentMotion {
                                centre: [centre.x + offset.x, centre.y + offset.y],
                                angle,
                                velocity,
                                omega,
                                old_com,
                            },
                        )
                        .expect("reserved fragment capacity");
                    if p.kind == BodyKind::StoneFragment {
                        let child = self.props.iter_mut().find(|p| p.id == new_id).unwrap();
                        child.kind = BodyKind::StoneFragment;
                        child.fracture_cooldown = 0.12;
                    }
                    self.configure_glow(new_id, p.glow);
                    self.configure_construction(new_id, data);
                }
            } else {
                debris_budget -= raster.count();
                for v in raster.voxels() {
                    let local = Vector::new(
                        (v.x - raster.origin[0]) as f32 + 0.5 - raster.width as f32 * 0.5,
                        (v.y - raster.origin[1]) as f32 + 0.5 - raster.height as f32 * 0.5,
                    );
                    let offset = Vector::new(
                        local.x * angle.cos() - local.y * angle.sin(),
                        local.x * angle.sin() + local.y * angle.cos(),
                    );
                    let pos = centre + offset;
                    let d = pos / PX - old_com;
                    let speed = (velocity + Vector::new(-d.y, d.x) * omega) * PX;
                    debris_out.push(ReleasedPixel {
                        color: 0,
                        x: pos.x,
                        y: pos.y,
                        vx: speed.x,
                        vy: speed.y,
                        mat: debris(v.mat),
                    });
                }
            }
        }
        debris_out
    }
    pub fn new(x: f32, y: f32) -> Self {
        let player_profile = crate::game_data::initial().actors[0].physics();
        let mut scene = PhysicsWorld::new();
        scene.gravity = Vector::new(0.0, GRAVITY);
        let (player, _) = scene.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(x / PX, (y + 9.5) / PX))
                .locked_axes(LockedAxes::ROTATION_LOCKED)
                .ccd_enabled(true)
                .can_sleep(false)
                .gravity_scale(player_profile.gravity_scale),
            ColliderBuilder::capsule_y(5.5 / PX, 4.0 / PX)
                .collision_groups(InteractionGroups::new(
                    Group::GROUP_2,
                    Group::ALL,
                    InteractionTestMode::And,
                ))
                .mass(player_profile.mass)
                .friction(0.0)
                .friction_combine_rule(CoefficientCombineRule::Min)
                .restitution(0.0),
        );
        scene.bodies[player].recompute_mass_properties_from_colliders(&scene.colliders);
        Self {
            welds: Default::default(),
            player_water_motion: None,
            flows: Default::default(),
            flow_loads: Default::default(),
            flow_generation: 0,
            restored_flow_revision: None,
            player_field_drive: Default::default(),
            fields: Default::default(),
            fields_applied_revision: 0,
            scene,
            props: Vec::new(),
            dormant: Default::default(),
            stream_rest: Default::default(),
            pending_stream_rest: Vec::new(),
            player,
            tiles: HashMap::new(),
            terrain_needed: Vec::new(),
            terrain_seen: std::collections::HashSet::new(),
            next_id: 1,
            snow_bodies: HashMap::new(),
            released_pixels: Vec::new(),
            debris_store: Default::default(),
            leaf_event: 0,
            wood_support_checks: Default::default(),
            gravity_gun: Default::default(),
            drag: Default::default(),
        }
    }
    pub fn spawn(&mut self, kind: BodyKind, x: f32, y: f32) -> Option<u32> {
        if matches!(
            kind,
            BodyKind::TerrainChunk
                | BodyKind::Tree
                | BodyKind::Stalactite
                | BodyKind::Outcrop
                | BodyKind::StoneFragment
        ) {
            return None;
        }
        self.spawn_sized(kind, x, y, kind.size(), 0.0, None)
    }
    pub fn spawn_custom(&mut self, kind: BodyKind, x: f32, y: f32, size: [f32; 2]) -> Option<u32> {
        if !matches!(kind, BodyKind::Crate | BodyKind::Beam | BodyKind::Rock)
            || !size
                .into_iter()
                .all(|n| n.is_finite() && (1.0..=256.0).contains(&n))
        {
            return None;
        }
        self.spawn_sized(kind, x, y, size, 0.0, None)
    }
    fn spawn_sized(
        &mut self,
        kind: BodyKind,
        x: f32,
        y: f32,
        size: [f32; 2],
        angle: f32,
        mass: Option<f32>,
    ) -> Option<u32> {
        if self.props.len() >= MAX_BODIES || self.stored_body_count() >= MAX_STORED_BODIES {
            return None;
        }
        let shape = if kind == BodyKind::Rock {
            ColliderBuilder::ball(size[0] * 0.5 / PX)
        } else {
            ColliderBuilder::cuboid(size[0] * 0.5 / PX, size[1] * 0.5 / PX)
        };
        let raster = if kind == BodyKind::Rock {
            let w = size[0] as usize;
            let h = size[1] as usize;
            let mut cells = vec![0; w * h];
            for yy in 0..h {
                for xx in 0..w {
                    if (xx as f32 + 0.5 - w as f32 * 0.5).powi(2)
                        + (yy as f32 + 0.5 - h as f32 * 0.5).powi(2)
                        < (size[0] * 0.5).powi(2)
                    {
                        cells[yy * w + xx] = 2;
                    }
                }
            }
            Some(Raster {
                width: w,
                height: h,
                origin: [
                    (x - size[0] * 0.5).floor() as i32,
                    (y - size[1] * 0.5).floor() as i32,
                ],
                cells,
                colors: Vec::new(),
                trunk: Vec::new(),
            })
        } else {
            None
        };
        let raster_mass = raster.as_ref().map(|r| r.mass());
        let material_id = if raster.is_some() {
            2
        } else {
            crate::catalog::get()
                .body(kind)
                .material
                .expect("validated body material")
        };
        let mut collider = shape
            .density(kind.density())
            .friction(crate::catalog::get().material(material_id).friction)
            .friction_combine_rule(CoefficientCombineRule::Min)
            .restitution(0.0);
        if let Some(mass) = mass {
            collider = collider.mass(mass);
        } else if let Some(value) = raster_mass {
            collider = collider.mass(value);
        }
        let (handle, _) = self.scene.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(x / PX, y / PX))
                .rotation(angle)
                .linear_damping(0.15)
                .angular_damping(0.5)
                .ccd_enabled(true),
            collider,
        );
        self.scene.bodies[handle].recompute_mass_properties_from_colliders(&self.scene.colliders);
        let id = self.next_id;
        self.next_id += 1;
        let catalog_lease = crate::catalog::get();
        let m = catalog_lease.material_profile(material_id);
        let reference_mass = raster_mass.map_or_else(
            || size[0] * size[1] * crate::catalog::get().material(material_id).density,
            |m| m * PX * PX,
        );
        let mut field_composition = crate::engine::material::ResponseMass::default();
        field_composition.add_profile(f64::from(reference_mass), m);
        self.props.push(Prop {
            thermal: None,
            field_composition,
            last_field_acceleration: [0.0; 2],
            last_field_revision: u64::MAX,
            last_field_position: [0.0; 2],
            glow: Default::default(),
            wood_damage: Vec::new(),
            physics_enabled: true,
            destructible: true,
            id,
            kind,
            size,
            handle,
            raster,
            passable: false,
            foreground: false,
            root: None,
            construction: [0.0; 4],
            flex: [0.0; 8],
            foliage: [0.0; 8],
            skeleton: None,
            fracture_cooldown: 0.0,
            fluid: None,
            fluid_fraction: 0.0,
            fluid_drag: Default::default(),
            fluid_load: Default::default(),
        });
        Some(id)
    }
    pub fn restore_player_velocity(&mut self, x: f32, y: f32) {
        self.scene.bodies[self.player].set_linvel(Vector::new(x / PX, y / PX), true);
    }
    pub fn teleport_player(&mut self, x: f32, y: f32) {
        self.cancel_gravity_gun();
        self.player_water_motion = None;
        self.player_field_drive = Default::default();
        let b = &mut self.scene.bodies[self.player];
        b.set_translation(Vector::new(x / PX, (y + 9.5) / PX), true);
        b.set_linvel(Vector::ZERO, true);
    }
    /// Rebuild only changed snow strips, on their original rigid body, with zero added mass.
    pub fn set_snow_cover(&mut self, strips: &[(u32, [f32; 4])]) {
        // Arena free slots affect contact ordering. Never mutate the scene in
        // randomized hash iteration order, even for distant/removed geometry.
        let mut groups: std::collections::BTreeMap<u32, Vec<[f32; 4]>> =
            std::collections::BTreeMap::new();
        for &(id, r) in strips {
            groups.entry(id).or_default().push(r);
        }
        let mut stale: Vec<_> = self
            .snow_bodies
            .keys()
            .filter(|id| !groups.contains_key(id))
            .copied()
            .collect();
        stale.sort_unstable();
        for id in stale {
            if let Some(old) = self.snow_bodies.remove(&id) {
                for h in old.colliders {
                    if self.scene.colliders.contains(h) {
                        self.scene.remove_collider(h);
                    }
                }
            }
        }
        for (id, rects) in groups {
            if self.snow_bodies.get(&id).is_some_and(|s| {
                s.rects == rects
                    && s.colliders
                        .iter()
                        .all(|&h| self.scene.colliders.contains(h))
            }) {
                continue;
            }
            if let Some(old) = self.snow_bodies.remove(&id) {
                for h in old.colliders {
                    if self.scene.colliders.contains(h) {
                        self.scene.remove_collider(h);
                    }
                }
            }
            let Some(p) = self.props.iter().find(|p| p.id == id && !p.passable) else {
                continue;
            };
            let parent = p.handle;
            let colliders = rects
                .iter()
                .map(|r| {
                    self.scene.insert_collider(
                        ColliderBuilder::cuboid(r[2] * 0.5 / PX, r[3] * 0.5 / PX)
                            .translation(Vector::new(
                                (r[0] + r[2] * 0.5) / PX,
                                (r[1] + r[3] * 0.5) / PX,
                            ))
                            .density(0.0)
                            .friction(0.35)
                            .restitution(0.0)
                            .user_data(0x534e4f57)
                            .build(),
                        Some(parent),
                    )
                })
                .collect();
            self.snow_bodies.insert(id, SnowBody { rects, colliders });
        }
    }
    pub(crate) fn snow_solid(&self, x: f32, y: f32) -> bool {
        !self.snow_bodies.is_empty() && self.props.iter().any(|p| self.prop_snow_solid(p, x, y))
    }
    pub(crate) fn prop_snow_solid(&self, p: &Prop, x: f32, y: f32) -> bool {
        let Some(s) = self.snow_bodies.get(&p.id) else {
            return false;
        };
        let b = &self.scene.bodies[p.handle];
        if !b.is_enabled() {
            return false;
        }
        let q = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        s.rects
            .iter()
            .any(|r| q.x >= r[0] && q.x < r[0] + r[2] && q.y >= r[1] && q.y < r[1] + r[3])
    }
    pub(crate) fn snow_at_prop(&self, p: &Prop, x: f32, y: f32) -> Option<[f32; 2]> {
        let b = self.scene.bodies.get(p.handle)?;
        if !b.is_enabled() {
            return None;
        }
        let q = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        let fallen = p.skeleton.as_ref().is_some_and(|s| s.fallen);
        let q = if fallen {
            [q.x, q.y]
        } else {
            p.unbend([q.x, q.y])
        };
        let hit = p.raster.as_ref().map_or_else(
            || self.prop_solid(p, x, y, false),
            |r| {
                if fallen {
                    r.actor_solid_at(q[0], q[1])
                } else {
                    r.at(q[0], q[1]) != 0
                }
            },
        );
        hit.then_some(q)
    }
    pub fn point_solid(&self, x: f32, y: f32) -> bool {
        self.point_solid_for(x, y, false)
    }
    fn actor_one_way(prop: &Prop) -> bool {
        !prop.passable
            && prop.physics_enabled
            && prop.construction[0] == 0.0
            && prop.raster.as_ref().is_some_and(|r| !r.trunk.is_empty())
    }
    /// Side/navigation query: one-way supports do not form walls.
    pub fn point_actor_barrier(&self, x: f32, y: f32) -> bool {
        self.snow_solid(x, y)
            || self
                .props
                .iter()
                .any(|p| !Self::actor_one_way(p) && self.prop_solid(p, x, y, true))
    }
    /// A foot probe may only discover the upper surface, never a floor inside wood.
    pub fn actor_supported_at(&self, x: f32, feet: f32, probe: f32) -> bool {
        self.snow_solid(x, probe)
            || self.props.iter().any(|p| {
                self.prop_solid(p, x, probe, true)
                    && (!Self::actor_one_way(p)
                        || !self.prop_solid(
                            p,
                            x,
                            feet - crate::catalog::get().tree_passage.support_skin,
                            true,
                        ))
            })
    }
    pub fn actor_tree_speed(&self, position: [f32; 2], size: [f32; 2]) -> f32 {
        for p in &self.props {
            if !Self::actor_one_way(p) {
                continue;
            }
            let b = &self.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let radius = (p.size[0] + p.size[1]) * 0.5 + size[0] + size[1];
            if (position[0] - t.x).abs() > radius || (position[1] - t.y).abs() > radius {
                continue;
            }
            for y in [0.25, 0.6, 0.97] {
                for x in [-0.65, 0.0, 0.65] {
                    if self.prop_solid(
                        p,
                        position[0] + x * size[0],
                        position[1] + y * size[1],
                        true,
                    ) {
                        return crate::catalog::get().tree_passage.speed_scale;
                    }
                }
            }
        }
        1.0
    }
    pub fn point_actor_solid(&self, x: f32, y: f32) -> bool {
        self.point_solid_for(x, y, true)
    }
    fn point_solid_for(&self, x: f32, y: f32, actor: bool) -> bool {
        self.snow_solid(x, y)
            || self
                .props
                .iter()
                .any(|prop| self.prop_solid(prop, x, y, actor))
    }
    pub(crate) fn prop_solid(&self, prop: &Prop, x: f32, y: f32, actor: bool) -> bool {
        let b = &self.scene.bodies[prop.handle];
        if !b.is_enabled() || prop.passable || actor && prop.construction[3] > 0.5 {
            return false;
        }
        let t = b.translation() * PX;
        let extent = (prop.size[0] + prop.size[1]) * 0.5
            + prop
                .skeleton
                .as_ref()
                .map_or(0.0, |r| r.displacement_extent())
            + 1.0;
        if (x - t.x).abs() > extent || (y - t.y).abs() > extent {
            return false;
        }
        let local = b
            .position()
            .inverse_transform_point(Vector::new(x / PX, y / PX))
            * PX;
        if prop.construction[0] > 0.0 {
            return local.x.abs() < prop.construction[0] * 0.5
                && local.y.abs() < prop.construction[1] * 0.5;
        }
        if let Some(r) = &prop.raster {
            if actor || !r.trunk.is_empty() {
                let q = if prop.skeleton.as_ref().is_some_and(|s| s.fallen) {
                    [local.x, local.y]
                } else {
                    prop.unbend([local.x, local.y])
                };
                r.actor_solid_at(q[0], q[1])
            } else {
                !matches!(r.at(local.x, local.y), 0 | 14)
            }
        } else if prop.kind == BodyKind::Rock {
            local.length_squared() <= (prop.size[0] * 0.5).powi(2)
        } else {
            local.x.abs() < prop.size[0] * 0.5 && local.y.abs() < prop.size[1] * 0.5
        }
    }
    fn revision(world: &World, tx: i32, ty: i32) -> Option<u64> {
        let key = ((tx * 32).div_euclid(CHUNK), (ty * 32).div_euclid(CHUNK));
        world
            .chunks
            .get(&key)
            .map(|c| c.collision_revision[(ty.rem_euclid(4) * 4 + tx.rem_euclid(4)) as usize])
    }
    pub(crate) fn initialize_restored_contacts(&mut self, world: &World, camera: [f32; 2]) {
        self.sync_terrain(world, camera, self.scene.integration_parameters.dt);
        crate::engine::restore_contacts::initialize(&mut self.scene);
    }
    fn sync_terrain(&mut self, world: &World, camera: [f32; 2], dt: f32) {
        let x0 = (camera[0] as i32 - 96).div_euclid(32);
        let y0 = (camera[1] as i32 - 96).div_euclid(32);
        self.terrain_needed.clear();
        self.terrain_seen.clear();
        let mut add = |key| {
            if self.terrain_seen.insert(key) {
                self.terrain_needed.push(key);
            }
        };
        for ty in y0..=y0 + 16 {
            for tx in x0..=x0 + 19 {
                add((tx, ty));
            }
        }
        // Large trunks can reach well beyond the viewport's fixed safety apron.
        // Keep ground under every enabled hard collider, including its next step.
        for p in &self.props {
            let body = &self.scene.bodies[p.handle];
            if !p.physics_enabled || p.passable || !body.is_dynamic() {
                continue;
            }
            let t = body.translation() * PX;
            let a = body.rotation().angle();
            let ex = a.cos().abs() * p.size[0] * 0.5 + a.sin().abs() * p.size[1] * 0.5;
            let ey = a.sin().abs() * p.size[0] * 0.5 + a.cos().abs() * p.size[1] * 0.5;
            let margin = p.skeleton.as_ref().map_or(0.0, |s| s.displacement_extent());
            if t.x + ex + margin < camera[0] - 40.0
                || t.x - ex - margin > camera[0] + 440.0
                || t.y + ey + margin < camera[1] - 40.0
                || t.y - ey - margin > camera[1] + 340.0
            {
                continue;
            }
            if world
                .get((t.x - ex).floor() as i32, (t.y - ey).floor() as i32)
                .is_none()
                || world
                    .get((t.x + ex).floor() as i32, (t.y + ey).floor() as i32)
                    .is_none()
            {
                continue;
            }
            let sweep = (body.linvel().length() * PX * dt
                + body.angvel().abs() * p.size[0].hypot(p.size[1]) * 0.5 * dt)
                .min(64.0)
                + 2.0;
            for &handle in body.colliders() {
                let c = &self.scene.colliders[handle];
                if c.is_sensor() {
                    continue;
                }
                let pose = *body.position() * *c.position_wrt_parent().unwrap();
                let aabb = c.shape().compute_aabb(&pose);
                let minx = ((aabb.mins.x * PX - sweep).floor() as i32)
                    .div_euclid(32)
                    .clamp(-1, 512);
                let maxx = ((aabb.maxs.x * PX + sweep).floor() as i32)
                    .div_euclid(32)
                    .clamp(-1, 512);
                let miny = ((aabb.mins.y * PX - sweep).floor() as i32)
                    .div_euclid(32)
                    .clamp(-1, 160);
                let maxy = ((aabb.maxs.y * PX + sweep).floor() as i32)
                    .div_euclid(32)
                    .clamp(-1, 160);
                for ty in miny..=maxy {
                    for tx in minx..=maxx {
                        add((tx, ty));
                    }
                }
            }
        }
        for &(tx, ty) in &self.terrain_needed {
            let key = (tx, ty);
            let revision = Self::revision(world, tx, ty);
            if self.tiles.get(&key).is_some_and(|t| t.revision == revision) {
                continue;
            }
            let mut reusable: HashMap<[i32; 4], ColliderHandle> = self
                .tiles
                .remove(&key)
                .map(|old| old.rects.into_iter().zip(old.colliders).collect())
                .unwrap_or_default();
            let mut classes = [0; 1024];
            let mut materials = [0; 32];
            for y in 0..32 {
                world.material_row(tx * 32, ty * 32 + y, &mut materials, 2);
                for (x, &mat) in materials.iter().enumerate() {
                    if crate::reactive_liquids::solid_material(mat) {
                        classes[y as usize * 32 + x] =
                            crate::catalog::get().material(mat).collision_class;
                    }
                }
            }
            let rects = crate::engine::terrain_mesh::rectangles(&classes);
            let colliders = rects
                .iter()
                .map(|&r| {
                    let mat = world.get(tx * 32 + r[0], ty * 32 + r[1]).unwrap_or(2);
                    let friction = crate::catalog::get().material(mat).friction;
                    if let Some(h) = reusable.remove(&r) {
                        self.scene.colliders[h].set_friction(friction);
                        self.scene.colliders[h]
                            .set_friction_combine_rule(CoefficientCombineRule::Min);
                        return h;
                    }
                    self.scene.insert_collider(
                        ColliderBuilder::cuboid(r[2] as f32 * 0.5 / PX, r[3] as f32 * 0.5 / PX)
                            .translation(Vector::new(
                                (tx as f32 * 32.0 + r[0] as f32 + r[2] as f32 * 0.5) / PX,
                                (ty as f32 * 32.0 + r[1] as f32 + r[3] as f32 * 0.5) / PX,
                            ))
                            .friction(friction)
                            .friction_combine_rule(CoefficientCombineRule::Min)
                            .restitution(0.0),
                        None,
                    )
                })
                .collect();
            let mut retired: Vec<_> = reusable.into_iter().collect();
            retired.sort_unstable_by_key(|(rect, _)| *rect);
            for (_, h) in retired {
                self.scene.remove_collider(h);
            }
            self.tiles.insert(
                key,
                Tile {
                    revision,
                    rects,
                    colliders,
                },
            );
        }
        let mut obsolete: Vec<_> = self
            .tiles
            .keys()
            .filter(|key| !self.terrain_seen.contains(key))
            .copied()
            .collect();
        obsolete.sort_unstable();
        for key in obsolete {
            for c in self.tiles.remove(&key).unwrap().colliders {
                self.scene.remove_collider(c);
            }
        }
    }
    pub fn accept_fluid(&mut self, sample: FluidSample) {
        if sample.area.is_finite()
            && sample.area >= 0.0
            && sample.moment.is_finite()
            && [sample.x, sample.y].iter().all(|v| v.is_finite())
            && sample
                .velocity
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 240.001)
            && let Some(p) = self.props.iter_mut().find(|p| p.id == sample.id)
            && p.fluid.is_none_or(|old| sample.tick >= old.tick)
        {
            p.fluid = Some(sample);
        }
    }
    pub fn swim(&mut self, immersion: f32, jump: bool, down: bool) {
        let b = &mut self.scene.bodies[self.player];
        let amount = immersion.clamp(0.0, 1.0);
        b.set_gravity_scale(
            crate::game_data::initial().actors[0]
                .physics()
                .gravity_scale
                * (1.0 - amount * 0.88),
            true,
        );
        if amount > 0.15 {
            let mut v = b.linvel();
            v.y = (v.y * (1.0 - amount * 0.075)).min(45.0 / PX);
            if jump {
                v.y = (-80.0 / PX).min(v.y);
            }
            if down {
                v.y = 55.0 / PX;
            }
            b.set_linvel(v, true);
        }
    }
    pub fn accept_player_current(&mut self, sample: crate::engine::medium_drag::MediumSample) {
        if sample.valid()
            && sample.velocity.iter().all(|v| v.abs() <= 240.001)
            && self
                .player_water_motion
                .is_none_or(|old| sample.tick >= old.tick)
        {
            self.player_water_motion = Some(sample);
        }
    }
    pub fn step(&mut self, world: &World, player: &mut Player, step: PhysicsStep) {
        let PhysicsStep {
            camera,
            direction,
            jump,
            free_camera,
            tick,
            dt,
        } = step;
        // Recheck at most one restored damaged tree per step. Do not
        // change paused editor snapshots or allocate IDs while restoring them.
        if let Some(id) = self.wood_support_checks.pop_front()
            && let Some(p) = self
                .props
                .iter()
                .find(|p| p.id == id && p.passable && p.physics_enabled && p.kind == BodyKind::Tree)
        {
            let t = self.scene.bodies[p.handle].translation() * PX;
            if (t.x - camera[0] - 200.0).abs() < 520.0 && (t.y - camera[1] - 150.0).abs() < 520.0 {
                let released = self.cut_wood(id, &[]);
                self.released_pixels.extend(released);
            } else {
                self.wood_support_checks.push_back(id);
            }
        }
        for p in &mut self.props {
            p.fracture_cooldown = (p.fracture_cooldown - dt).max(0.0);
        }
        let props = &self.props;
        let dormant = &self.dormant;
        self.welds.sync(
            &mut self.scene,
            |id| {
                if let Some(p) = props.iter().find(|p| p.id == id) {
                    crate::engine::welds::Body::Live(p.handle)
                } else if dormant.values().any(|list| list.iter().any(|p| p.id == id)) {
                    crate::engine::welds::Body::Dormant
                } else {
                    crate::engine::welds::Body::Missing
                }
            },
            |[x, y, tag]| world.get(x, y).is_none_or(|m| m == tag as u8),
        );
        self.sync_terrain(
            world,
            if free_camera {
                camera
            } else {
                [player.x - 200.0, player.y - 150.0]
            },
            dt,
        );
        self.scene.integration_parameters.dt = dt;
        self.scene.bodies[self.player].set_enabled(!free_camera);
        self.initialize_streamed_contacts(world);
        let grounded = [-3.0, 0.0, 3.0].iter().any(|dx| {
            world.solid(
                (player.x + dx).floor() as i32,
                (player.y + 19.6).floor() as i32,
            ) || self.actor_supported_at(player.x + dx, player.y + 19.0, player.y + 19.6)
        });
        let lava_near = crate::lava_motion::near(world, camera);
        let lava_motion = crate::lava_motion::Motion::configured();
        let actor_lava = if lava_near {
            crate::lava_motion::actor_fraction(world, player.x, player.y)
        } else {
            0.0
        };
        let profile = crate::game_data::initial().actors[0].physics();
        let water = self
            .player_water_motion
            .filter(|_| profile.water_resistance > 0.0)
            .map_or(Default::default(), |s| {
                s.at([player.x, player.y + 8.0], tick, 6, 24.0)
            });
        let field_acceleration = if !free_camera && !self.fields.is_empty() {
            let t = self.scene.bodies[self.player].center_of_mass() * PX;
            self.fields
                .acceleration([t.x, t.y], profile.field_response, None)
        } else {
            [0.0; 2]
        };
        let mut flow = if !free_camera && profile.flow_resistance > 0.0 && !self.flows.is_empty() {
            let t = self.scene.bodies[self.player].center_of_mass() * PX;
            self.flows.sample([t.x, t.y], None)
        } else {
            Default::default()
        };
        flow.coverage *= 1.0 - water.coverage;
        let driven = !free_camera
            && (field_acceleration != [0.0; 2]
                || flow.coverage > 0.0
                || water.coverage > 0.0 && profile.water_resistance > 0.0
                || self.player_field_drive.0 != 0.0);
        let surface_friction = if !free_camera && grounded {
            self.surface_friction(world, [player.x, player.y + 19.6])
        } else {
            0.85
        };
        let tree_speed = self.actor_tree_speed([player.x, player.y], [4.0, 19.0]);
        let mut field_command = 0.0;
        let mut applied_delta = field_acceleration.map(|a| a * dt);
        {
            let b = &mut self.scene.bodies[self.player];
            if !free_camera {
                let mut v = b.linvel();
                // Stop before a tall static wall rather than re-injecting a full
                // horizontal velocity into it every tick. This also prevents
                // catching the internal seam of adjacent terrain collider tiles.
                let front = player.x + direction * (4.1 + 76.0 * dt);
                let wall = direction != 0.0
                    && [1.0, 8.0, 15.0].iter().any(|dy| {
                        world.solid(front.floor() as i32, (player.y + dy).floor() as i32)
                    });
                v.x = if wall {
                    0.0
                } else {
                    direction * 76.0 / PX
                        * tree_speed
                        * (1.0 + (lava_motion.actor_speed - 1.0) * actor_lava)
                };
                if !wall && grounded && surface_friction < 0.8 {
                    v.x = crate::engine::surface_motion::approach(
                        b.linvel().x * PX,
                        v.x * PX,
                        surface_friction,
                        GRAVITY * PX,
                        dt,
                    ) / PX;
                }
                if driven {
                    field_command = v.x * PX;
                    let carry = self
                        .player_field_drive
                        .begin((-profile.field_decay * dt).exp());
                    v.x += carry / PX;
                }
                if jump && grounded {
                    v.y = -205.0 / PX * (1.0 - actor_lava * 0.7);
                }
                b.set_linvel(v, true);
                b.reset_forces(false);
                lava_motion.apply(b, actor_lava, dt);
                if flow.coverage > 0.0 {
                    let v = b.linvel() * PX;
                    let delta = flow.delta_velocity(
                        [v.x + applied_delta[0], v.y + applied_delta[1]],
                        profile.flow_resistance * dt / b.mass().max(0.0001),
                    );
                    applied_delta[0] += delta[0];
                    applied_delta[1] += delta[1];
                }
                if water.coverage > 0.0 && profile.water_resistance > 0.0 {
                    let v = b.linvel() * PX;
                    let delta = water.delta_velocity(
                        [v.x + applied_delta[0], v.y + applied_delta[1]],
                        profile.water_resistance * dt / b.mass().max(0.0001),
                    );
                    applied_delta[0] += delta[0];
                    applied_delta[1] += delta[1];
                }
                if applied_delta != [0.0; 2] && dt > 0.0 {
                    b.add_force(Vector::from(applied_delta) * (b.mass() / (PX * dt)), false);
                }
                if grounded && direction != 0.0 {
                    let nx = player.x + direction * 1.5;
                    let blocked = |y: f32| {
                        (0..19).any(|dy| {
                            [-3, 3].iter().any(|dx| {
                                world.solid(
                                    (nx + *dx as f32).floor() as i32,
                                    (y + dy as f32).floor() as i32,
                                )
                            })
                        })
                    };
                    if blocked(player.y)
                        && let Some(up) = (1..=3).find(|up| !blocked(player.y - *up as f32))
                    {
                        let t = b.translation();
                        b.set_translation(Vector::new(t.x, t.y - up as f32 / PX), true);
                    }
                }
            }
        }
        // Preserve the legacy force calibration (rho30 for catalogue density45)
        // while allowing the current water definition to change its density.
        let fluid_density =
            WATER_DENSITY * crate::catalog::get().material(255).density.max(0.001) / 45.0;
        for p in &mut self.props {
            let b = &mut self.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let angle = b.rotation().angle();
            let hx = angle.cos().abs() * p.size[0] * 0.5 + angle.sin().abs() * p.size[1] * 0.5;
            let hy = angle.sin().abs() * p.size[0] * 0.5 + angle.cos().abs() * p.size[1] * 0.5;
            let margin = p.skeleton.as_ref().map_or(0.0, |r| r.displacement_extent());
            let near = t.x + hx + margin >= camera[0] - 40.0
                && t.x - hx - margin <= camera[0] + 440.0
                && t.y + hy + margin >= camera[1] - 40.0
                && t.y - hy - margin <= camera[1] + 340.0;
            let loaded = p.passable
                || world
                    .get((t.x - hx).floor() as i32, (t.y - hy).floor() as i32)
                    .is_some()
                    && world
                        .get((t.x + hx).floor() as i32, (t.y + hy).floor() as i32)
                        .is_some();
            b.set_enabled(p.physics_enabled && near && loaded);
            b.reset_forces(false);
            b.reset_torques(false);
            p.fluid_fraction = 0.0;
            if lava_near && p.physics_enabled && !p.passable && b.is_dynamic() && near && loaded {
                let contact = crate::lava_motion::prop_contact(world, p, b);
                lava_motion.apply(b, contact.fraction, dt);
            }
            if p.physics_enabled
                && b.is_dynamic()
                && near
                && loaded
                && let Some(sample) = p.fluid
                && sample.area > 0.0
                && tick.saturating_sub(sample.tick) <= 8
                && (t.x - sample.x).abs() + (t.y - sample.y).abs() < 32.0
            {
                let mut area = sample.area / (PX * PX);
                let total = if let Some(r) = &p.raster {
                    r.count() as f32 / (PX * PX)
                } else if p.kind == BodyKind::Rock {
                    std::f32::consts::PI * (p.size[0] * 0.5 / PX).powi(2)
                } else {
                    p.size[0] * p.size[1] / (PX * PX)
                };
                let mass = b.mass();
                let partial = area > 0.0 && area < total * 0.9999;
                let waterline = total / (2.0 * hy / PX).max(1.0 / PX);
                // GPU feedback describes an older pose. Predict the displaced
                // volume at this pose instead of applying an out-of-phase spring.
                if partial {
                    area = (area + (t.y - sample.y) / PX * waterline).clamp(0.0, total);
                }
                let fraction = (area / total.max(0.0001)).clamp(0.0, 1.0);
                p.fluid_fraction = fraction;
                let stiffness = fluid_density * GRAVITY * waterline;
                let rate = if partial {
                    (2.8 * (stiffness / mass.max(0.001)).sqrt()).clamp(8.0, 40.0)
                } else {
                    8.0
                };
                let v = b.linvel();
                let changed = p.fluid_drag.observe(sample.velocity, 1.0);
                if changed && b.is_sleeping() {
                    b.wake_up(true);
                }
                let retention = [
                    (-4.0 * fraction * dt).exp(),
                    (-rate * fraction.sqrt() * dt).exp(),
                ];
                if !b.is_sleeping() {
                    b.set_linvel(Vector::new(v.x * retention[0], v.y * retention[1]), false);
                }
                if dt > 0.0 {
                    let carried = p.fluid_drag.relax([0.0; 2], retention);
                    b.add_force(Vector::from(carried) * (mass / (PX * dt)), false);
                }
                b.set_angvel(b.angvel() * (-24.0 * fraction.sqrt() * dt).exp(), false);
                let moment = sample.moment - sample.area * (b.center_of_mass().x * PX - t.x);
                let torque = -moment / (PX * PX * PX) * fluid_density * GRAVITY;
                let load_changed = p.fluid_load.observe(
                    [area * fluid_density, torque],
                    [mass * 0.08, mass * GRAVITY * (hx / PX) * 0.02],
                );
                let wake = b.is_sleeping() && load_changed;
                b.add_force(Vector::new(0.0, -area * fluid_density * GRAVITY), wake);
                b.add_torque(torque, wake);
            } else {
                let removed = p.fluid_load.observe(
                    [0.0; 2],
                    [b.mass() * 0.08, b.mass() * GRAVITY * (hx / PX) * 0.02],
                );
                if removed && b.is_enabled() && b.is_dynamic() && b.is_sleeping() {
                    b.wake_up(true);
                }
                p.fluid_drag = Default::default();
            }
        }
        self.apply_fields();
        self.apply_flows(dt);
        let passage = crate::catalog::get().tree_passage;
        self.apply_gravity_gun_force();
        self.scene.step_with_events(
            &crate::engine::one_way::OneWayContacts {
                actors: Group::GROUP_2,
                platforms: Group::GROUP_3,
                skin: passage.support_skin / PX,
                min_up_normal: passage.min_up_normal,
                dt,
            },
            &(),
        );
        if !free_camera {
            let b = &self.scene.bodies[self.player];
            let t = b.translation() * PX;
            let v = b.linvel() * PX;
            if driven {
                self.player_field_drive
                    .finish(v.x, field_command, applied_delta[0]);
                if self.player_field_drive.0.abs() < 0.01 {
                    self.player_field_drive.0 = 0.0;
                }
            }
            player.x = t.x;
            player.y = t.y - 9.5;
            player.vx = v.x;
            player.vy = v.y;
            player.grounded = grounded && v.y >= -5.0;
        }
    }
    /// Restore derived load caches without replaying a source change on saved sleeping bodies.
    pub fn restore_field_sources(
        &mut self,
        sources: Vec<crate::engine::fields::RadialSource>,
    ) -> anyhow::Result<()> {
        self.fields.replace(sources)?;
        for p in &mut self.props {
            let b = &self.scene.bodies[p.handle];
            let t = b.center_of_mass() * PX;
            p.last_field_acceleration =
                self.fields
                    .acceleration([t.x, t.y], p.field_composition.response(), Some(p.id));
            p.last_field_position = [t.x, t.y];
            p.last_field_revision = self.fields.revision();
        }
        Ok(())
    }
    pub fn restore_flow_sources(
        &mut self,
        sources: Vec<crate::engine::flows::FlowSource>,
    ) -> anyhow::Result<()> {
        self.flows.replace(sources)?;
        self.flow_loads.clear();
        self.restored_flow_revision = Some(self.flows.revision());
        Ok(())
    }
    fn apply_flows(&mut self, dt: f32) {
        if self.flows.is_empty() {
            if !self.flow_loads.is_empty() {
                for p in &self.props {
                    if let Some(old) = self.flow_loads.get(&p.id) {
                        let b = &mut self.scene.bodies[p.handle];
                        if b.is_enabled()
                            && b.is_dynamic()
                            && old.acceleration[0].abs() + old.acceleration[1].abs() > 0.01
                        {
                            b.wake_up(true);
                        }
                    }
                }
                self.flow_loads.clear();
            }
            self.restored_flow_revision = None;
            return;
        }
        if dt <= 0.0 {
            return;
        }
        if self.flow_generation != self.next_id || self.flow_loads.len() > self.props.len() {
            self.flow_loads
                .retain(|id, _| self.props.iter().any(|p| p.id == *id));
            self.flow_generation = self.next_id;
        }
        for p in &self.props {
            let b = &mut self.scene.bodies[p.handle];
            if !p.physics_enabled || p.passable || !b.is_enabled() || !b.is_dynamic() {
                continue;
            }
            // Isotropic perimeter/area approximation, normalized to a one-pixel grain.
            let rate = p.flow_rate(b.mass());
            let t = b.center_of_mass() * PX;
            let pos = [t.x, t.y];
            let old = self.flow_loads.get(&p.id);
            let sample = if let Some(c) = old.filter(|c| {
                b.is_sleeping() && c.revision == self.flows.revision() && c.position == pos
            }) {
                c.sample
            } else if rate > 0.0 {
                self.flows.sample(pos, Some(p.id))
            } else {
                Default::default()
            };
            let v = b.linvel() * PX;
            let delta = sample.delta_velocity([v.x, v.y], rate * dt);
            let a = delta.map(|x| x / dt);
            let previous = old.map_or([0.0; 2], |x| x.acceleration);
            let changed = (a[0] - previous[0]).abs() + (a[1] - previous[1]).abs() > 0.01;
            let restoring =
                old.is_none() && self.restored_flow_revision == Some(self.flows.revision());
            if b.is_sleeping() && changed && !restoring {
                b.wake_up(true);
            }
            if a != [0.0; 2] {
                b.add_force(Vector::from(a) * (b.mass() / PX), false);
            }
            if old.is_some() || sample.coverage > 0.0 {
                self.flow_loads.insert(
                    p.id,
                    FlowLoad {
                        revision: self.flows.revision(),
                        position: pos,
                        sample,
                        acceleration: a,
                    },
                );
            }
        }
        self.restored_flow_revision = None;
    }
    /// Initial centre-of-mass field adapter. No raster scan or game identity in the field solver.
    /// Legacy body density/mass is retained; material selects only field coupling.
    fn apply_fields(&mut self) {
        if self.fields.is_empty() && self.fields_applied_revision == self.fields.revision() {
            return;
        }
        for p in &mut self.props {
            let b = &mut self.scene.bodies[p.handle];
            if !p.physics_enabled || p.passable || !b.is_enabled() || !b.is_dynamic() {
                continue;
            }
            let t = b.center_of_mass() * PX;
            let a = if b.is_sleeping()
                && p.last_field_revision == self.fields.revision()
                && p.last_field_position == [t.x, t.y]
            {
                p.last_field_acceleration
            } else {
                self.fields
                    .acceleration([t.x, t.y], p.field_composition.response(), Some(p.id))
            };
            let changed = (a[0] - p.last_field_acceleration[0]).abs()
                + (a[1] - p.last_field_acceleration[1]).abs()
                > 0.01;
            // An unchanging supported load may sleep; adding/removing/changing a load wakes it.
            if changed && b.is_sleeping() {
                b.wake_up(true);
            }
            if a != [0.0; 2] {
                b.add_force(Vector::new(a[0], a[1]) * (b.mass() / PX), false);
            }
            p.last_field_acceleration = a;
            p.last_field_revision = self.fields.revision();
            p.last_field_position = [t.x, t.y];
        }
        self.fields_applied_revision = self.fields.revision();
    }
    pub fn instances(&self, camera: [f32; 2]) -> Vec<BodyInstance> {
        self.render_data(camera).0
    }
    pub fn render_data(&self, camera: [f32; 2]) -> (Vec<BodyInstance>, Vec<u32>) {
        self.render_data_inner(camera, None)
    }
    pub fn render_data_cached(
        &self,
        camera: [f32; 2],
        cache: &mut crate::body_cache::BodyPixelCache,
    ) -> Vec<BodyInstance> {
        cache.retain_objects(&self.props.iter().map(|p| p.id).collect());
        let required = self
            .props
            .iter()
            .map(|p| {
                p.raster
                    .as_ref()
                    .map_or(0, |r| cache.additional(p.id, false, r.cells.len()))
                    + p.skeleton
                        .as_ref()
                        .map_or(0, |r| cache.additional(p.id, true, r.grid.len() * 2))
            })
            .sum();
        cache.begin_frame(required);
        self.render_data_inner(camera, Some(cache)).0
    }
    fn render_data_inner(
        &self,
        camera: [f32; 2],
        mut cache: Option<&mut crate::body_cache::BodyPixelCache>,
    ) -> (Vec<BodyInstance>, Vec<u32>) {
        let mut pixels = Vec::new();
        let mut bodies: Vec<BodyInstance> = self
            .props
            .iter()
            .filter_map(|p| {
                let b = &self.scene.bodies[p.handle];
                let t = b.translation() * PX;
                let a = b.rotation().angle();
                let hx = a.cos().abs() * p.size[0] * 0.5 + a.sin().abs() * p.size[1] * 0.5;
                let hy = a.sin().abs() * p.size[0] * 0.5 + a.cos().abs() * p.size[1] * 0.5;
                let canopy_margin = p.foliage[4].hypot(p.foliage[5])
                    + p.skeleton.as_ref().map_or(0.0, |r| r.displacement_extent());
                if t.x + hx + canopy_margin < camera[0]
                    || t.x - hx - canopy_margin > camera[0] + 400.0
                    || t.y + hy + canopy_margin < camera[1]
                    || t.y - hy - canopy_margin > camera[1] + 300.0
                {
                    return None;
                }
                let angle = b.rotation().angle();
                let (c, s) = (angle.cos(), angle.sin());
                let hx = p.size[0] * 0.5;
                let hy = p.size[1] * 0.5;
                let art = if let Some(r) = &p.raster {
                    let offset = if let Some(c) = cache.as_deref_mut() {
                        c.raster(p.id, r)
                    } else {
                        let offset = pixels.len();
                        pixels.extend((0..r.cells.len()).map(|i| r.packed_pixel(i)));
                        offset
                    };
                    [
                        offset as f32,
                        r.width as f32,
                        r.height as f32,
                        if cache
                            .as_deref()
                            .map_or_else(|| r.cells.iter().any(|m| *m >= 32), |c| c.extended(p.id))
                        {
                            2.0
                        } else {
                            1.0
                        },
                    ]
                } else {
                    [0.0; 4]
                };
                let texture = if let Some(r) = &p.raster {
                    [
                        r.origin[0] as f32,
                        r.origin[1] as f32,
                        if p.render_layer() > 0 {
                            0.44
                        } else if p.passable {
                            if p.kind == BodyKind::Outcrop {
                                0.66
                            } else {
                                0.86
                            }
                        } else {
                            1.0
                        },
                        p.render_layer() as f32,
                    ]
                } else {
                    [0.0, 0.0, 1.0, p.render_layer() as f32]
                };
                let skeleton = if let Some(rig) = &p.skeleton {
                    let offset = if let Some(c) = cache.as_deref_mut() {
                        c.grid(p.id, &rig.grid)
                    } else {
                        let offset = pixels.len();
                        pixels.extend(rig.grid.iter().flat_map(|q| q.map(f32::to_bits)));
                        offset
                    };
                    [offset as f32, rig.dims[0] as f32, rig.dims[1] as f32, 4.0]
                } else {
                    [0.0; 4]
                };
                Some(BodyInstance {
                    glow: p.glow.gpu(),
                    glow_shape: [p.glow.radius, 0.0, 0.0, 0.0],
                    pose: [t.x, t.y, c, s],
                    shape: [
                        p.size[0],
                        p.size[1],
                        if p.kind == BodyKind::Rock { 1.0 } else { 0.0 },
                        p.kind.code(),
                    ],
                    meta: [
                        p.id as f32,
                        c.abs() * hx + s.abs() * hy + canopy_margin,
                        s.abs() * hx + c.abs() * hy + canopy_margin,
                        if p.passable || !p.physics_enabled {
                            1.0
                        } else {
                            0.0
                        },
                    ],
                    art,
                    texture,
                    flex_left: p.flex[..4].try_into().unwrap(),
                    flex_right: p.skeleton.as_ref().map_or_else(
                        || p.flex[4..].try_into().unwrap(),
                        |r| {
                            [
                                r.displacement_extent(),
                                f32::from(u8::from(r.fallen)),
                                0.0,
                                0.0,
                            ]
                        },
                    ),
                    foliage_area: p.foliage[..4].try_into().unwrap(),
                    foliage_motion: p.foliage[4..].try_into().unwrap(),
                    skeleton,
                    motion: [
                        b.linvel().x * PX,
                        b.linvel().y * PX,
                        b.angvel(),
                        if p.physics_enabled && b.is_dynamic() {
                            b.mass()
                        } else {
                            0.0
                        },
                    ],
                    construction: p.construction,
                })
            })
            .collect();
        // Stable ordering retains the order within each plane without adding
        // another full-screen shader pass or changing simulation/save order.
        bodies.sort_by(|a, b| a.texture[3].total_cmp(&b.texture[3]));
        (bodies, pixels)
    }
    pub fn blast(&mut self, x: f32, y: f32, radius: f32) {
        self.blast_scaled(x, y, radius, crate::weapons::blast_impulse(radius));
    }
    /// Apply an already snapshotted gameplay multiplier to all affected bodies.
    pub fn blast_scaled(&mut self, x: f32, y: f32, radius: f32, impulse_scale: f32) {
        let mut fracture = Vec::new();
        for p in &self.props {
            let b = &mut self.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let d = Vector::new(t.x - x, t.y - y);
            let distance = d.length();
            if distance > radius + p.size[0] * 0.5 {
                continue;
            }
            let strength = (1.0 - distance / (radius + p.size[0] * 0.5)).max(0.0);
            let normal = if distance > 0.01 {
                d / distance
            } else {
                Vector::new(0.0, -1.0)
            };
            if p.physics_enabled {
                b.apply_impulse_at_point(
                    normal * (strength * b.mass() * 7.0 * impulse_scale),
                    Vector::new(x / PX, y / PX),
                    true,
                );
            }
            if p.destructible
                && strength > 0.3
                && p.raster.is_none()
                && matches!(
                    p.kind,
                    BodyKind::Crate | BodyKind::Beam | BodyKind::WoodFragment
                )
                && p.size[0] * p.size[1] > 40.0
                && self.props.len() + fracture.len() * 3 < MAX_BODIES - 4
            {
                fracture.push(p.id);
            }
        }
        for id in fracture {
            let i = self.props.iter().position(|p| p.id == id).unwrap();
            let p = self.props.swap_remove(i);
            let b = &self.scene.bodies[p.handle];
            let pos = b.translation() * PX;
            let angle = b.rotation().angle();
            let velocity = b.linvel();
            let omega = b.angvel();
            let mass = b.mass();
            self.scene.remove_body(p.handle);
            let widths = [
                (p.size[0] * 0.5).floor(),
                p.size[0] - (p.size[0] * 0.5).floor(),
            ];
            let heights = [
                (p.size[1] * 0.5).floor(),
                p.size[1] - (p.size[1] * 0.5).floor(),
            ];
            let mut yy = 0.0;
            for ch in heights {
                let mut xx = 0.0;
                for cw in widths {
                    if cw < 1.0 || ch < 1.0 {
                        continue;
                    }
                    let local = Vector::new(
                        xx + cw * 0.5 - p.size[0] * 0.5,
                        yy + ch * 0.5 - p.size[1] * 0.5,
                    );
                    let offset = Vector::new(
                        local.x * angle.cos() - local.y * angle.sin(),
                        local.x * angle.sin() + local.y * angle.cos(),
                    );
                    if let Some(new) = self.spawn_sized(
                        BodyKind::WoodFragment,
                        pos.x + offset.x,
                        pos.y + offset.y,
                        [cw, ch],
                        angle,
                        Some(mass * cw * ch / (p.size[0] * p.size[1])),
                    ) {
                        let handle = self.props.iter().find(|p| p.id == new).unwrap().handle;
                        let child = &mut self.scene.bodies[handle];
                        child.set_linvel(
                            velocity + Vector::new(-offset.y, offset.x) * (omega / PX),
                            true,
                        );
                        child.set_angvel(omega, true);
                    }
                    xx += cw;
                }
                yy += ch;
            }
        }
    }
}
