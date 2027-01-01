//! Hierarchical tree bones, angular springs and a continuous skin displacement grid.
use crate::{fracture::Raster, physics::PX};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
const PITCH: f32 = 4.0;
const NONE: usize = usize::MAX;
#[derive(Clone, Serialize, Deserialize)]
pub struct Bone {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub parent: usize,
    pub radius: f32,
    #[serde(default)]
    pub mass: f32,
    pub angle: f32,
    pub velocity: f32,
}
#[derive(Clone, Default)]
struct Skin {
    ids: [usize; 2],
    weight: f32,
}
#[derive(Clone, Default)]
struct ExternalLoads {
    active: bool,
    previous: Vec<[f32; 2]>,
    loads: Vec<crate::engine::joint_loads::JointLoad>,
    torque: Vec<f32>,
    force: Vec<[f32; 2]>,
    last_tick: Option<u64>,
    flow_revision: u64,
    field_revision: u64,
    owner: u32,
    flow_active: bool,
    field_active: bool,
    pose_revision: u64,
    body_pose: [f32; 3],
    zero_velocity: bool,
    queries: u64,
    field_queries: u64,
    rebuilds: u64,
}
#[derive(Clone)]
pub struct RestCollider {
    pub handle: ColliderHandle,
    pub centre: [f32; 2],
    pub angle: f32,
    pub bone: usize,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Skeleton {
    #[serde(skip)]
    external: ExternalLoads,
    #[serde(skip)]
    load_mass: Vec<f32>,
    #[serde(skip)]
    load_resistance: Vec<f32>,
    #[serde(skip)]
    magnetic_mass: Vec<f32>,
    #[serde(skip)]
    magnetic_pixels: usize,
    #[serde(skip)]
    pose_revision: u64,
    #[serde(skip)]
    torque_scratch: Vec<f32>,
    #[serde(skip)]
    touching_scratch: Vec<bool>,
    pub bones: Vec<Bone>,
    #[serde(skip)]
    pub grid: Vec<[f32; 2]>,
    #[serde(skip)]
    skin: Vec<Skin>,
    #[serde(skip)]
    pub dims: [usize; 2],
    #[serde(skip)]
    size: [f32; 2],
    #[serde(skip)]
    pub colliders: Vec<RestCollider>,
    #[serde(default)]
    pub shed_cooldown: u16,
    #[serde(default)]
    load_filter: Vec<[f32; 2]>,
    #[serde(skip)]
    quiet_ticks: u16,
    #[serde(skip)]
    contact_signature: u64,
    #[serde(skip)]
    extent: f32,
    /// Contact compression is saved separately from the angular rest pose.
    #[serde(default)]
    pub fallen: bool,
    #[serde(default)]
    folds: Vec<f32>,
    #[serde(default)]
    fold_axis: [f32; 2],
    #[serde(skip)]
    base_grid: Vec<[f32; 2]>,
    #[serde(skip)]
    rigid_nodes: Vec<bool>,
    #[serde(skip)]
    fold_stamp: Option<u64>,
    #[serde(skip)]
    fold_settled: bool,
}
fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn rotate(p: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}
fn distance(q: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = sub(b, a);
    let v = sub(q, a);
    let t = ((v[0] * d[0] + v[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(0.001)).clamp(0.0, 1.0);
    (v[0] - d[0] * t).hypot(v[1] - d[1] * t)
}
impl Skeleton {
    pub fn from_raster(r: &Raster, root: Option<[usize; 2]>) -> Option<Self> {
        let (w, h) = (r.width, r.height);
        if w < 3 || h < 3 || r.count() < 16 {
            return None;
        }
        let mut mask: Vec<u8> = r
            .cells
            .iter()
            .map(|m| u8::from(matches!(m, 8 | 15)))
            .collect();
        if mask.iter().filter(|m| **m != 0).count() < 16 {
            return None;
        }
        // Zhang–Suen thinning retains the actual branch network of old saved trees too.
        for _ in 0..16 {
            let mut changed = false;
            for phase in 0..2 {
                let mut clear = Vec::new();
                for y in 1..h - 1 {
                    for x in 1..w - 1 {
                        let i = y * w + x;
                        if mask[i] == 0 {
                            continue;
                        }
                        let p = [
                            mask[i - w],
                            mask[i - w + 1],
                            mask[i + 1],
                            mask[i + w + 1],
                            mask[i + w],
                            mask[i + w - 1],
                            mask[i - 1],
                            mask[i - w - 1],
                        ];
                        let n = p.iter().sum::<u8>();
                        let turns = (0..8).filter(|&j| p[j] == 0 && p[(j + 1) % 8] != 0).count();
                        let safe = if phase == 0 {
                            p[0] * p[2] * p[4] == 0 && p[2] * p[4] * p[6] == 0
                        } else {
                            p[0] * p[2] * p[6] == 0 && p[0] * p[4] * p[6] == 0
                        };
                        if (2..=6).contains(&n) && turns == 1 && safe {
                            clear.push(i);
                        }
                    }
                }
                changed |= !clear.is_empty();
                for i in clear {
                    mask[i] = 0;
                }
            }
            if !changed {
                break;
            }
        }
        let root = root.unwrap_or([w / 2, h - 1]);
        let start = (0..mask.len())
            .filter(|&i| mask[i] != 0)
            .min_by_key(|&i| (i % w).abs_diff(root[0]).pow(2) + (i / w).abs_diff(root[1]).pow(2))?;
        let point = |i: usize| {
            [
                (i % w) as f32 + 0.5 - w as f32 * 0.5,
                (i / w) as f32 + 0.5 - h as f32 * 0.5,
            ]
        };
        let mut parent = vec![NONE; mask.len()];
        let mut order = Vec::new();
        let mut queue = VecDeque::from([start]);
        parent[start] = start;
        while let Some(i) = queue.pop_front() {
            order.push(i);
            for (dx, dy) in [
                (0, -1),
                (1, 0),
                (0, 1),
                (-1, 0),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ] {
                let (x, y) = ((i % w) as i32 + dx, (i / w) as i32 + dy);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let j = y as usize * w + x as usize;
                if mask[j] != 0 && parent[j] == NONE {
                    parent[j] = i;
                    queue.push_back(j);
                }
            }
        }
        let mut children = vec![0usize; mask.len()];
        for &i in &order[1..] {
            children[parent[i]] += 1;
        }
        let mut anchors = vec![start; mask.len()];
        let mut owners = vec![0usize; mask.len()];
        let a = point(start);
        let mut bones = vec![Bone {
            a,
            b: [a[0], a[1] - 0.5],
            parent: NONE,
            radius: 4.0,
            mass: 0.0,
            angle: 0.0,
            velocity: 0.0,
        }];
        for &i in &order[1..] {
            let pa = parent[i];
            let anchor = anchors[pa];
            let a = point(anchor);
            let b = point(i);
            if bones.len() < 240 && ((a[0] - b[0]).hypot(a[1] - b[1]) >= 9.0 || children[i] != 1) {
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                let mut radius = 0.7_f32;
                for d in 1..=5 {
                    if [(d, 0), (-d, 0), (0, d), (0, -d)].iter().all(|&(dx, dy)| {
                        matches!(r.at(mid[0] + dx as f32, mid[1] + dy as f32), 8 | 15)
                    }) {
                        radius = d as f32 + 0.5;
                    } else {
                        break;
                    }
                }
                let id = bones.len();
                bones.push(Bone {
                    a,
                    b,
                    parent: owners[pa],
                    radius,
                    mass: 0.0,
                    angle: 0.0,
                    velocity: 0.0,
                });
                owners[i] = id;
                anchors[i] = i;
            } else {
                owners[i] = owners[pa];
                anchors[i] = anchor;
            }
        }
        let mut s = Self {
            bones,
            ..Default::default()
        };
        s.bind(r);
        Some(s)
    }
    pub fn nearest(&self, q: [f32; 2]) -> usize {
        self.bones
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| distance(q, a.a, a.b).total_cmp(&distance(q, b.a, b.b)))
            .map_or(0, |(i, _)| i)
    }
    pub fn bind(&mut self, r: &Raster) {
        self.external = Default::default();
        self.load_mass = vec![0.0; self.bones.len()];
        self.load_resistance = vec![0.0; self.bones.len()];
        self.magnetic_mass = vec![0.0; self.bones.len()];
        self.magnetic_pixels = 0;
        self.size = [r.width as f32, r.height as f32];
        self.dims = [r.width.div_ceil(4) + 1, r.height.div_ceil(4) + 1];
        self.skin.clear();
        self.rigid_nodes.clear();
        for y in 0..self.dims[1] {
            for x in 0..self.dims[0] {
                let q = [
                    x as f32 * PITCH - self.size[0] * 0.5,
                    y as f32 * PITCH - self.size[1] * 0.5,
                ];
                self.rigid_nodes
                    .push([-0.5, 0.0, 0.5].into_iter().any(|dx| {
                        [-0.5, 0.0, 0.5]
                            .into_iter()
                            .any(|dy| r.actor_solid_at(q[0] + dx, q[1] + dy))
                    }));
                let mut best = [(f32::MAX, 0); 2];
                for (i, b) in self
                    .bones
                    .iter()
                    .enumerate()
                    .skip(usize::from(self.bones.len() > 1))
                {
                    let d = distance(q, b.a, b.b).max(0.5);
                    if d < best[0].0 {
                        best[1] = best[0];
                        best[0] = (d, i);
                    } else if d < best[1].0 {
                        best[1] = (d, i);
                    }
                }
                let a = 1.0 / best[0].0.powi(3);
                let b = 1.0 / best[1].0.powi(3);
                self.skin.push(Skin {
                    ids: [best[0].1, best[1].1],
                    weight: a / (a + b),
                });
            }
        }
        for b in &mut self.bones {
            b.mass = 0.0;
        }
        let catalog_lease = crate::catalog::get();
        for (i, &mat) in r.cells.iter().enumerate() {
            let mass = match mat {
                8 | 15 => catalog_lease.material(mat).density / 256.0,
                14 => 0.001,
                _ => continue,
            };
            let skin = &self.skin[(i / r.width / 4) * self.dims[0] + (i % r.width / 4)];
            self.bones[skin.ids[0]].mass += mass * skin.weight;
            self.bones[skin.ids[1]].mass += mass * (1.0 - skin.weight);
            let profile = catalog_lease.material_profile(mat);
            let drag = profile.flow_response.linear_drag;
            self.magnetic_pixels += usize::from(profile.field_response.magnetic > 0.0);
            for (bone, weight) in [(skin.ids[0], skin.weight), (skin.ids[1], 1.0 - skin.weight)] {
                self.load_mass[bone] += mass * weight;
                self.load_resistance[bone] += mass * weight * drag;
                self.magnetic_mass[bone] += mass * weight * profile.field_response.magnetic;
            }
        }
        if self.folds.len() != self.skin.len()
            || !self.fold_axis.iter().all(|v| v.is_finite())
            || self.fold_axis[0].hypot(self.fold_axis[1]) > 1.01
            || self
                .folds
                .iter()
                .any(|v| !v.is_finite() || *v < 0.0 || *v > self.size[0].hypot(self.size[1]) * 2.0)
        {
            self.folds = vec![0.0; self.skin.len()];
            self.fold_axis = [0.0; 2];
        }
        self.pose();
    }
    fn transforms(&self, scale: f32) -> Vec<([f32; 2], f32)> {
        let mut transforms: Vec<([f32; 2], f32)> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let (a, angle) = if b.parent == NONE {
                (b.a, 0.0)
            } else {
                let p = &self.bones[b.parent];
                let (pa, theta) = transforms[b.parent];
                (add(pa, rotate(sub(b.a, p.a), theta)), theta)
            };
            transforms.push((a, angle + b.angle * scale));
        }
        transforms
    }
    pub fn pose(&mut self) {
        self.pose_revision = self.pose_revision.wrapping_add(1);
        self.fold_stamp = None;
        self.fold_settled = false;
        let t = self.transforms(1.0);
        self.grid.clear();
        for (i, skin) in self.skin.iter().enumerate() {
            let q = [
                (i % self.dims[0]) as f32 * PITCH - self.size[0] * 0.5,
                (i / self.dims[0]) as f32 * PITCH - self.size[1] * 0.5,
            ];
            let p = skin
                .ids
                .map(|id| sub(add(t[id].0, rotate(sub(q, self.bones[id].a), t[id].1)), q));
            self.grid.push([
                p[0][0] * skin.weight + p[1][0] * (1.0 - skin.weight),
                p[0][1] * skin.weight + p[1][1] * (1.0 - skin.weight),
            ]);
        }
        // Bound local strain for inverse rasterisation, without an absolute
        // displacement limit. Distant descendants can follow a parent freely.
        for _ in 0..3 {
            for i in 0..self.grid.len() {
                for j in [
                    if i % self.dims[0] > 0 { i - 1 } else { i },
                    if i >= self.dims[0] {
                        i - self.dims[0]
                    } else {
                        i
                    },
                ] {
                    for axis in 0..2 {
                        self.grid[i][axis] = self.grid[i][axis]
                            .clamp(self.grid[j][axis] - 1.15, self.grid[j][axis] + 1.15);
                    }
                }
            }
            for i in (0..self.grid.len()).rev() {
                for j in [
                    if (i + 1) % self.dims[0] != 0 && i + 1 < self.grid.len() {
                        i + 1
                    } else {
                        i
                    },
                    if i + self.dims[0] < self.grid.len() {
                        i + self.dims[0]
                    } else {
                        i
                    },
                ] {
                    for axis in 0..2 {
                        self.grid[i][axis] = self.grid[i][axis]
                            .clamp(self.grid[j][axis] - 1.15, self.grid[j][axis] + 1.15);
                    }
                }
            }
        }
        if let Some(root) = self.bones.first() {
            let anchor = self.offset(root.a);
            for p in &mut self.grid {
                p[0] -= anchor[0];
                p[1] -= anchor[1];
            }
        }
        self.base_grid.clone_from(&self.grid);
        if self.fallen {
            for (i, p) in self.grid.iter_mut().enumerate() {
                p[0] -= self.fold_axis[0] * self.folds.get(i).copied().unwrap_or(0.0);
                p[1] -= self.fold_axis[1] * self.folds.get(i).copied().unwrap_or(0.0);
            }
        }
        self.extent = self
            .grid
            .iter()
            .map(|p| p[0].hypot(p[1]))
            .fold(0.0, f32::max);
    }
    pub fn displacement_extent(&self) -> f32 {
        self.extent
    }
    fn sample_grid(&self, grid: &[[f32; 2]], q: [f32; 2]) -> ([f32; 2], [f32; 2], [f32; 2]) {
        if grid.is_empty() {
            return ([0.0; 2], [0.0; 2], [0.0; 2]);
        }
        let raw = [
            (q[0] + self.size[0] * 0.5) / PITCH,
            (q[1] + self.size[1] * 0.5) / PITCH,
        ];
        let uv = [
            raw[0].clamp(0.0, (self.dims[0] - 1) as f32),
            raw[1].clamp(0.0, (self.dims[1] - 1) as f32),
        ];
        let ix = (uv[0].floor() as usize).min(self.dims[0] - 2);
        let iy = (uv[1].floor() as usize).min(self.dims[1] - 2);
        let (x, y) = (uv[0] - ix as f32, uv[1] - iy as f32);
        let i = iy * self.dims[0] + ix;
        let [a, b, c, d] = [
            grid[i],
            grid[i + 1],
            grid[i + self.dims[0]],
            grid[i + self.dims[0] + 1],
        ];
        let offset = std::array::from_fn(|k| {
            (a[k] * (1.0 - x) + b[k] * x) * (1.0 - y) + (c[k] * (1.0 - x) + d[k] * x) * y
        });
        let dx = std::array::from_fn(|k| {
            if raw[0] >= 0.0 && raw[0] <= (self.dims[0] - 1) as f32 {
                ((b[k] - a[k]) * (1.0 - y) + (d[k] - c[k]) * y) / PITCH
            } else {
                0.0
            }
        });
        let dy = std::array::from_fn(|k| {
            if raw[1] >= 0.0 && raw[1] <= (self.dims[1] - 1) as f32 {
                ((c[k] - a[k]) * (1.0 - x) + (d[k] - b[k]) * x) / PITCH
            } else {
                0.0
            }
        });
        (offset, dx, dy)
    }
    fn sample(&self, q: [f32; 2]) -> ([f32; 2], [f32; 2], [f32; 2]) {
        self.sample_grid(&self.grid, q)
    }
    pub fn offset(&self, q: [f32; 2]) -> [f32; 2] {
        self.sample(q).0
    }
    pub fn bend(&self, q: [f32; 2]) -> [f32; 2] {
        add(q, self.offset(q))
    }
    pub fn unbend(&self, q: [f32; 2]) -> [f32; 2] {
        let mut rest = q;
        for _ in 0..if self.fallen { 24 } else { 5 } {
            let (o, dx, dy) = self.sample(rest);
            let e = sub(add(rest, o), q);
            if e[0].abs().max(e[1].abs()) < 0.0001 {
                break;
            }
            let (a, b, c, d) = (1.0 + dx[0], dy[0], dx[1], 1.0 + dy[1]);
            let det = (a * d - b * c).max(if self.fallen { 0.01 } else { 0.05 });
            rest[0] -= (d * e[0] - b * e[1]) / det;
            rest[1] -= (a * e[1] - c * e[0]) / det;
        }
        rest
    }
    /// Deforming colliders have no independent solver DOFs. Once their contact
    /// island rests, hold its loaded shape so collider edits cannot re-energize it.
    /// Any new contact, impact or wind immediately re-enables the springs.
    pub fn rest_contacts(&mut self, quiet: bool, signature: u64) -> bool {
        if !quiet || self.contact_signature != signature {
            self.quiet_ticks = 0;
        } else {
            self.quiet_ticks = self.quiet_ticks.saturating_add(1);
        }
        self.contact_signature = signature;
        if self.quiet_ticks >= 30 {
            for b in &mut self.bones {
                b.velocity = 0.0;
            }
            true
        } else {
            false
        }
    }
    /// Cached material coupling; leaf edits never require rebinding the entire skin.
    pub fn material_changed(&mut self, width: usize, index: usize, from: u8, to: u8) {
        let mass = |mat| match mat {
            8 | 15 => 18.0 / 256.0,
            14 => 0.001,
            _ => 0.0,
        };
        let old_mass = mass(from);
        let new_mass = mass(to);
        let catalog_lease = crate::catalog::get();
        let old_profile = catalog_lease.material_profile(from);
        let catalog_lease = crate::catalog::get();
        let new_profile = catalog_lease.material_profile(to);
        let delta_mass = new_mass - old_mass;
        let delta_drag = new_mass * new_profile.flow_response.linear_drag
            - old_mass * old_profile.flow_response.linear_drag;
        let delta_magnetic = new_mass * new_profile.field_response.magnetic
            - old_mass * old_profile.field_response.magnetic;
        let Some(skin) = self
            .skin
            .get((index / width / 4) * self.dims[0] + (index % width / 4))
        else {
            return;
        };
        self.magnetic_pixels =
            self.magnetic_pixels.saturating_sub(usize::from(
                old_mass > 0.0 && old_profile.field_response.magnetic > 0.0,
            )) + usize::from(new_mass > 0.0 && new_profile.field_response.magnetic > 0.0);
        for (bone, weight) in [(skin.ids[0], skin.weight), (skin.ids[1], 1.0 - skin.weight)] {
            self.load_mass[bone] = (self.load_mass[bone] + delta_mass * weight).max(0.0);
            self.load_resistance[bone] =
                (self.load_resistance[bone] + delta_drag * weight).max(0.0);
            self.magnetic_mass[bone] =
                (self.magnetic_mass[bone] + delta_magnetic * weight).max(0.0);
        }
        self.external.last_tick = None;
    }
    pub fn flow_active(&self) -> bool {
        self.external.flow_active
    }
    pub fn external_active(&self) -> bool {
        self.external.active
    }
    pub fn field_active(&self) -> bool {
        self.external.field_active
    }
    pub fn field_queries(&self) -> u64 {
        self.external.field_queries
    }
    pub fn load_rebuilds(&self) -> u64 {
        self.external.rebuilds
    }
    pub fn flow_queries(&self) -> u64 {
        self.external.queries
    }
    pub fn prepare_flow(
        &mut self,
        flows: &crate::engine::flows::Flows,
        pose: Pose,
        owner: u32,
        tick: u64,
    ) {
        self.prepare_forces(
            crate::engine::fields::ForceSources {
                fields: &Default::default(),
                flows,
            },
            pose,
            owner,
            tick,
        );
    }
    /// Bounded material loads share one hierarchy reduction and one pose cache.
    pub fn prepare_forces(
        &mut self,
        sources: crate::engine::fields::ForceSources<'_>,
        pose: Pose,
        owner: u32,
        tick: u64,
    ) {
        let flows = sources.flows;
        let fields = sources.fields;
        let centre = pose.translation * PX;
        let radius = self.size[0].hypot(self.size[1]) * 0.5 + self.extent;
        let flow_active =
            !flows.is_empty() && flows.intersects_circle([centre.x, centre.y], radius, Some(owner));
        // The maximum valid material response is a conservative channel reject;
        // exact per-bone response is resolved below, without scanning the raster.
        let field_active = fields.intersects_circle(
            [centre.x, centre.y],
            radius,
            crate::engine::material::FieldResponse {
                magnetic: if self.magnetic_pixels > 0 { 16.0 } else { 0.0 },
            },
            Some(owner),
        );
        self.external.flow_active = flow_active;
        self.external.field_active = field_active;
        if !flow_active && !field_active {
            self.external.active = false;
            self.external.last_tick = None;
            return;
        }
        let body_pose = [centre.x, centre.y, pose.rotation.angle()];
        if self.external.active
            && self.external.zero_velocity
            && self.external.flow_revision == flows.revision()
            && self.external.field_revision == fields.revision()
            && self.external.owner == owner
            && self.external.pose_revision == self.pose_revision
            && self.external.body_pose == body_pose
            && self.external.last_tick == tick.checked_sub(1)
        {
            self.external.last_tick = Some(tick);
            return;
        }
        let count = self.bones.len();
        self.external.loads.resize(count, Default::default());
        self.external.torque.resize(count, 0.0);
        self.external.force.resize(count, [0.0; 2]);
        self.external.previous.resize(count, [0.0; 2]);
        let consecutive = self.external.active && self.external.last_tick == tick.checked_sub(1);
        self.external.zero_velocity = true;
        let inverse = pose.rotation.inverse();
        for i in 0..count {
            let b = &self.bones[i];
            let point = self.bend(b.b);
            let anchor = self.bend(b.a);
            let world = pose.transform_point(Vector::from(point) / PX) * PX;
            let world = [world.x, world.y];
            let v = if consecutive {
                std::array::from_fn(|a| (world[a] - self.external.previous[i][a]) * 60.0)
            } else {
                [0.0; 2]
            };
            self.external.zero_velocity &= v == [0.0; 2];
            self.external.previous[i] = world;
            let mass = self.load_mass.get(i).copied().unwrap_or(0.0);
            let resistance = self.load_resistance.get(i).copied().unwrap_or(0.0);
            let mut force = Vector::ZERO;
            if i > 0 && mass > 0.0 && resistance > 0.0 && flow_active {
                let sample = flows.sample(world, Some(owner));
                self.external.queries = self.external.queries.wrapping_add(1);
                let length = (b.b[0] - b.a[0]).hypot(b.b[1] - b.a[1]).max(1.0);
                let geometry = 0.5 * (length.recip() + (2.0 * b.radius).max(1.0).recip());
                let delta = sample.delta_velocity(v, resistance * geometry / (mass * 60.0));
                // Convert physical load into the legacy angular-spring units,
                // using the same scale as the existing gravity adapter.
                force = inverse * Vector::from(delta) * (mass * 60.0 * 0.001875);
            }
            if i > 0 && mass > 0.0 && field_active {
                let response = crate::engine::material::FieldResponse {
                    magnetic: (self.magnetic_mass[i] / mass).clamp(0.0, 16.0),
                };
                if fields.may_affect(response) {
                    let a = fields.acceleration(world, response, Some(owner));
                    self.external.field_queries = self.external.field_queries.wrapping_add(1);
                    force += inverse * Vector::from(a) * (mass * 0.001875);
                }
            }
            self.external.loads[i] = crate::engine::joint_loads::JointLoad {
                parent: b.parent,
                anchor,
                point,
                force: [force.x, force.y],
            };
        }
        crate::engine::joint_loads::reduce(
            &self.external.loads,
            &mut self.external.torque,
            &mut self.external.force,
        );
        self.external.rebuilds = self.external.rebuilds.wrapping_add(1);
        self.external.active = true;
        self.external.flow_revision = flows.revision();
        self.external.field_revision = fields.revision();
        self.external.owner = owner;
        self.external.pose_revision = self.pose_revision;
        self.external.body_pose = body_pose;
        self.external.last_tick = Some(tick);
    }
    pub fn step(&mut self, wind: [f32; 2], gravity: [f32; 2], loads: &[[f32; 2]], shake: f32) {
        self.torque_scratch.resize(self.bones.len(), 0.0);
        self.torque_scratch.fill(0.0);
        self.load_filter.resize(self.bones.len(), [0.0; 2]);
        // Contact impulses fluctuate as the solver switches individual wood pixels.
        // Treat them as a sustained load, not a new kick every frame.
        for (i, filtered) in self.load_filter.iter_mut().enumerate() {
            for axis in 0..2 {
                let goal = loads.get(i).map_or(0.0, |f| f[axis]);
                filtered[axis] += (goal - filtered[axis]) * 0.16;
                if goal == 0.0 && filtered[axis].abs() < 0.0001 {
                    filtered[axis] = 0.0;
                }
            }
        }
        self.touching_scratch.resize(self.bones.len(), false);
        self.touching_scratch.fill(false);
        // Each external force propagates through all of its parent joints.
        for (i, b) in self.bones.iter().enumerate().skip(1) {
            let length = (b.b[0] - b.a[0]).hypot(b.b[1] - b.a[1]);
            let force = [
                wind[0] * length * 0.00003
                    + self.load_filter[i][0]
                    + gravity[0] * b.mass * 0.001875,
                wind[1] * length * 0.00003
                    + self.load_filter[i][1]
                    + gravity[1] * b.mass * 0.001875,
            ];
            let mut id = i;
            while id != NONE && id != 0 {
                let lever = sub(b.b, self.bones[id].a);
                self.torque_scratch[id] += (lever[0] * force[1] - lever[1] * force[0]) * 0.016;
                self.touching_scratch[id] |=
                    self.load_filter[i][0].hypot(self.load_filter[i][1]) > 0.01;
                id = self.bones[id].parent;
            }
        }
        if self.external.active {
            for (t, f) in self.torque_scratch.iter_mut().zip(&self.external.torque) {
                *t += f * 0.016;
            }
        }
        let mut changed = false;
        for (i, b) in self.bones.iter_mut().enumerate().skip(1) {
            let before = b.angle;
            let stiffness = 65.0 + b.radius.powi(3) * 45.0;
            let force = self.torque_scratch[i].clamp(-45.0, 45.0)
                + shake * ((i as f32 * 1.73).sin()) * 200.0;
            let damping = 2.0 * stiffness.sqrt() * if self.touching_scratch[i] { 2.0 } else { 0.8 };
            // Implicit damped spring: the previous explicit kick/pose feedback
            // could add energy whenever two deforming collider sets touched.
            let dt = 1.0 / 240.0;
            for _ in 0..4 {
                b.velocity = (b.velocity + dt * (force - stiffness * b.angle))
                    / (1.0 + damping * dt + stiffness * dt * dt);
                let angle = b.angle + b.velocity * dt;
                b.angle = angle.clamp(-0.16, 0.16);
                if angle != b.angle {
                    b.velocity = 0.0;
                }
                if b.velocity.abs() < 0.00002 && (force - stiffness * b.angle).abs() < 0.002 {
                    b.angle = (force / stiffness).clamp(-0.16, 0.16);
                    b.velocity = 0.0;
                }
            }
            changed |= b.angle != before;
        }
        self.shed_cooldown = self.shed_cooldown.saturating_sub(1);
        if changed {
            self.pose();
        }
    }
    pub fn update_colliders(&self, scene: &mut PhysicsWorld) {
        for c in &self.colliders {
            let bend = |q| {
                if self.fallen {
                    add(q, self.sample_grid(&self.base_grid, q).0)
                } else {
                    self.bend(q)
                }
            };
            let posed = bend(c.centre);
            let next = bend([c.centre[0] + 1.0, c.centre[1]]);
            let rotation = (next[1] - posed[1]).atan2(next[0] - posed[0]);
            let collider = &mut scene.colliders[c.handle];
            let current = collider.position_wrt_parent().unwrap();
            let target = Vector::from(posed) / PX;
            // Avoid marking a resting collider as moved and waking its contacts.
            if (current.translation - target).length() * PX > 0.01
                || (current.rotation.angle() - c.angle - rotation).abs() > 0.0005
            {
                collider.set_position_wrt_parent(Pose::new(target, c.angle + rotation));
            }
        }
    }
    pub fn make_fallen(&mut self) {
        self.fallen = true;
        // The curved rest shape is already in the raster. Remove only the
        // standing spring strain, so the solid backbone and skin share a pose.
        for b in &mut self.bones {
            b.angle = 0.0;
            b.velocity = 0.0;
        }
        self.pose();
    }
    /// One-way soft contact: the trunk carries the body, while the canopy
    /// compresses upwards into a thin layer. The scalar field has a bounded
    /// directional gradient, retaining an invertible, nearest-texel skin.
    pub fn fold_against(
        &mut self,
        scene: &PhysicsWorld,
        handle: RigidBodyHandle,
        player: RigidBodyHandle,
        stamp: u64,
    ) {
        if self.fold_settled && self.fold_stamp == Some(stamp) {
            return;
        }
        let hash = |values: &[f32]| {
            values
                .iter()
                .fold(0u64, |h, v| h.rotate_left(11) ^ v.to_bits() as u64)
        };
        let before = hash(&self.folds);
        let axis = self.fold_axis;
        self.fallen = true;
        for b in &mut self.bones {
            b.velocity = 0.0;
        }
        let body = &scene.bodies[handle];
        let pose = body.position();
        let trunk_top = body
            .colliders()
            .iter()
            .filter_map(|h| {
                let c = &scene.colliders[*h];
                (c.user_data == 0).then(|| {
                    c.shape()
                        .compute_aabb(&(pose * c.position_wrt_parent().unwrap()))
                        .mins
                        .y
                        * PX
                })
            })
            .fold(body.translation().y * PX, f32::min);
        let down = pose.rotation.inverse() * Vector::Y;
        self.fold_axis = [down.x, down.y];
        self.folds.resize(self.grid.len(), 0.0);
        let predicate = |_: ColliderHandle, collider: &Collider| collider.parent() != Some(player);
        let filter = QueryFilter::default()
            .exclude_sensors()
            .exclude_rigid_body(handle)
            .predicate(&predicate);
        let query = scene.query_pipeline_with_filter(filter);
        for (i, fold) in self.folds.iter_mut().enumerate() {
            let q = [
                (i % self.dims[0]) as f32 * PITCH - self.size[0] * 0.5 + self.base_grid[i][0],
                (i / self.dims[0]) as f32 * PITCH - self.size[1] * 0.5 + self.base_grid[i][1],
            ];
            let point = pose.transform_point(Vector::from(q) / PX) * PX;
            // Start at trunk height, avoiding unrelated cave ceilings overhead.
            let start = trunk_top.min(point.y - 2.0);
            let ray = Ray::new(Vector::new(point.x, start) / PX, Vector::Y);
            let goal = if self.rigid_nodes[i] {
                0.0
            } else {
                query
                    .cast_ray(&ray, (point.y + 2.0 - start) / PX, true)
                    .map_or(0.0, |(_, toi)| (point.y - start - toi * PX + 2.0).max(0.0))
            };
            *fold = if (goal - *fold).abs() < 1.0 / 1024.0 {
                goal
            } else {
                *fold + (goal - *fold) * 0.3
            };
            if *fold < 0.001 || self.rigid_nodes[i] {
                *fold = 0.0;
            }
        }
        // |grad(fold) dot down| <= .98: no zero-area cells or crossed texels.
        let limit = PITCH * 0.98 / (down.x.abs() + down.y.abs()).max(1.0);
        for _ in 0..4 {
            for i in 0..self.folds.len() {
                if i % self.dims[0] > 0 {
                    self.folds[i] = self.folds[i].min(self.folds[i - 1] + limit);
                }
                if i >= self.dims[0] {
                    self.folds[i] = self.folds[i].min(self.folds[i - self.dims[0]] + limit);
                }
            }
            for i in (0..self.folds.len()).rev() {
                if (i + 1) % self.dims[0] != 0 {
                    self.folds[i] = self.folds[i].min(self.folds[i + 1] + limit);
                }
                if i + self.dims[0] < self.folds.len() {
                    self.folds[i] = self.folds[i].min(self.folds[i + self.dims[0]] + limit);
                }
            }
        }
        let changed = before != hash(&self.folds) || axis != self.fold_axis;
        if changed {
            self.pose();
        }
        self.fold_stamp = Some(stamp);
        self.fold_settled = !changed;
    }
    pub fn attach_colliders(&mut self, scene: &PhysicsWorld, body: RigidBodyHandle) {
        self.colliders = scene.bodies[body]
            .colliders()
            .iter()
            .map(|&handle| {
                let p = scene.colliders[handle].position_wrt_parent().unwrap();
                let centre = [p.translation.x * PX, p.translation.y * PX];
                RestCollider {
                    handle,
                    centre,
                    angle: p.rotation.angle(),
                    bone: self.nearest(centre),
                }
            })
            .collect();
    }
}
