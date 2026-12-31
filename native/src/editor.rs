//! Map editing transactions, independent of rendering and DPI.
use crate::{
    fracture::Raster,
    outcrops::{RockForm, RockPlane, rock_raster},
    physics::{BodyKind, PX, SavedProp},
    simulation::Simulation,
    vegetation::{Root, TreeShape, shrub_raster, spruce_raster, tree_raster_variant},
    world::World,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MapTool {
    Environment,
    Brush,
    Noise,
    Rectangle,
    Sample,
    Select,
    Place,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BrushShape {
    Circle,
    Square,
    Noise,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TerrainLayer {
    GroundAndBackground,
    GroundOnly,
    BackgroundOnly,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Asset {
    Boulder,
    Cliff,
    Tree,
    Spruce,
    Shrub,
    Crate,
    Beam,
    Lamp,
}
impl Asset {
    pub fn label(self) -> &'static str {
        &crate::catalog::initial().preset(self, None).name
    }

    pub fn plant(self) -> bool {
        matches!(self, Self::Tree | Self::Spruce | Self::Shrub)
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectSpec {
    #[serde(default)]
    pub custom_raster: bool,
    #[serde(default)]
    pub glow: crate::glow::Glow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default = "crate::physics::enabled_by_default")]
    pub physics_enabled: bool,
    #[serde(default = "crate::physics::enabled_by_default")]
    pub destructible: bool,
    pub asset: Asset,
    pub width: u32,
    pub height: u32,
    pub seed: u32,
    pub shape: u8,
    pub bare: bool,
    pub moss: bool,
    pub plane: i8,
}
impl Default for ObjectSpec {
    fn default() -> Self {
        let catalog_lease = crate::catalog::get();
        let preset = catalog_lease.preset(Asset::Boulder, None);
        Self {
            custom_raster: false,
            glow: preset.glow,
            preset_id: None,
            physics_enabled: preset.physics_enabled,
            destructible: preset.destructible,
            asset: Asset::Boulder,
            width: preset.size[0],
            height: preset.size[1],
            seed: 137,
            shape: preset.shape,
            bare: preset.bare,
            moss: preset.moss,
            plane: preset.plane,
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct MapMetadata {
    #[serde(default)]
    pub environment: crate::environment_regions::Regions,
    #[serde(default)]
    pub far_plan: crate::far_plan::FarPlan,
    #[serde(default)]
    pub fog: crate::fog::FogSettings,
    pub objects: HashMap<u32, ObjectSpec>,
}
impl ObjectSpec {
    pub fn width_range(&self) -> [f32; 2] {
        crate::catalog::get()
            .preset(self.asset, self.preset_id.as_deref())
            .width_range
    }
    pub fn height_range(&self) -> [f32; 2] {
        crate::catalog::get()
            .preset(self.asset, self.preset_id.as_deref())
            .height_range
    }
    pub fn raster(&self, base: [i32; 2]) -> Option<Raster> {
        let mut r = match self.asset {
            Asset::Boulder | Asset::Cliff => rock_raster(
                base,
                self.width as usize,
                self.height as usize,
                self.seed,
                if self.asset == Asset::Cliff {
                    RockForm::Cliff
                } else {
                    RockForm::Boulder
                },
            ),
            Asset::Tree => tree_raster_variant(
                base[0],
                base[1],
                self.height.clamp(40, 440) as i32,
                self.seed,
                match self.shape {
                    1 => TreeShape::Bent,
                    2 => TreeShape::Forked,
                    3 => TreeShape::Giant,
                    _ => TreeShape::Straight,
                },
                self.bare,
            ),
            Asset::Spruce => spruce_raster(
                base[0],
                base[1],
                self.height.clamp(40, 440) as i32,
                self.seed,
            ),
            Asset::Shrub => shrub_raster(
                base[0],
                base[1],
                self.height.clamp(16, 120) as i32,
                self.seed,
            ),
            _ => return None,
        };
        if self.asset.plant() {
            if self.bare {
                for i in 0..r.cells.len() {
                    if r.cells[i] == 14 {
                        r.cells[i] = 0;
                    } else if r.cells[i] == 15 {
                        r.cells[i] = 8;
                        r.colors[i] = 0x74604a;
                    }
                }
            }
            let width = self.width.clamp(16, 320) as usize;
            let root = (base[0] - r.origin[0]) as f32 / r.width as f32;
            let mut resized = Raster {
                width,
                height: r.height,
                origin: [base[0] - (root * width as f32).round() as i32, r.origin[1]],
                cells: vec![0; width * r.height],
                colors: vec![0; width * r.height],
                trunk: if r.trunk.is_empty() {
                    Vec::new()
                } else {
                    vec![0; width * r.height]
                },
            };
            for y in 0..r.height {
                for x in 0..width {
                    let at = y * width + x;
                    let old = y * r.width + (x * r.width / width).min(r.width - 1);
                    resized.cells[at] = r.cells[old];
                    resized.colors[at] = r.colors.get(old).copied().unwrap_or(0);
                    if !resized.trunk.is_empty() {
                        resized.trunk[at] = r.trunk[old];
                    }
                }
            }
            r = resized;
        } else if !self.moss {
            let original = r.colors.clone();
            let green = |c: u32| {
                ((c >> 8) & 255) > ((c >> 16) & 255) * 11 / 10
                    && ((c >> 8) & 255) > (c & 255) * 13 / 10
            };
            for y in 0..r.height {
                for x in 0..r.width {
                    let i = y * r.width + x;
                    if green(original[i]) {
                        r.colors[i] = (1..=12)
                            .find_map(|d| {
                                let yy = (y + d).min(r.height - 1);
                                let c = original[yy * r.width + x];
                                (c != 0 && !green(c)).then_some(c)
                            })
                            .unwrap_or(0x7d8985);
                    }
                }
            }
        }
        Some(r)
    }
}
pub fn normalized_preview(prop: &crate::physics::Prop) -> Option<Raster> {
    let mut r = prop.raster.clone()?;
    r.origin = prop
        .root
        .map_or([-(r.width as i32) / 2, -(r.height as i32)], |root| {
            [-(root[0] as i32), -(root[1] as i32) - 1]
        });
    Some(r)
}
#[derive(Clone, PartialEq)]
struct Cell {
    mat: u8,
    back: u8,
    anchor: u8,
    color: u32,
    water: f32,
    thermal: [u32; 2],
}
fn cell(s: &Simulation, x: i32, y: i32) -> Option<Cell> {
    let (key, i) = World::location(x, y);
    let c = s.world.chunks.get(&key)?;
    Some(Cell {
        mat: c.cells[i],
        back: c.background[i],
        anchor: c.anchors[i],
        color: s.world.color(x, y),
        water: c.water[i],
        thermal: s
            .world
            .water_thermal
            .get(&key)
            .map_or([0, 0], |v| [v[i], v[crate::terrain::AREA + i]]),
    })
}
#[derive(Clone)]
struct CellEdit {
    x: i32,
    y: i32,
    before: Cell,
    after: Cell,
}
#[derive(Clone)]
struct ObjectState {
    prop: SavedProp,
    root: Option<Root>,
    spec: Option<ObjectSpec>,
    lamp: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntityId {
    Prop(u32),
    Actor(u32),
}
#[derive(Clone)]
struct GroupPropPose {
    id: u32,
    position: [f32; 2],
    angle: f32,
    velocity: [f32; 2],
    omega: f32,
    sleeping: bool,
    root: Option<Root>,
}
#[derive(Clone)]
enum MemberState {
    Prop(Box<GroupPropPose>),
    Actor(Box<crate::kikimora::Enemy>),
}
impl MemberState {
    fn id(&self) -> EntityId {
        match self {
            Self::Prop(p) => EntityId::Prop(p.id),
            Self::Actor(a) => EntityId::Actor(a.id),
        }
    }
    fn pivot(&self) -> [f32; 2] {
        match self {
            Self::Prop(p) => p.root.as_ref().map_or(p.position, |r| [r.x, r.y]),
            Self::Actor(a) => a.position,
        }
    }
}
#[derive(Clone)]
enum Edit {
    Environment(
        Vec<(
            u32,
            crate::environment_regions::Region,
            crate::environment_regions::Region,
        )>,
    ),
    EnvironmentFeather {
        before: u16,
        after: u16,
    },
    Far {
        before: Box<crate::far_plan::FarPlan>,
        after: Box<crate::far_plan::FarPlan>,
    },
    Group {
        before: Vec<MemberState>,
        after: Vec<MemberState>,
    },
    Actor {
        before: Option<Box<crate::kikimora::Enemy>>,
        after: Option<Box<crate::kikimora::Enemy>>,
    },
    Fog {
        before: crate::fog::FogSettings,
        after: crate::fog::FogSettings,
    },
    Cells(Vec<CellEdit>),
    Object {
        before: Option<Box<ObjectState>>,
        after: Option<Box<ObjectState>>,
    },
}
struct HistoryEntry {
    edit: Edit,
    before: u64,
    after: u64,
}
pub struct Editor {
    pub environment_region: crate::environment_regions::Region,
    pub environment_radius: u32,
    pub environment_overlay: bool,
    environment_stroke: HashMap<
        u32,
        (
            crate::environment_regions::Region,
            crate::environment_regions::Region,
        ),
    >,
    pub glow_panel: bool,
    pub glow_dirty: bool,
    pub library_page: usize,
    pub enabled: bool,
    pub paused: bool,
    pub waiting: bool,
    pub tool: MapTool,
    pub material: u8,
    pub radius: u32,
    pub shape: BrushShape,
    pub noise: crate::engine::brush_noise::NoiseBrush,
    noise_weights: HashMap<(i32, i32), f32>,
    pub background: bool,
    pub linked_background: bool,
    pub spec: ObjectSpec,
    pub preview: Option<Raster>,
    pub selected: Option<u32>,
    pub tab: u8,
    pub fog_caves: bool,
    pub grid: bool,
    pub snap: bool,
    pub message: String,
    pub water_edits: Vec<(i32, i32)>,
    pub revision: u64,
    pub object_dirty: bool,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    map_revision: u64,
    next_map_revision: u64,
    saved_map_revision: u64,
    stroke: HashMap<(i32, i32), CellEdit>,
    pub dragging: bool,
    pub stroke_start: Option<[i32; 2]>,
    last: Option<[i32; 2]>,
    moving: Option<Box<ObjectState>>,
    moving_actor: Option<Box<crate::kikimora::Enemy>>,
    pose_dirty: bool,
    group_moving: Vec<MemberState>,
    group_delta: [f32; 2],
    far_before: Option<Box<crate::far_plan::FarPlan>>,
    far_dirty: bool,
}
impl Default for Editor {
    fn default() -> Self {
        let spec = ObjectSpec::default();
        Self {
            environment_region: Default::default(),
            environment_radius: 64,
            environment_overlay: true,
            environment_stroke: HashMap::new(),
            enabled: false,
            paused: true,
            waiting: false,
            tool: MapTool::Brush,
            glow_panel: false,
            glow_dirty: false,
            library_page: 0,
            material: 2,
            radius: 10,
            shape: BrushShape::Circle,
            noise: Default::default(),
            noise_weights: HashMap::new(),
            background: false,
            linked_background: true,
            preview: spec.raster([0, 0]),
            spec,
            selected: None,
            tab: 0,
            fog_caves: false,
            grid: false,
            snap: false,
            message: "Готово к редактированию".into(),
            water_edits: Vec::new(),
            revision: 1,
            object_dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            map_revision: 0,
            next_map_revision: 1,
            saved_map_revision: 0,
            stroke: HashMap::new(),
            dragging: false,
            stroke_start: None,
            last: None,
            moving: None,
            moving_actor: None,
            pose_dirty: false,
            group_moving: Vec::new(),
            group_delta: [0.0; 2],
            far_before: None,
            far_dirty: false,
        }
    }
}
impl Editor {
    pub fn noisy_brush(&self) -> bool {
        self.tool == MapTool::Brush && self.shape == BrushShape::Noise
    }
    pub fn unlit_view(&self) -> bool {
        self.enabled && self.paused
    }
    pub fn terrain_layer(&self) -> TerrainLayer {
        if self.background {
            TerrainLayer::BackgroundOnly
        } else if self.linked_background {
            TerrainLayer::GroundAndBackground
        } else {
            TerrainLayer::GroundOnly
        }
    }
    pub fn set_terrain_layer(&mut self, layer: TerrainLayer) {
        self.background = layer == TerrainLayer::BackgroundOnly;
        self.linked_background = layer == TerrainLayer::GroundAndBackground;
    }
    pub fn stroke_bounds(&self) -> Option<([i32; 2], [i32; 2])> {
        self.dragging.then_some(())?;
        Some((self.stroke_start?, self.last?))
    }
    pub fn place_actor(
        &mut self,
        s: &mut Simulation,
        kind: crate::kikimora::Kind,
        point: [f32; 2],
    ) -> Option<u32> {
        let id = s.enemies.spawn_kind(kind, point)?;
        let entity = s.enemies.entities.iter().find(|e| e.id == id)?.clone();
        self.push(Edit::Actor {
            before: None,
            after: Some(Box::new(entity)),
        });
        Some(id)
    }
    pub fn edit_actor(
        &mut self,
        s: &mut Simulation,
        id: u32,
        next: Option<crate::kikimora::Enemy>,
    ) -> bool {
        let Some(before) = s.enemies.entities.iter().find(|e| e.id == id).cloned() else {
            return false;
        };
        if !s.enemies.edit_entity(id, next.clone(), &mut s.physics) {
            return false;
        }
        self.push(Edit::Actor {
            before: Some(Box::new(before)),
            after: next.map(Box::new),
        });
        true
    }
    /// Live numeric pose: no raster serialization while drawing the inspector.
    /// Rooted vegetation uses its world anchor; other props use their center.
    pub fn object_pose(s: &Simulation, id: u32) -> Option<([f32; 2], f32)> {
        let prop = s.physics.props.iter().find(|p| p.id == id)?;
        let body = s.physics.scene.bodies.get(prop.handle)?;
        let pos = body.translation() * PX;
        let pivot = s
            .forest
            .roots
            .iter()
            .find(|r| r.id == id)
            .map_or([pos.x, pos.y], |r| [r.x, r.y]);
        Some((pivot, body.rotation().angle()))
    }
    fn valid_position(position: [f32; 2]) -> bool {
        position.into_iter().all(f32::is_finite)
            && (0.0..crate::terrain::WIDTH as f32).contains(&position[0])
            && (0.0..crate::terrain::HEIGHT as f32).contains(&position[1])
    }
    /// Mutate only the pose; callers own the single history transaction.
    fn pose_object(
        s: &mut Simulation,
        id: u32,
        pivot: [f32; 2],
        angle: f32,
        basis: Option<&ObjectState>,
    ) -> bool {
        let Some((old_pivot, old_angle)) = Self::object_pose(s, id) else {
            return false;
        };
        let Some(prop) = s.physics.props.iter().find(|p| p.id == id) else {
            return false;
        };
        let current = s.physics.scene.bodies[prop.handle].translation() * PX;
        let (old_pivot, old_angle, pos, base_angle) = if let Some(before) = basis {
            (
                before
                    .root
                    .as_ref()
                    .map_or(before.prop.position, |r| [r.x, r.y]),
                before.prop.angle,
                before.prop.position,
                before.root.as_ref().map_or(0.0, |r| r.base_angle),
            )
        } else {
            (
                old_pivot,
                old_angle,
                [current.x, current.y],
                s.forest
                    .roots
                    .iter()
                    .find(|r| r.id == id)
                    .map_or(0.0, |r| r.base_angle),
            )
        };
        let body = &mut s.physics.scene.bodies[prop.handle];
        let delta = angle - old_angle;
        let offset = [old_pivot[0] - pos[0], old_pivot[1] - pos[1]];
        let (sin, cos) = delta.sin_cos();
        let center = [
            pivot[0] - offset[0] * cos + offset[1] * sin,
            pivot[1] - offset[0] * sin - offset[1] * cos,
        ];
        body.set_translation(
            rapier2d::prelude::Vector::new(center[0] / PX, center[1] / PX),
            true,
        );
        body.set_rotation(rapier2d::prelude::Rotation::new(angle), true);
        if let Some(root) = s.forest.roots.iter_mut().find(|r| r.id == id) {
            root.x = pivot[0];
            root.y = pivot[1];
            root.base_angle = base_angle + delta;
        }
        true
    }
    pub fn set_object_pose(
        &mut self,
        s: &mut Simulation,
        id: u32,
        pivot: [f32; 2],
        angle: f32,
    ) -> bool {
        if !self.paused || self.waiting || !Self::valid_position(pivot) || !angle.is_finite() {
            return false;
        }
        self.end(s);
        let angle =
            (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let Some((old, old_angle)) = Self::object_pose(s, id) else {
            return false;
        };
        if old == pivot && (old_angle - angle).abs() < 0.00001 {
            return true;
        }
        let Some(before) = Self::state(s, id) else {
            return false;
        };
        if !Self::pose_object(s, id, pivot, angle, Some(&before)) {
            return false;
        }
        let after = Self::state(s, id).map(Box::new);
        self.push(Edit::Object {
            before: Some(Box::new(before)),
            after,
        });
        self.message = "Положение объекта применено".into();
        true
    }
    pub fn move_actor_to(&mut self, s: &mut Simulation, id: u32, position: [f32; 2]) -> bool {
        if !self.paused || self.waiting || !Self::valid_position(position) {
            return false;
        }
        self.end(s);
        let Some(mut actor) = s.enemies.entities.iter().find(|e| e.id == id).cloned() else {
            return false;
        };
        if actor.position == position {
            return true;
        }
        actor.home = std::array::from_fn(|i| actor.home[i] + position[i] - actor.position[i]);
        actor.position = position;
        if actor.flight.is_some() {
            actor.flight = Some(crate::raven::Flight::new(position));
        }
        self.edit_actor(s, id, Some(actor))
    }
    /// One history transaction for a whole pointer gesture, never one per frame.
    pub fn begin_actor_move(&mut self, s: &mut Simulation, id: u32, point: [f32; 2]) -> bool {
        if !self.paused || self.waiting || !point.into_iter().all(f32::is_finite) {
            return false;
        }
        self.end(s);
        let Some(before) = s.enemies.entities.iter().find(|e| e.id == id).cloned() else {
            return false;
        };
        // Remove any paused runtime body before editing its persistent pose.
        if !s
            .enemies
            .edit_entity(id, Some(before.clone()), &mut s.physics)
        {
            return false;
        }
        self.moving_actor = Some(Box::new(before));
        self.tool = MapTool::Select;
        self.selected = None;
        self.dragging = true;
        self.stroke_start = Some(point.map(|v| v.floor() as i32));
        self.last = self.stroke_start;
        true
    }
    pub fn duplicate_actor(&mut self, s: &mut Simulation, id: u32) -> Option<u32> {
        if !self.paused || self.waiting {
            return None;
        }
        self.end(s);
        let source = s.enemies.entities.iter().find(|e| e.id == id)?.clone();
        let next = s
            .enemies
            .spawn_kind(source.kind, [source.position[0] + 16.0, source.position[1]])?;
        let actor = s.enemies.entities.iter_mut().find(|e| e.id == next)?;
        actor.health = source.health;
        actor.facing_right = source.facing_right;
        let after = actor.clone();
        self.push(Edit::Actor {
            before: None,
            after: Some(Box::new(after)),
        });
        Some(next)
    }
    pub fn place_raster(
        &mut self,
        s: &mut Simulation,
        raster: Raster,
        physics: bool,
        destructible: bool,
        plane: i8,
    ) -> Option<u32> {
        let size = [raster.width as u32, raster.height as u32];
        let id = s.physics.make_outcrop(
            raster,
            match plane {
                -1 => RockPlane::Background,
                1 => RockPlane::Foreground,
                _ => RockPlane::Actor,
            },
            !physics,
        )?;
        s.physics.configure_behavior(id, physics, destructible);
        s.map_metadata.objects.insert(
            id,
            ObjectSpec {
                custom_raster: true,
                width: size[0],
                height: size[1],
                plane,
                physics_enabled: physics,
                destructible,
                ..Default::default()
            },
        );
        let after = Self::state(s, id).map(Box::new);
        self.push(Edit::Object {
            before: None,
            after,
        });
        self.selected = Some(id);
        Some(id)
    }
    pub fn replace_raster(
        &mut self,
        s: &mut Simulation,
        raster: Raster,
        physics: bool,
        destructible: bool,
        plane: i8,
    ) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let Some(before) = Self::state(s, id) else {
            return false;
        };
        let size = [raster.width as u32, raster.height as u32];
        Self::remove(s, id);
        let next = s.physics.make_outcrop(
            raster,
            match plane {
                -1 => RockPlane::Background,
                1 => RockPlane::Foreground,
                _ => RockPlane::Actor,
            },
            !physics,
        );
        if let Some(next) = next {
            s.physics.configure_behavior(next, physics, destructible);
            s.map_metadata.objects.insert(
                next,
                ObjectSpec {
                    custom_raster: true,
                    width: size[0],
                    height: size[1],
                    plane,
                    physics_enabled: physics,
                    destructible,
                    ..Default::default()
                },
            );
            let after = Self::state(s, next).map(Box::new);
            self.selected = Some(next);
            self.push(Edit::Object {
                before: Some(Box::new(before)),
                after,
            });
            true
        } else {
            Self::restore(s, &before);
            self.selected = Some(id);
            false
        }
    }
    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.stroke.clear();
        self.noise_weights.clear();
        self.environment_stroke.clear();
        self.selected = None;
        self.dragging = false;
        self.pose_dirty = false;
        self.last = None;
        self.stroke_start = None;
        self.moving = None;
        self.moving_actor = None;
        self.group_moving.clear();
        self.group_delta = [0.0; 2];
        self.far_before = None;
        self.far_dirty = false;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn map_revision(&self) -> u64 {
        self.map_revision
    }
    pub fn mark_map_saved(&mut self, revision: u64) {
        self.saved_map_revision = revision;
    }
    pub fn has_unsaved_changes(&self) -> bool {
        self.map_revision != self.saved_map_revision
            || !self.stroke.is_empty()
            || self.pose_dirty
            || self.far_dirty
            || self.environment_stroke.values().any(|(a, b)| a != b)
            || (self.moving.is_some() || self.moving_actor.is_some())
                && self.last != self.stroke_start
    }
    pub fn refresh(&mut self) {
        self.preview = self.spec.raster([0, 0]);
        self.object_dirty = true;
        self.revision += 1;
    }
    pub fn choose_asset(&mut self, asset: Asset) {
        self.choose_preset(crate::catalog::get().preset(asset, None));
    }
    pub fn choose_preset(&mut self, preset: &crate::catalog::ObjectPreset) {
        self.spec = ObjectSpec {
            custom_raster: false,
            glow: preset.glow,
            preset_id: Some(preset.id.clone()),
            asset: preset.generator,
            width: preset.size[0],
            height: preset.size[1],
            seed: self.spec.seed,
            shape: preset.shape,
            bare: preset.bare,
            moss: preset.moss,
            plane: preset.plane,
            physics_enabled: preset.physics_enabled,
            destructible: preset.destructible,
        };
        self.tool = MapTool::Place;
        self.tab = 1;
        self.refresh();
    }
    fn push(&mut self, edit: Edit) {
        self.undo.push(HistoryEntry {
            edit,
            before: self.map_revision,
            after: self.next_map_revision,
        });
        self.map_revision = self.next_map_revision;
        self.next_map_revision += 1;
        while self.undo.len() > 64
            || self.undo.len() > 1
                && self
                    .undo
                    .iter()
                    .map(|e| match &e.edit {
                        Edit::Cells(c) => c.len(),
                        Edit::Environment(c) => c.len(),
                        _ => 0,
                    })
                    .sum::<usize>()
                    > 1_000_000
        {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn write(&mut self, s: &mut Simulation, x: i32, y: i32, value: &Cell) {
        let Some(old) = cell(s, x, y) else {
            return;
        };
        s.world.set_colored(x, y, value.mat, value.color);
        let (key, i) = World::location(x, y);
        if let Some(c) = s.world.chunks.get_mut(&key) {
            if old.back != value.back || old.anchor != value.anchor {
                let tile = (y.rem_euclid(128) / 32 * 4 + x.rem_euclid(128) / 32) as usize;
                c.collision_revision[tile] = c.collision_revision[tile].wrapping_add(1);
            }
            c.background[i] = value.back;
            c.anchors[i] = value.anchor;
            c.water[i] = value.water;
            c.dirty = true;
            c.modified = true;
        }
        if old.thermal != value.thermal {
            let state = s
                .world
                .water_thermal
                .entry(key)
                .or_insert_with(|| vec![0; crate::terrain::AREA * 2]);
            state[i] = value.thermal[0];
            state[crate::terrain::AREA + i] = value.thermal[1];
        }
        if old.water != value.water || old.thermal != value.thermal {
            self.water_edits.push((x, y));
        }
    }
    fn paint_cell(&mut self, s: &mut Simulation, x: i32, y: i32) {
        let erase = self.material == 0;
        let solid = self.material != 0
            && crate::catalog::get().material_profile(self.material).phase
                == crate::engine::material::Phase::Solid;
        let liquid = !erase
            && (self.material == 255
                || crate::catalog::get().material_profile(self.material).phase
                    == crate::engine::material::Phase::Liquid);
        if self.background && !erase && !solid && !liquid {
            return;
        }
        let Some(before) = cell(s, x, y) else {
            return;
        };
        let mut after = before.clone();
        if liquid {
            // Liquids replace foreground contents, never the geological backing.
            let water = crate::catalog::get().is_water(self.material);
            after.mat = if water { 0 } else { self.material };
            after.water = if water { 1.0 } else { 0.0 };
            after.thermal = [
                0,
                if water && self.material != 255 {
                    u32::from(self.material) << 24
                } else {
                    0
                },
            ];
            after.color = 0;
            after.anchor = 0;
        } else if self.background {
            after.back = if erase { 0 } else { self.material };
            after.anchor = if after.back == 0
                || after.mat == 0
                || crate::catalog::get().material_profile(after.mat).phase
                    != crate::engine::material::Phase::Solid
            {
                0
            } else {
                after.mat
            };
        } else {
            after.mat = if erase { 0 } else { self.material };
            after.color = 0;
            if self.linked_background {
                if erase {
                    after.back = 0;
                } else if solid {
                    after.back = self.material;
                }
            }
            after.anchor = if after.back != 0 && !erase && solid {
                after.mat
            } else {
                0
            };
            after.thermal = [0, 0];
            if erase {
                after.water = 0.0;
            }
        }
        self.record_cell(s, x, y, before, after);
    }
    fn record_cell(&mut self, s: &mut Simulation, x: i32, y: i32, before: Cell, after: Cell) {
        if before == after {
            return;
        }
        self.write(s, x, y, &after);
        self.stroke
            .entry((x, y))
            .and_modify(|e| e.after = after.clone())
            .or_insert(CellEdit {
                x,
                y,
                before,
                after,
            });
    }
    fn original_cell(&self, s: &Simulation, p: [i32; 2]) -> Option<Cell> {
        self.stroke
            .get(&(p[0], p[1]))
            .map(|e| e.before.clone())
            .or_else(|| cell(s, p[0], p[1]))
    }
    fn noise_cell(&mut self, s: &mut Simulation, p: [i32; 2], weight: f32) {
        if self
            .noise_weights
            .get(&(p[0], p[1]))
            .is_some_and(|w| *w >= weight)
        {
            return;
        }
        self.noise_weights.insert((p[0], p[1]), weight);
        let delta = self.noise.offset(p, weight);
        let source = [p[0] + delta[0], p[1] + delta[1]];
        let Some(original) = self.original_cell(s, source) else {
            return;
        };
        let Some(before) = cell(s, p[0], p[1]) else {
            return;
        };
        let mut after = before.clone();
        match self.terrain_layer() {
            TerrainLayer::GroundAndBackground => after = original,
            TerrainLayer::GroundOnly => {
                after.mat = original.mat;
                after.color = original.color;
                after.water = original.water;
                after.thermal = original.thermal;
                if after.mat != before.mat {
                    after.anchor = if after.back != 0
                        && after.mat != 0
                        && crate::catalog::get().material_profile(after.mat).phase
                            == crate::engine::material::Phase::Solid
                    {
                        after.mat
                    } else {
                        0
                    };
                }
            }
            TerrainLayer::BackgroundOnly => {
                after.back = original.back;
                if after.back != before.back {
                    after.anchor = if after.back != 0
                        && after.mat != 0
                        && crate::catalog::get().material_profile(after.mat).phase
                            == crate::engine::material::Phase::Solid
                    {
                        after.mat
                    } else {
                        0
                    };
                }
            }
        }
        self.record_cell(s, p[0], p[1], before, after);
    }
    fn dab(&mut self, s: &mut Simulation, point: [i32; 2]) {
        let radius = self.radius as i32;
        for y in point[1] - radius..=point[1] + radius {
            for x in point[0] - radius..=point[0] + radius {
                if self.shape == BrushShape::Square
                    || (x - point[0]).pow(2) + (y - point[1]).pow(2) <= radius * radius
                {
                    if self.tool == MapTool::Brush && !self.noisy_brush() {
                        self.paint_cell(s, x, y);
                        continue;
                    }
                    let weight = crate::engine::brush_noise::NoiseBrush::weight(
                        [x - point[0], y - point[1]],
                        self.radius,
                        self.shape == BrushShape::Square,
                    );
                    match self.tool {
                        MapTool::Noise if weight > 0.0 => self.noise_cell(s, [x, y], weight),
                        MapTool::Noise => {}
                        MapTool::Brush
                            if self.noisy_brush() && !self.noise.paints([x, y], weight) => {}
                        _ => self.paint_cell(s, x, y),
                    }
                }
            }
        }
    }
    fn state(s: &Simulation, id: u32) -> Option<ObjectState> {
        Some(ObjectState {
            lamp: s.scenery.lamps.contains(&id),
            prop: s.physics.saved_prop(id)?,
            root: s.forest.roots.iter().find(|r| r.id == id).cloned(),
            spec: s.map_metadata.objects.get(&id).cloned(),
        })
    }
    fn remove(s: &mut Simulation, id: u32) {
        s.physics.delete_prop(id);
        s.forest.roots.retain(|r| r.id != id);
        s.map_metadata.objects.remove(&id);
        s.scenery.lamps.retain(|x| *x != id);
    }
    fn restore(s: &mut Simulation, state: &ObjectState) -> bool {
        if s.physics.restore_prop(state.prop.clone()).is_err() {
            return false;
        }
        if let Some(root) = &state.root {
            s.forest.roots.push(root.clone());
        }
        if let Some(spec) = &state.spec {
            s.map_metadata.objects.insert(state.prop.id, spec.clone());
        }
        if state.lamp {
            s.scenery.lamps.push(state.prop.id);
        }
        true
    }
    pub fn object_contains(s: &Simulation, p: &crate::physics::Prop, point: [f32; 2]) -> bool {
        point.into_iter().all(f32::is_finite) && s.physics.prop_hit(p, point[0], point[1])
    }
    /// Begin a gesture on an exact picked identity without another hit test or waking scenery.
    pub fn begin_object_move(&mut self, s: &mut Simulation, id: u32, point: [f32; 2]) -> bool {
        if !self.paused || self.waiting || !point.into_iter().all(f32::is_finite) {
            return false;
        }
        self.end(s);
        let Some(before) = Self::state(s, id) else {
            return false;
        };
        self.select_id(s, Some(id));
        self.moving = Some(Box::new(before));
        self.tool = MapTool::Select;
        self.stroke_start = Some(point.map(|v| v.floor() as i32));
        self.last = self.stroke_start;
        self.dragging = true;
        true
    }
    pub fn select(&mut self, s: &Simulation, point: [f32; 2]) {
        self.glow_dirty = false;
        self.selected = s
            .physics
            .props
            .iter()
            .enumerate()
            .filter(|(_, p)| Self::object_contains(s, p, point))
            .max_by_key(|(index, p)| (p.render_layer(), *index))
            .map(|(_, p)| p.id);
        self.select_id(s, self.selected);
    }
    /// Resolve an exact stable identity, without a second hit test at its centre.
    pub fn select_id(&mut self, s: &Simulation, id: Option<u32>) {
        self.glow_dirty = false;
        self.selected = id.filter(|id| s.physics.props.iter().any(|p| p.id == *id));
        if let Some(id) = self.selected {
            if let Some(spec) = s.map_metadata.objects.get(&id) {
                self.spec = spec.clone();
            } else if let Some(p) = s.physics.props.iter().find(|p| p.id == id) {
                let asset = if s.scenery.lamps.contains(&id) {
                    Asset::Lamp
                } else {
                    match p.kind {
                        BodyKind::Tree => {
                            let needle_colors =
                                &crate::game_data::initial().appearance.needle_colors;
                            if p.raster
                                .as_ref()
                                .is_some_and(|r| r.colors.iter().any(|c| needle_colors.contains(c)))
                            {
                                Asset::Spruce
                            } else if p.size[1] < 115.0 {
                                Asset::Shrub
                            } else {
                                Asset::Tree
                            }
                        }
                        BodyKind::Outcrop | BodyKind::Rock | BodyKind::StoneFragment => {
                            Asset::Boulder
                        }
                        BodyKind::Crate => Asset::Crate,
                        BodyKind::Beam => Asset::Beam,
                        _ => Asset::Boulder,
                    }
                };
                self.spec = ObjectSpec {
                    asset,
                    physics_enabled: p.physics_enabled,
                    destructible: p.destructible,
                    width: p.size[0] as u32,
                    height: p.size[1] as u32,
                    seed: 137,
                    plane: if p.passable {
                        if p.foreground { 1 } else { -1 }
                    } else {
                        0
                    },
                    ..Default::default()
                };
            }
            if let Some(p) = s.physics.props.iter().find(|p| p.id == id) {
                self.spec.glow = p.glow;
            }
            if !s.map_metadata.objects.contains_key(&id)
                && self.spec.asset.plant()
                && let Some(p) = s.physics.props.iter().find(|p| p.id == id)
            {
                let source = p
                    .raster
                    .as_ref()
                    .map(|r| r.origin[0] + p.root.map_or(r.width / 2, |root| root[0]) as i32);
                if let Some(site) = s
                    .forest
                    .sites
                    .iter()
                    .find(|site| source.is_some_and(|x| (x - site.x).abs() < 2))
                {
                    self.spec.seed = site.seed;
                    self.spec.height = site.height as u32;
                    self.spec.shape = match crate::vegetation::tree_shape(site.seed, site.height) {
                        TreeShape::Bent => 1,
                        TreeShape::Forked => 2,
                        TreeShape::Giant => 3,
                        _ => 0,
                    };
                }
                self.spec.bare = p
                    .raster
                    .as_ref()
                    .is_some_and(|r| !r.cells.iter().any(|m| matches!(*m, 14 | 15)));
            }
            self.preview = s
                .physics
                .props
                .iter()
                .find(|p| p.id == id)
                .and_then(normalized_preview);
            self.object_dirty = false;
            self.revision += 1;
            self.tab = 1;
            self.message = format!("Выбран объект #{id}");
        }
    }
    /// Read the paused checkpoint only; never stream or mutate the sampled cell.
    pub fn sampled_material(&self, s: &Simulation, point: [f32; 2]) -> Option<u8> {
        if !self.paused || self.waiting || !point.into_iter().all(f32::is_finite) {
            return None;
        }
        let [x, y] = point.map(|v| v.floor() as i32);
        if !(0..crate::terrain::WIDTH).contains(&x) || !(0..crate::terrain::HEIGHT).contains(&y) {
            return None;
        }
        let c = cell(s, x, y)?;
        let id = if self.background {
            c.back
        } else if c.mat != 0 {
            c.mat
        } else if c.water > 0.025 {
            let kind = (c.thermal[1] >> 24) as u8;
            if kind == 0 { 255 } else { kind }
        } else if self.linked_background {
            c.back
        } else {
            0
        };
        (id != 0).then_some(id)
    }
    pub fn begin(&mut self, s: &mut Simulation, point: [f32; 2]) {
        if !self.paused || self.waiting {
            return;
        }
        if matches!(self.tool, MapTool::Environment | MapTool::Noise) || self.noisy_brush() {
            if !Self::valid_position(point) {
                return;
            }
            self.end(s);
        }
        if self.tool == MapTool::Sample {
            self.end(s);
            if let Some(id) = self.sampled_material(s, point) {
                self.material = id;
                self.tool = MapTool::Brush;
                self.message = format!(
                    "Выбран материал: {}",
                    crate::catalog::get().definition(id).name
                );
            } else {
                self.message = "Здесь нет материала в выбранном слое".into();
            }
            return;
        }
        let p = point.map(|v| v.floor() as i32);
        self.stroke_start = Some(p);
        self.last = Some(p);
        self.dragging = true;
        match self.tool {
            MapTool::Select => {
                s.physics.wake_rocks(&mut s.world, point, 2.0, true);
                self.select(s, point);
                self.moving = self
                    .selected
                    .and_then(|id| Self::state(s, id))
                    .map(Box::new);
            }
            MapTool::Place => {
                self.place(s, p);
                self.dragging = false;
            }
            MapTool::Environment => self.paint_environment(s, p),
            MapTool::Rectangle => {}
            _ => self.dab(s, p),
        }
    }
    pub fn begin_far_edit(&mut self, s: &mut Simulation) -> bool {
        if !self.paused || self.waiting {
            return false;
        }
        self.end(s);
        s.map_metadata.far_plan.ensure(&s.world.terrain);
        self.far_before = Some(Box::new(s.map_metadata.far_plan.clone()));
        self.far_dirty = false;
        self.dragging = true;
        true
    }
    pub fn far_changed(&mut self) {
        if self.far_before.is_some() {
            self.far_dirty = true;
        }
    }
    fn capture_group(s: &Simulation, ids: &[EntityId]) -> Option<Vec<MemberState>> {
        ids.iter()
            .map(|id| match *id {
                EntityId::Prop(id) => {
                    let p = s.physics.props.iter().find(|p| p.id == id)?;
                    let b = s.physics.scene.bodies.get(p.handle)?;
                    let center = b.translation() * PX;
                    let velocity = b.linvel();
                    Some(MemberState::Prop(Box::new(GroupPropPose {
                        id,
                        position: [center.x, center.y],
                        angle: b.rotation().angle(),
                        velocity: [velocity.x, velocity.y],
                        omega: b.angvel(),
                        sleeping: b.is_sleeping(),
                        root: s.forest.roots.iter().find(|r| r.id == id).cloned(),
                    })))
                }
                EntityId::Actor(id) => s
                    .enemies
                    .entities
                    .iter()
                    .find(|a| a.id == id)
                    .cloned()
                    .map(|a| MemberState::Actor(Box::new(a))),
            })
            .collect()
    }
    fn group_present(s: &Simulation, members: &[MemberState]) -> bool {
        members.iter().all(|m| match m.id() {
            EntityId::Prop(id) => s
                .physics
                .props
                .iter()
                .find(|p| p.id == id)
                .is_some_and(|p| s.physics.scene.bodies.get(p.handle).is_some()),
            EntityId::Actor(id) => s.enemies.entities.iter().any(|a| a.id == id),
        })
    }
    fn apply_group(s: &mut Simulation, members: &[MemberState]) -> bool {
        for m in members {
            match m {
                MemberState::Prop(p) => {
                    let prop = s.physics.props.iter().find(|q| q.id == p.id).unwrap();
                    let b = &mut s.physics.scene.bodies[prop.handle];
                    b.set_translation(
                        rapier2d::prelude::Vector::new(p.position[0] / PX, p.position[1] / PX),
                        false,
                    );
                    b.set_rotation(rapier2d::prelude::Rotation::new(p.angle), false);
                    b.set_linvel(
                        rapier2d::prelude::Vector::new(p.velocity[0], p.velocity[1]),
                        false,
                    );
                    b.set_angvel(p.omega, false);
                    if p.sleeping {
                        b.sleep();
                    } else {
                        b.wake_up(true);
                    }
                    if let Some(root) = &p.root {
                        if let Some(live) = s.forest.roots.iter_mut().find(|r| r.id == p.id) {
                            *live = root.clone();
                        } else {
                            s.forest.roots.push(root.clone());
                        }
                    } else {
                        s.forest.roots.retain(|r| r.id != p.id);
                    }
                }
                MemberState::Actor(a) => {
                    if !s
                        .enemies
                        .edit_entity(a.id, Some((**a).clone()), &mut s.physics)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
    fn restore_group(s: &mut Simulation, members: &[MemberState]) -> bool {
        if !Self::group_present(s, members)
            || members.iter().any(|m| match m {
                MemberState::Actor(a) => {
                    !a.position.into_iter().chain(a.velocity).all(f32::is_finite)
                        || !a.health.is_finite()
                }
                MemberState::Prop(p) => !p
                    .position
                    .into_iter()
                    .chain(p.velocity)
                    .chain([p.angle, p.omega])
                    .all(f32::is_finite),
            })
        {
            return false;
        }
        let ids: Vec<_> = members.iter().map(MemberState::id).collect();
        let Some(live) = Self::capture_group(s, &ids) else {
            return false;
        };
        if Self::apply_group(s, members) {
            true
        } else {
            Self::apply_group(s, &live);
            false
        }
    }
    pub fn begin_group_move(&mut self, s: &mut Simulation, ids: &[EntityId]) -> bool {
        if !self.paused || self.waiting || ids.len() < 2 || ids.len() > 512 {
            return false;
        }
        let unique: std::collections::HashSet<_> = ids.iter().copied().collect();
        if unique.len() != ids.len() {
            return false;
        }
        self.end(s);
        let Some(members) = Self::capture_group(s, ids) else {
            return false;
        };
        if members.iter().any(|m| !Self::valid_position(m.pivot())) {
            return false;
        }
        // Paused actors must shed transient runtime bodies before their pose changes.
        for m in &members {
            if let MemberState::Actor(a) = m {
                if !s
                    .enemies
                    .edit_entity(a.id, Some((**a).clone()), &mut s.physics)
                {
                    return false;
                }
            }
        }
        self.group_moving = members;
        self.group_delta = [0.0; 2];
        self.tool = MapTool::Select;
        self.dragging = true;
        true
    }
    pub fn preview_group_move(&mut self, s: &mut Simulation, mut delta: [f32; 2]) -> bool {
        if !self.dragging
            || !self.paused
            || self.waiting
            || self.group_moving.is_empty()
            || !delta.into_iter().all(f32::is_finite)
            || !Self::group_present(s, &self.group_moving)
        {
            return false;
        }
        // Clamp one common delta, never individual members: preserve relative positions.
        for axis in 0..2 {
            let limit = if axis == 0 {
                crate::terrain::WIDTH
            } else {
                crate::terrain::HEIGHT
            } as f32;
            let limit = limit.next_down();
            let min = self
                .group_moving
                .iter()
                .map(|m| m.pivot()[axis])
                .fold(f32::INFINITY, f32::min);
            let max = self
                .group_moving
                .iter()
                .map(|m| m.pivot()[axis])
                .fold(f32::NEG_INFINITY, f32::max);
            delta[axis] = delta[axis].clamp(-min, limit - max);
        }
        for m in &self.group_moving {
            let old = m.pivot();
            let position = [old[0] + delta[0], old[1] + delta[1]];
            match m {
                MemberState::Prop(p) => {
                    let prop = s.physics.props.iter().find(|q| q.id == p.id).unwrap();
                    let b = &mut s.physics.scene.bodies[prop.handle];
                    b.set_translation(
                        rapier2d::prelude::Vector::new(
                            (p.position[0] + delta[0]) / PX,
                            (p.position[1] + delta[1]) / PX,
                        ),
                        true,
                    );
                    b.set_rotation(rapier2d::prelude::Rotation::new(p.angle), true);
                    if let Some(before) = &p.root {
                        if let Some(root) = s.forest.roots.iter_mut().find(|r| r.id == p.id) {
                            root.x = before.x + delta[0];
                            root.y = before.y + delta[1];
                            root.base_angle = before.base_angle;
                        }
                    }
                }
                MemberState::Actor(before) => {
                    let a = s
                        .enemies
                        .entities
                        .iter_mut()
                        .find(|a| a.id == before.id)
                        .unwrap();
                    a.position = position;
                    a.home = std::array::from_fn(|i| before.home[i] + delta[i]);
                    if a.kind.bird() {
                        a.flight = Some(crate::raven::Flight::new(position));
                    }
                }
            }
        }
        self.group_delta = delta;
        self.pose_dirty = delta != [0.0; 2];
        true
    }
    /// Preview a whole pose inside an existing gesture, with no history/raster copy.
    pub fn preview_move(&mut self, s: &mut Simulation, pivot: [f32; 2], angle: f32) -> bool {
        if !self.dragging
            || !self.paused
            || self.waiting
            || !Self::valid_position(pivot)
            || !angle.is_finite()
        {
            return false;
        }
        if let Some(before) = &self.moving_actor {
            let Some(actor) = s.enemies.entities.iter_mut().find(|a| a.id == before.id) else {
                return false;
            };
            actor.position = pivot;
            actor.home = std::array::from_fn(|i| before.home[i] + pivot[i] - before.position[i]);
            if actor.kind.bird() {
                actor.flight = Some(crate::raven::Flight::new(pivot));
            }
            self.pose_dirty = pivot != before.position;
            return true;
        }
        let Some(before) = &self.moving else {
            return false;
        };
        let id = before.prop.id;
        let initial = before
            .root
            .as_ref()
            .map_or(before.prop.position, |r| [r.x, r.y]);
        self.pose_dirty = initial != pivot || (before.prop.angle - angle).abs() > 0.00001;
        Self::pose_object(s, id, pivot, angle, Some(before))
    }
    /// Cancel only a live move; it must not consume the previous Undo entry.
    pub fn cancel_move(&mut self, s: &mut Simulation) -> bool {
        if self.dragging && (self.tool == MapTool::Noise || self.noisy_brush()) {
            if self.stroke.values().any(|e| cell(s, e.x, e.y).is_none()) {
                self.message =
                    "Для отмены вернитесь к изменённому участку: часть чанков выгружена".into();
                return false;
            }
            let edits = self.stroke.drain().map(|(_, e)| e).collect::<Vec<_>>();
            for edit in edits {
                self.write(s, edit.x, edit.y, &edit.before);
            }
            self.noise_weights.clear();
            self.dragging = false;
            self.last = None;
            self.stroke_start = None;
            return true;
        }
        if self.dragging && self.tool == MapTool::Environment {
            for (key, (before, _)) in self.environment_stroke.drain() {
                s.map_metadata.environment.set(key, before);
            }
            self.dragging = false;
            self.last = None;
            self.stroke_start = None;
            return true;
        }
        if let Some(before) = self.far_before.take() {
            s.map_metadata.far_plan = *before;
            self.far_dirty = false;
            self.dragging = false;
            self.last = None;
            self.stroke_start = None;
            return true;
        }
        if !self.group_moving.is_empty() {
            if !Self::restore_group(s, &self.group_moving) {
                return false;
            }
            self.group_moving.clear();
            self.group_delta = [0.0; 2];
        } else if let Some(before) = &self.moving {
            if s.physics
                .check_restore(&before.prop, Some(before.prop.id))
                .is_err()
            {
                return false;
            }
            let Some(live) = Self::state(s, before.prop.id) else {
                return false;
            };
            Self::remove(s, before.prop.id);
            if !Self::restore(s, before) {
                Self::restore(s, &live);
                return false;
            }
        } else if let Some(before) = &self.moving_actor {
            if !s
                .enemies
                .edit_entity(before.id, Some((**before).clone()), &mut s.physics)
            {
                return false;
            }
        } else {
            return false;
        }
        self.moving = None;
        self.moving_actor = None;
        self.pose_dirty = false;
        self.dragging = false;
        self.last = None;
        self.stroke_start = None;
        true
    }
    pub fn drag(&mut self, s: &mut Simulation, point: [f32; 2]) {
        if !self.dragging {
            return;
        }
        let p = point.map(|v| v.floor() as i32);
        if self.tool == MapTool::Environment {
            if !Self::valid_position(point) {
                return;
            }
            let from = self.last.unwrap_or(p);
            let distance = ((p[0] - from[0]) as f32).hypot((p[1] - from[1]) as f32);
            let steps = (distance / (self.environment_radius.max(16) as f32 * 0.4))
                .ceil()
                .clamp(1.0, 1024.0) as i32;
            for i in 1..=steps {
                let q = std::array::from_fn(|a| {
                    from[a] + ((p[a] - from[a]) as f32 * i as f32 / steps as f32).round() as i32
                });
                self.paint_environment(s, q);
            }
            self.last = Some(p);
            return;
        }
        if let (Some(before), Some(start)) = (&self.moving_actor, self.stroke_start) {
            let mut delta = [p[0] - start[0], p[1] - start[1]];
            if self.snap {
                delta = delta.map(|v| v.div_euclid(8) * 8);
            }
            if let Some(actor) = s.enemies.entities.iter_mut().find(|e| e.id == before.id) {
                actor.position = std::array::from_fn(|i| before.position[i] + delta[i] as f32);
                actor.home = std::array::from_fn(|i| before.home[i] + delta[i] as f32);
                if actor.kind.bird() {
                    actor.flight = Some(crate::raven::Flight::new(actor.position));
                }
            }
        } else if self.tool == MapTool::Select {
            if let (Some(before), Some(start)) = (&self.moving, self.stroke_start) {
                let mut delta = [p[0] - start[0], p[1] - start[1]];
                if self.snap {
                    delta = delta.map(|v| v.div_euclid(8) * 8);
                }
                if let Some(prop) = s.physics.props.iter().find(|r| r.id == before.prop.id) {
                    let b = &mut s.physics.scene.bodies[prop.handle];
                    b.set_translation(
                        rapier2d::prelude::Vector::new(
                            (before.prop.position[0] + delta[0] as f32) / PX,
                            (before.prop.position[1] + delta[1] as f32) / PX,
                        ),
                        true,
                    );
                }
                if let Some(root) = s.forest.roots.iter_mut().find(|r| r.id == before.prop.id)
                    && let Some(old) = &before.root
                {
                    root.x = old.x + delta[0] as f32;
                    root.y = old.y + delta[1] as f32;
                }
            }
        } else if matches!(self.tool, MapTool::Brush | MapTool::Noise) {
            if !Self::valid_position(point) {
                return;
            }
            let from = self.last.unwrap_or(p);
            let spacing = if self.tool == MapTool::Brush && !self.noisy_brush() {
                1
            } else {
                (self.radius as i32 / 4).max(1)
            };
            let steps =
                ((p[0] - from[0]).abs().max((p[1] - from[1]).abs()) / spacing).clamp(1, 16384);
            for i in 1..=steps {
                self.dab(
                    s,
                    [
                        from[0] + (p[0] - from[0]) * i / steps,
                        from[1] + (p[1] - from[1]) * i / steps,
                    ],
                );
            }
        }
        self.last = Some(p);
    }
    pub fn end(&mut self, s: &mut Simulation) {
        let changes: Vec<_> = self
            .environment_stroke
            .drain()
            .filter(|(_, (a, b))| a != b)
            .map(|(k, (a, b))| (k, a, b))
            .collect();
        if !changes.is_empty() {
            self.push(Edit::Environment(changes));
        }

        if let Some(before) = self.far_before.take() {
            if *before != s.map_metadata.far_plan {
                s.map_metadata.far_plan.revision = s.map_metadata.far_plan.revision.wrapping_add(1);
                let after = Box::new(s.map_metadata.far_plan.clone());
                self.push(Edit::Far { before, after });
            }
            self.far_dirty = false;
        }
        if !self.group_moving.is_empty() {
            let before = std::mem::take(&mut self.group_moving);
            if self.group_delta != [0.0; 2] {
                let ids: Vec<_> = before.iter().map(MemberState::id).collect();
                if let Some(after) = Self::capture_group(s, &ids) {
                    self.push(Edit::Group { before, after });
                } else {
                    Self::restore_group(s, &before);
                }
            }
            self.group_delta = [0.0; 2];
        }
        if let Some(before) = self.moving_actor.take() {
            let after = s
                .enemies
                .entities
                .iter()
                .find(|e| e.id == before.id)
                .cloned();
            if after
                .as_ref()
                .is_some_and(|a| a.position != before.position)
            {
                self.push(Edit::Actor {
                    before: Some(before),
                    after: after.map(Box::new),
                });
            }
        }
        if self.dragging
            && self.tool == MapTool::Rectangle
            && let (Some(a), Some(b)) = (self.stroke_start, self.last)
        {
            let min = [a[0].min(b[0]), a[1].min(b[1])];
            let max = [
                a[0].max(b[0]).min(min[0] + 511),
                a[1].max(b[1]).min(min[1] + 511),
            ];
            for y in min[1]..=max[1] {
                for x in min[0]..=max[0] {
                    self.paint_cell(s, x, y);
                }
            }
        }
        if let Some(before) = self.moving.take() {
            let after = Self::state(s, before.prop.id).map(Box::new);
            if after.as_ref().is_some_and(|after| {
                after.prop.position != before.prop.position
                    || (after.prop.angle - before.prop.angle).abs() > 0.00001
            }) {
                self.push(Edit::Object {
                    before: Some(before),
                    after,
                });
            }
        }
        let edits = self
            .stroke
            .drain()
            .map(|(_, e)| e)
            .filter(|e| e.before != e.after)
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            self.message = format!("Изменено {} клеток", edits.len());
            self.push(Edit::Cells(edits));
        }
        self.noise_weights.clear();
        self.dragging = false;
        self.pose_dirty = false;
        self.last = None;
        self.stroke_start = None;
    }
    fn spawn(&mut self, s: &mut Simulation, base: [i32; 2]) -> Option<u32> {
        let spec = &self.spec;
        let id = if let Some(r) = spec.raster(base) {
            if spec.asset.plant() {
                let local = [
                    (base[0] - r.origin[0]) as f32,
                    (base[1] - r.origin[1]) as f32,
                ];
                let id = s
                    .physics
                    .make_tree(r, base.map(|v| v as f32), spec.plane > 0)?;
                s.forest.planted.insert(base[0]);
                s.forest.roots.push(Root {
                    id,
                    x: base[0] as f32,
                    y: base[1] as f32,
                    local,
                    shake: 0.0,
                    base_angle: 0.0,
                    branch_angles: [0.0; 6],
                    branch_velocity: [0.0; 6],
                });
                id
            } else {
                s.physics.make_outcrop(
                    r,
                    match spec.plane {
                        -1 => RockPlane::Background,
                        1 => RockPlane::Foreground,
                        _ => RockPlane::Actor,
                    },
                    true,
                )?
            }
        } else {
            match spec.asset {
                Asset::Lamp => s.scenery.add_lamp(&mut s.physics, base[0], base[1] - 4)?,
                _ => s.physics.spawn_custom(
                    if spec.asset == Asset::Beam {
                        BodyKind::Beam
                    } else {
                        BodyKind::Crate
                    },
                    base[0] as f32,
                    base[1] as f32 - spec.height as f32 * 0.5,
                    [spec.width as f32, spec.height as f32],
                )?,
            }
        };
        s.physics
            .configure_behavior(id, spec.physics_enabled, spec.destructible);
        s.physics.configure_glow(id, spec.glow);
        s.map_metadata.objects.insert(id, spec.clone());
        Some(id)
    }
    pub fn place(&mut self, s: &mut Simulation, mut point: [i32; 2]) {
        if self.snap {
            point = point.map(|v| v.div_euclid(8) * 8);
        }
        s.physics.compact_rocks(&mut s.world, 8, true);
        if let Some(id) = self.spawn(s, point) {
            self.selected = Some(id);
            let after = Self::state(s, id).map(Box::new);
            self.push(Edit::Object {
                before: None,
                after,
            });
            self.message = format!("{} добавлен", self.spec.asset.label());
        } else {
            self.message = "Не удалось разместить объект".into();
        }
    }
    pub fn apply_glow(&mut self, s: &mut Simulation) {
        let Some(id) = self.selected else {
            return;
        };
        if !self.spec.glow.valid() {
            return;
        }
        let Some(before) = Self::state(s, id) else {
            return;
        };
        if before.prop.glow == Some(self.spec.glow) {
            self.glow_dirty = false;
            return;
        }
        s.physics.configure_glow(id, self.spec.glow);
        if let Some(spec) = s.map_metadata.objects.get_mut(&id) {
            spec.glow = self.spec.glow;
        }
        let after = Self::state(s, id).map(Box::new);
        self.push(Edit::Object {
            before: Some(Box::new(before)),
            after,
        });
        self.glow_dirty = false;
        self.message = "Свечение применено".into();
    }
    pub fn apply_object(&mut self, s: &mut Simulation) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(before) = Self::state(s, id) else {
            return;
        };
        if before.spec.as_ref().is_some_and(|spec| spec.custom_raster) {
            let mut next = before.clone();
            next.prop.physics_enabled = self.spec.physics_enabled;
            next.prop.destructible = self.spec.destructible;
            next.prop.passable = self.spec.plane != 0;
            next.prop.foreground = self.spec.plane > 0;
            next.prop.glow = Some(self.spec.glow);
            let mut spec = self.spec.clone();
            spec.custom_raster = true;
            spec.width = before.prop.size[0] as u32;
            spec.height = before.prop.size[1] as u32;
            next.spec = Some(spec.clone());
            self.spec = spec;
            if s.physics.check_restore(&next.prop, Some(id)).is_err() {
                return;
            }
            Self::remove(s, id);
            if Self::restore(s, &next) {
                s.physics
                    .configure_behavior(id, self.spec.physics_enabled, self.spec.destructible);
                let after = Self::state(s, id).map(Box::new);
                self.push(Edit::Object {
                    before: Some(Box::new(before)),
                    after,
                });
                self.object_dirty = false;
            } else {
                Self::restore(s, &before);
            }
            return;
        }
        let point = before.root.as_ref().map_or(
            [
                before.prop.position[0] as i32,
                (before.prop.position[1] + before.prop.size[1] * 0.5) as i32,
            ],
            |r| [r.x as i32, r.y as i32],
        );
        Self::remove(s, id);
        if let Some(next) = self.spawn(s, point) {
            self.selected = Some(next);
            let pivot = before
                .root
                .as_ref()
                .map_or(before.prop.position, |r| [r.x, r.y]);
            Self::pose_object(s, next, pivot, before.prop.angle, None);
            let after = Self::state(s, next).map(Box::new);
            self.push(Edit::Object {
                before: Some(Box::new(before)),
                after,
            });
            self.object_dirty = false;
            self.message = "Свойства объекта применены".into();
        } else {
            Self::restore(s, &before);
            self.selected = Some(id);
        }
    }
    pub fn duplicate_selected(&mut self, s: &mut Simulation) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(mut copy) = Self::state(s, id) else {
            return;
        };
        let next = s.physics.fresh_prop_id();
        copy.prop.id = next;
        copy.prop.position[0] += 16.0;
        if let Some(root) = &mut copy.root {
            root.id = next;
            root.x += 16.0;
        }
        if Self::restore(s, &copy) {
            self.selected = Some(next);
            self.tool = MapTool::Select;
            self.push(Edit::Object {
                before: None,
                after: Some(Box::new(copy)),
            });
            self.message = "Объект дублирован".into();
        }
    }
    pub fn delete_selected(&mut self, s: &mut Simulation) {
        if let Some(id) = self.selected.take()
            && let Some(before) = Self::state(s, id)
        {
            Self::remove(s, id);
            self.push(Edit::Object {
                before: Some(Box::new(before)),
                after: None,
            });
            self.message = "Объект удалён".into();
        }
    }
    fn paint_environment(&mut self, s: &mut Simulation, p: [i32; 2]) {
        let r = self.environment_radius.clamp(16, 192) as i32;
        for cy in ((p[1] - r).div_euclid(16)).max(0)
            ..=((p[1] + r).div_euclid(16)).min(crate::environment_regions::ROWS as i32 - 1)
        {
            for cx in ((p[0] - r).div_euclid(16)).max(0)
                ..=((p[0] + r).div_euclid(16)).min(crate::environment_regions::COLUMNS as i32 - 1)
            {
                if (cx * 16 + 8 - p[0]).pow(2) + (cy * 16 + 8 - p[1]).pow(2) > r * r {
                    continue;
                }
                let key = cy as u32 * crate::environment_regions::COLUMNS + cx as u32;
                let before = s.map_metadata.environment.get(key);
                let after = self.environment_region;
                if s.map_metadata.environment.set(key, after) {
                    self.environment_stroke
                        .entry(key)
                        .and_modify(|v| v.1 = after)
                        .or_insert((before, after));
                }
            }
        }
    }
    pub fn set_environment_feather(&mut self, s: &mut Simulation, after: u16) {
        if !self.paused || self.waiting {
            return;
        }
        self.end(s);
        let before = s.map_metadata.environment.feather;
        if s.map_metadata.environment.set_feather(after) {
            self.push(Edit::EnvironmentFeather {
                before,
                after: s.map_metadata.environment.feather,
            });
        }
    }
    pub fn set_fog(&mut self, s: &mut Simulation, after: crate::fog::FogSettings) {
        let before = s.map_metadata.fog.clone();
        if before != after {
            s.map_metadata.fog = after.clone();
            self.push(Edit::Fog { before, after });
        }
    }
    fn playback(&mut self, s: &mut Simulation, edit: &Edit, forward: bool) -> bool {
        match edit {
            Edit::Environment(changes) => {
                for &(k, a, b) in changes {
                    s.map_metadata
                        .environment
                        .set(k, if forward { b } else { a });
                }
            }
            Edit::EnvironmentFeather { before, after } => {
                s.map_metadata
                    .environment
                    .set_feather(if forward { *after } else { *before });
            }
            Edit::Far { before, after } => {
                let revision = s.map_metadata.far_plan.revision.wrapping_add(1);
                s.map_metadata.far_plan = (if forward { after } else { before }).as_ref().clone();
                s.map_metadata.far_plan.revision = revision;
            }
            Edit::Group { before, after } => {
                if !Self::restore_group(s, if forward { after } else { before }) {
                    return false;
                }
            }
            Edit::Actor { before, after } => {
                let next = if forward { after } else { before };
                let id = before.as_ref().or(after.as_ref()).unwrap().id;
                if !s
                    .enemies
                    .edit_entity(id, next.as_deref().cloned(), &mut s.physics)
                {
                    return false;
                }
            }
            Edit::Fog { before, after } => {
                s.map_metadata.fog = if forward { after } else { before }.clone();
            }
            Edit::Cells(edits) => {
                if edits.iter().any(|e| cell(s, e.x, e.y).is_none()) {
                    return false;
                }
                for e in edits {
                    self.write(s, e.x, e.y, if forward { &e.after } else { &e.before });
                }
            }
            Edit::Object { before, after } => {
                let old = if forward { before } else { after };
                let next = if forward { after } else { before };
                if let Some(next) = next
                    && s.physics
                        .check_restore(&next.prop, old.as_ref().map(|p| p.prop.id))
                        .is_err()
                {
                    return false;
                }
                if let Some(old) = old {
                    Self::remove(s, old.prop.id);
                }
                if let Some(next) = next {
                    if !Self::restore(s, next) {
                        s.physics.delete_prop(next.prop.id);
                        if let Some(old) = old {
                            Self::restore(s, old);
                        }
                        return false;
                    }
                    self.selected = Some(next.prop.id);
                } else {
                    self.selected = None;
                }
            }
        }
        true
    }
    pub fn undo(&mut self, s: &mut Simulation) {
        self.end(s);
        if let Some(entry) = self.undo.pop() {
            if !self.playback(s, &entry.edit, false) {
                self.undo.push(entry);
                self.message = "Отмена не выполнена: не удалось восстановить данные".into();
                return;
            }
            self.map_revision = entry.before;
            self.redo.push(entry);
            self.message = "Действие отменено".into();
        }
    }
    pub fn redo(&mut self, s: &mut Simulation) {
        self.end(s);
        if let Some(entry) = self.redo.pop() {
            if !self.playback(s, &entry.edit, true) {
                self.redo.push(entry);
                self.message = "Возврат не выполнен: не удалось восстановить данные".into();
                return;
            }
            self.map_revision = entry.after;
            self.undo.push(entry);
            self.message = "Действие возвращено".into();
        }
    }
}
