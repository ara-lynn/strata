use crate::{
    fracture::{Raster, Voxel},
    noise::Noise,
    physics::{BodyKind, PX, Physics},
    weapons::Spark,
    world::World,
};
use rapier2d::prelude::*;
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy)]
pub struct TreeSite {
    pub x: i32,
    pub height: i32,
    pub foreground: bool,
    pub seed: u32,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Root {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub local: [f32; 2],
    pub shake: f32,
    #[serde(default)]
    pub base_angle: f32,
    #[serde(default)]
    pub branch_angles: [f32; 6],
    #[serde(default)]
    pub branch_velocity: [f32; 6],
}
pub struct Forest {
    pub sites: Vec<TreeSite>,
    pub planted: HashSet<i32>,
    pub roots: Vec<Root>,
    prefetch: crate::tree_prefetch::TreePrefetch,
    prefetch_enabled: bool,
    prefetch_candidates: Vec<TreeSite>,
}
impl Forest {
    pub fn new(seed: u32) -> Self {
        let n = Noise(seed ^ 0x943);
        let mut sites = Vec::new();
        let mut x = 35 + (n.hash(0, 3) % 35) as i32;
        let mut i = 0;
        while x < 16349 {
            let hash = n.hash(i, 61);
            let cluster = n.sample(x as f64 * 0.0024, 11.0);
            let h = Noise(seed ^ 0x41ee).hash(x, 83);
            let height = if h.is_multiple_of(7) {
                360 + (h >> 8) % 71
            } else if h % 4 == 2 {
                240 + (h >> 8) % 81
            } else {
                145 + (h >> 8) % 51
            };
            sites.push(TreeSite {
                x,
                height: height as i32,
                foreground: (hash >> 12).is_multiple_of(4),
                seed: seed.wrapping_add(x as u32 * 101),
            });
            let mut gap = 38 + hash % 73;
            if cluster > 0.2 {
                gap = 38 + hash % 35
            } else if cluster < -0.2 {
                gap = 100 + hash % 90
            }
            if hash.is_multiple_of(13) {
                gap += 90;
            }
            x += gap as i32;
            i += 1;
        }
        let mut shrub_x = 77;
        while shrub_x < 16340 {
            let h = n.hash(shrub_x, 301);
            if sites.iter().all(|s| (s.x - shrub_x).abs() > 23) {
                sites.push(TreeSite {
                    x: shrub_x,
                    height: 22 + (h % 17) as i32,
                    foreground: h.is_multiple_of(3),
                    seed: seed.wrapping_add(shrub_x as u32 * 79),
                });
            }
            shrub_x += 75 + (h % 116) as i32;
        }
        sites.sort_by_key(|s| s.x);
        Self {
            sites,
            planted: HashSet::new(),
            roots: Vec::new(),
            prefetch: Default::default(),
            prefetch_enabled: true,
            prefetch_candidates: Vec::new(),
        }
    }
    pub fn set_prefetch_enabled(&mut self, enabled: bool) {
        self.prefetch_enabled = enabled;
        if !enabled {
            self.prefetch = Default::default();
        }
    }
    pub fn prefetch_stats(&self) -> [u64; 2] {
        [self.prefetch.hits, self.prefetch.misses]
    }
    fn prefetch_trees(&mut self, world: &World, camera: [f32; 2]) {
        self.prefetch.maintain(camera, &self.planted);
        if !self.prefetch.has_capacity() {
            return;
        }
        self.prefetch_candidates.clear();
        self.prefetch_candidates.extend(
            self.sites
                .iter()
                .filter(|site| {
                    !self.planted.contains(&site.x)
                        && (site.x - crate::terrain::WIDTH / 2).abs() >= 80
                        && site.x as f32 >= camera[0] - 240.0
                        && site.x as f32 <= camera[0] + 1050.0
                })
                .copied(),
        );
        self.prefetch_candidates.sort_unstable_by_key(|s| {
            let x = s.x as f32;
            (
                (if x < camera[0] {
                    camera[0] - x
                } else {
                    (x - camera[0] - 400.0).max(0.0)
                }) as i32,
                s.x,
            )
        });
        for site in &self.prefetch_candidates {
            if world.terrain.hydrology.surface_line(site.x).is_some() {
                continue;
            }
            let floor = world.terrain.surface(site.x);
            if (floor as f32) < camera[1] - 40.0
                || (floor - site.height - 40) as f32 > camera[1] + 340.0
                || !world.terrain.forest_at(site.x)
            {
                continue;
            }
            self.prefetch.request(crate::tree_prefetch::TreeKey {
                x: site.x,
                floor,
                height: site.height,
                seed: site.seed,
            });
            if !self.prefetch.has_capacity() {
                break;
            }
        }
    }
    pub fn populate(&mut self, world: &World, physics: &mut Physics, camera: [f32; 2]) {
        if self.prefetch_enabled && physics.props.len() < crate::physics::MAX_BODIES {
            self.prefetch_trees(world, camera);
        }
        let mut made = 0;
        for site in &self.sites {
            if (site.x - crate::terrain::WIDTH / 2).abs() < 80 {
                self.planted.insert(site.x);
                continue;
            }
            if physics.props.len() >= crate::physics::MAX_BODIES {
                break;
            }
            if made >= 1
                || self.planted.contains(&site.x)
                || (site.x as f32) < camera[0] - 90.0
                || site.x as f32 > camera[0] + 490.0
            {
                continue;
            }
            if world.terrain.hydrology.surface_line(site.x).is_some() {
                self.planted.insert(site.x);
                continue;
            }
            let floor = world.terrain.surface(site.x);
            if (floor as f32) < camera[1] - 40.0
                || (floor - site.height - 40) as f32 > camera[1] + 340.0
            {
                continue;
            }
            if !world
                .get(site.x, floor)
                .is_some_and(|m| matches!(m, 1 | 10 | 12))
            {
                continue;
            }
            if !world.terrain.forest_at(site.x) {
                self.planted.insert(site.x);
                continue;
            }
            let key = crate::tree_prefetch::TreeKey {
                x: site.x,
                floor,
                height: site.height,
                seed: site.seed,
            };
            let prepared = self
                .prefetch
                .take(key)
                .unwrap_or_else(|| crate::tree_prefetch::PreparedTree::build(key));
            let local = [
                site.x as f32 - prepared.raster.origin[0] as f32,
                floor as f32 - prepared.raster.origin[1] as f32,
            ];
            if let Some(id) =
                physics.make_prepared_tree(prepared, [site.x as f32, floor as f32], site.foreground)
            {
                self.planted.insert(site.x);
                self.roots.push(Root {
                    id,
                    x: site.x as f32,
                    y: floor as f32,
                    local,
                    shake: 0.0,
                    base_angle: 0.0,
                    branch_angles: [0.0; 6],
                    branch_velocity: [0.0; 6],
                });
                made += 1;
            }
        }
    }
    pub fn update(
        &mut self,
        world: &World,
        physics: &mut Physics,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        sparks: &mut Vec<Spark>,
    ) {
        self.populate(world, physics, camera);
        let time = tick as f32 / 60.0;
        let prop_indices: std::collections::HashMap<_, _> = physics
            .props
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i))
            .collect();
        for root in &mut self.roots {
            if prop_indices
                .get(&root.id)
                .is_some_and(|&i| !physics.props[i].physics_enabled)
            {
                continue;
            }
            // An uprooted tree must not retain its last hit as a permanent force.
            root.shake *= 0.92;
            if !physics.tree_supported(world, root.id) {
                physics.uproot(root.id);
                continue;
            }

            let Some(&index) = prop_indices.get(&root.id) else {
                continue;
            };
            let p = &mut physics.props[index];
            if !p.passable || p.kind != BodyKind::Tree {
                continue;
            }
            if root.x < camera[0] - 120.0 || root.x > camera[0] + 520.0 {
                continue;
            }
            for i in 0..6 {
                let phase = root.id as f32 * 1.37 + i as f32 * 2.17;
                let force = wind * 0.006 * (time * 1.8 + phase).sin()
                    + root.shake * (time * 23.0 + phase).sin() * 90.0;
                for _ in 0..2 {
                    root.branch_velocity[i] += (force
                        - (48.0 + i as f32 * 7.0) * root.branch_angles[i]
                        - 7.0 * root.branch_velocity[i])
                        / 120.0;
                    root.branch_angles[i] = (root.branch_angles[i]
                        + root.branch_velocity[i] / 120.0)
                        .clamp(-0.14, 0.14);
                }
            }
            let anchor = p.root.map_or(0.0, |r| r[0] as f32 - p.size[0] * 0.5);
            p.flex = [
                root.branch_angles[0],
                root.branch_angles[1],
                root.branch_angles[2],
                anchor,
                root.branch_angles[3],
                root.branch_angles[4],
                root.branch_angles[5],
                1.0,
            ];
            if p.skeleton.is_some() {
                p.flex = [0.0; 8];
            }
            let angle = root.base_angle
                + if p.skeleton.is_some() {
                    0.0
                } else {
                    (time * 1.2 + root.x * 0.03).sin() * wind * 0.00015
                        + (time * 19.0).sin() * root.shake
                };
            let delta = Vector::new(
                root.local[0] - p.size[0] * 0.5,
                root.local[1] - p.size[1] * 0.5,
            );
            let rotated = Vector::new(
                delta.x * angle.cos() - delta.y * angle.sin(),
                delta.x * angle.sin() + delta.y * angle.cos(),
            );
            let b = &mut physics.scene.bodies[p.handle];
            b.set_rotation(Rotation::new(angle), false);
            b.set_translation(
                Vector::new((root.x - rotated.x) / PX, (root.y - rotated.y) / PX),
                false,
            );
            if wind.abs() > 4.0
                && tick.is_multiple_of(50)
                && (root.id as u64 + tick / 50).is_multiple_of(3)
                && let Some(r) = &p.raster
            {
                let start = (tick as usize * 71 + root.id as usize * 19) % r.cells.len();
                if let Some((i, _)) = r
                    .cells
                    .iter()
                    .enumerate()
                    .cycle()
                    .skip(start)
                    .take(r.cells.len())
                    .find(|(_, m)| **m == 14)
                {
                    let local = Vector::new(
                        (i % r.width) as f32 + 0.5 - r.width as f32 * 0.5,
                        (i / r.width) as f32 + 0.5 - r.height as f32 * 0.5,
                    ) / PX;
                    let point = b.position().transform_point(local) * PX;
                    sparks.push(Spark {
                        water_id: 0,
                        x: point.x,
                        y: point.y,
                        vx: wind,
                        vy: -3.0,
                        life: 1.6,
                        kind: 14,
                    });
                }
            }
        }
        let shakes: Vec<_> = self.roots.iter().map(|r| (r.id, r.shake)).collect();
        physics.step_skeletons(camera, tick, wind, &shakes);
    }
    /// Brush only nearby leaf pixels, including tall and fallen crowns. Wood never
    /// acquires a player collider; contact is an elastic visual canopy displacement.
    pub fn interact(
        &mut self,
        physics: &mut Physics,
        player: Option<&crate::simulation::Player>,
        camera: [f32; 2],
        tick: u64,
    ) {
        self.interact_with_air(physics, player, camera, tick, &Default::default(), 0.0);
    }
    pub fn interact_with_air(
        &mut self,
        physics: &mut Physics,
        player: Option<&crate::simulation::Player>,
        camera: [f32; 2],
        tick: u64,
        air: &crate::engine::air_wake::Wind,
        response: f32,
    ) {
        let mut shed = Vec::new();
        for p in &mut physics.props {
            if !p.physics_enabled {
                continue;
            }
            let Some(r) = &p.raster else { continue };
            if !matches!(
                p.kind,
                BodyKind::Tree | BodyKind::TerrainChunk | BodyKind::WoodFragment
            ) {
                continue;
            }
            let body = &physics.scene.bodies[p.handle];
            let centre = body.translation() * PX;
            let reach = p.size[0].hypot(p.size[1]) * 0.5 + 30.0;
            if centre.x + reach < camera[0]
                || centre.x - reach > camera[0] + 400.0
                || centre.y + reach < camera[1]
                || centre.y - reach > camera[1] + 300.0
            {
                // Expire offscreen contact rather than freezing a bent canopy.
                p.foliage = [0.0; 8];
                continue;
            }
            let mut contact = None;
            if let Some(player) = player
                && (centre.x - player.x).abs() < reach
                && (centre.y - player.y - 9.5).abs() < reach
            {
                let mut sum = [0.0; 2];
                let mut hits = 0;
                for dy in [1.0, 5.0, 9.5, 14.0, 18.0] {
                    for dx in [-4.0, 0.0, 4.0] {
                        let q = body.position().inverse_transform_point(Vector::new(
                            (player.x + dx) / PX,
                            (player.y + dy) / PX,
                        )) * PX;
                        let q = p.unbend([q.x, q.y]);
                        if crate::branches::foliage_material(r, q, p.foliage) == 14
                            || r.at(q[0], q[1]) == 15
                        {
                            sum[0] += q[0];
                            sum[1] += q[1];
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    contact = Some(([sum[0] / hits as f32, sum[1] / hits as f32], player));
                }
            }
            let mut target = [0.0; 2];
            if let Some((q, player)) = contact {
                if p.foliage[2] == 0.0 {
                    p.foliage[0] = q[0];
                    p.foliage[1] = q[1];
                } else {
                    // A fast move/teleport must not drag a dent across the whole tree.
                    let d = (q[0] - p.foliage[0]).hypot(q[1] - p.foliage[1]);
                    if d > 30.0 {
                        p.foliage[4..].fill(0.0);
                    }
                    let follow = if d > 30.0 { 1.0 } else { 0.35 };
                    p.foliage[0] += (q[0] - p.foliage[0]) * follow;
                    p.foliage[1] += (q[1] - p.foliage[1]) * follow;
                }
                p.foliage[2] = 26.0;
                let direction = if player.vx.abs() > 3.0 {
                    player.vx.signum()
                } else if p.foliage[4].abs() > 0.1 {
                    p.foliage[4].signum()
                } else {
                    (q[0] - p.flex[3]).signum()
                };
                let world_push = Vector::new(
                    direction * (3.0 + player.vx.abs() * 0.055).min(7.0),
                    (2.0 + player.vy.max(0.0) * 0.02).min(4.0),
                );
                let local_push = body.rotation().inverse() * world_push;
                target = [local_push.x, local_push.y];
                if player.vx.hypot(player.vy) > 55.0 && tick.is_multiple_of(24) {
                    shed.push((p.id, player.x, player.y + 9.5));
                }
                if let Some(root) = self.roots.iter_mut().find(|root| root.id == p.id) {
                    // A small impulse travels to the woody branch springs too.
                    root.shake = (root.shake + player.vx.abs() * 0.000015).min(0.018);
                }
            }
            let mut air_contact = false;
            if !air.is_empty() && response > 0.0 {
                // Bounded probes of the leaf skin; never scan the whole raster.
                let mut best = 0.0;
                let mut selected = None;
                for fy in [0.15, 0.35, 0.55, 0.75] {
                    for fx in [0.2, 0.5, 0.8] {
                        let q = [(fx - 0.5) * p.size[0], (fy - 0.5) * p.size[1]];
                        if r.at(q[0], q[1]) != 14 {
                            continue;
                        }
                        let world = body
                            .position()
                            .transform_point(Vector::new(q[0] / PX, q[1] / PX))
                            * PX;
                        let f = air.sample([world.x, world.y]);
                        let speed = f.velocity[0].hypot(f.velocity[1]) * f.coverage;
                        if speed > best {
                            best = speed;
                            selected = Some((q, world, f));
                        }
                    }
                }
                if let Some((q, world, f)) = selected
                    && best > 1.0
                {
                    air_contact = true;
                    if contact.is_none() {
                        p.foliage[0] = q[0];
                        p.foliage[1] = q[1];
                        p.foliage[2] = 32.0;
                    }
                    let local = body.rotation().inverse()
                        * Vector::new(f.velocity[0], f.velocity[1])
                        * (f.coverage * response);
                    target[0] = (target[0] + local.x).clamp(-7.0, 7.0);
                    target[1] = (target[1] + local.y).clamp(-5.0, 5.0);
                    if tick.is_multiple_of(18) && best > 35.0 {
                        shed.push((p.id, world.x, world.y));
                    }
                    if let Some(root) = self.roots.iter_mut().find(|root| root.id == p.id) {
                        root.shake = (root.shake + best * 0.00002).min(0.018);
                    }
                }
            }
            for _ in 0..2 {
                for (axis, &goal) in target.iter().enumerate() {
                    p.foliage[6 + axis] +=
                        ((goal - p.foliage[4 + axis]) * 115.0 - p.foliage[6 + axis] * 15.0) / 120.0;
                    p.foliage[4 + axis] += p.foliage[6 + axis] / 120.0;
                }
            }
            if contact.is_none() && !air_contact && p.foliage[4..].iter().all(|v| v.abs() < 0.005) {
                p.foliage = [0.0; 8];
            }
        }
        for (id, x, y) in shed {
            physics.shed_leaves(id, x, y, 4.0);
        }
    }
    pub fn shake(&mut self, id: u32, power: f32) {
        if let Some(root) = self.roots.iter_mut().find(|r| r.id == id) {
            root.shake = (root.shake + power).min(0.12);
        }
    }
}
pub fn shrub_raster(cx: i32, floor: i32, height: i32, seed: u32) -> Raster {
    let n = Noise(seed);
    let mut pixels = HashMap::new();
    for k in 0..5 {
        let side = k as f32 - 2.0;
        let end = [
            cx as f32 + side * 6.0,
            (floor - height + (n.hash(k, 7) % 8) as i32) as f32,
        ];
        stroke(
            &mut pixels,
            [cx as f32, floor as f32 - 1.0],
            end,
            1.7,
            0.5,
            floor,
        );
        let rx = 9.0 + (n.hash(k, 3) % 8) as f32;
        for y in end[1] as i32 - 10..end[1] as i32 + 10 {
            for x in (end[0] - rx - 2.0) as i32..(end[0] + rx + 2.0) as i32 {
                if ((x as f32 - end[0]) / rx).powi(2) + ((y as f32 - end[1]) / 9.0).powi(2)
                    < 0.88 + n.sample(x as f64 * 0.2, y as f64 * 0.2) as f32 * 0.15
                    && y < floor
                {
                    let m = if pixels.get(&(x, y)).is_some_and(|m| matches!(*m, 8 | 15)) {
                        15
                    } else {
                        14
                    };
                    pixels.insert((x, y), m);
                }
            }
        }
    }
    let v = pixels
        .into_iter()
        .map(|((x, y), mat)| Voxel { x, y, mat })
        .collect::<Vec<_>>();
    let mut r = Raster::from_full_voxels(&v).unwrap();
    crate::tree_art::paint_existing(&mut r, seed);
    r
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeShape {
    Straight,
    Bent,
    Forked,
    Giant,
}
pub fn tree_shape(seed: u32, height: i32) -> TreeShape {
    if height >= 350 {
        return TreeShape::Giant;
    }
    match Noise(seed).hash(901, 37) % 10 {
        4..=6 => TreeShape::Bent,
        7..=9 => TreeShape::Forked,
        _ => TreeShape::Straight,
    }
}
pub use crate::conifer::spruce_raster;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeSpecies {
    Deciduous,
    Spruce,
}
pub fn tree_species(seed: u32) -> TreeSpecies {
    if Noise(seed).hash(701, 89).is_multiple_of(5) {
        TreeSpecies::Spruce
    } else {
        TreeSpecies::Deciduous
    }
}
pub fn tree_raster(cx: i32, floor: i32, height: i32, seed: u32) -> Raster {
    if tree_species(seed) == TreeSpecies::Spruce {
        return spruce_raster(cx, floor, height, seed);
    }
    let shape = tree_shape(seed, height);
    let bare = shape != TreeShape::Giant && Noise(seed).hash(913, 41) % 9 == 8;
    tree_raster_variant(cx, floor, height, seed, shape, bare)
}
pub fn tree_raster_variant(
    cx: i32,
    floor: i32,
    height: i32,
    seed: u32,
    shape: TreeShape,
    leafless: bool,
) -> Raster {
    let n = Noise(seed);
    let mut pixels = HashMap::<(i32, i32), u8>::new();
    let mut segments = Vec::new();
    let base = [cx as f32, (floor - 1) as f32];
    let top = (floor - height) as f32;
    // Smooth a displaced lightning path, keeping its original endpoints and
    // broad bends. The same path supplies bark direction and branch attachment.
    let curve = |a: [f32; 2], b: [f32; 2], salt: i32| {
        let mut path = crate::branches::lightning(n, a, b, salt);
        for _ in 0..2 {
            let mut next = vec![path[0]];
            for pair in path.windows(2) {
                next.push([
                    pair[0][0] * 0.75 + pair[1][0] * 0.25,
                    pair[0][1] * 0.75 + pair[1][1] * 0.25,
                ]);
                next.push([
                    pair[0][0] * 0.25 + pair[1][0] * 0.75,
                    pair[0][1] * 0.25 + pair[1][1] * 0.75,
                ]);
            }
            next.push(*path.last().unwrap());
            path = next;
        }
        path
    };
    let spines = match shape {
        TreeShape::Bent => {
            let lean = if n.hash(5, 401).is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            vec![curve(
                base,
                [cx as f32 + lean * (18.0 + height as f32 * 0.08), top],
                771,
            )]
        }
        TreeShape::Forked => {
            let fork = [
                cx as f32 + (n.hash(5, 403) % 9) as f32 - 4.0,
                floor as f32 - height as f32 * 0.42,
            ];
            let mut paths = vec![
                curve(base, fork, 773),
                curve(
                    fork,
                    [cx as f32 - 23.0 - height as f32 * 0.035, top + 9.0],
                    775,
                ),
                curve(fork, [cx as f32 + 24.0 + height as f32 * 0.04, top], 777),
            ];
            for (i, path) in paths.iter_mut().enumerate().skip(1) {
                for q in path.iter_mut() {
                    let t = ((fork[1] - q[1]) / (fork[1] - top)).clamp(0.0, 1.0);
                    // Each leader keeps its own side after the shared fork.
                    // Independent lightning jitter must not merge the trunks again.
                    let limit = fork[0] + if i == 1 { -22.0 * t } else { 22.0 * t };
                    q[0] = if i == 1 {
                        q[0].min(limit)
                    } else {
                        q[0].max(limit)
                    };
                }
            }
            paths
        }
        _ => vec![
            (0..=height)
                .step_by(4)
                .map(|d| {
                    [
                        cx as f32 + n.fbm(d as f64 * 0.026, 4.0, 2) as f32 * 3.0,
                        (floor - 1 - d) as f32,
                    ]
                })
                .chain(std::iter::once([cx as f32, top]))
                .collect(),
        ],
    };
    let trunk_at = |y: i32, k: i32| {
        let choices = spines
            .iter()
            .filter(|path| {
                y as f32 <= path[0][1] + 1.0 && y as f32 >= path.last().unwrap()[1] - 1.0
            })
            .collect::<Vec<_>>();
        let path = choices
            .get(k as usize % choices.len().max(1))
            .copied()
            .unwrap_or(&spines[0]);
        let pair = path
            .windows(2)
            .find(|p| y as f32 <= p[0][1] && y as f32 >= p[1][1])
            .unwrap_or(&path[path.len() - 2..]);
        let t = ((y as f32 - pair[0][1]) / (pair[1][1] - pair[0][1]).min(-0.001)).clamp(0.0, 1.0);
        pair[0][0] + (pair[1][0] - pair[0][0]) * t
    };
    let thick = if shape == TreeShape::Giant { 2.1 } else { 1.0 };
    for (axis, path) in spines.iter().enumerate() {
        for pair in path.windows(2) {
            let radius = |y: f32| {
                let t = ((floor as f32 - y) / height as f32).clamp(0.0, 1.0);
                ((4.4 * (1.0 - t).powf(0.8) + 0.65)
                    * thick
                    * if shape == TreeShape::Forked && axis > 0 {
                        0.85
                    } else {
                        1.0
                    })
                .max(0.9)
            };
            let ra = radius(pair[0][1]);
            let rb = radius(pair[1][1]);
            stroke(&mut pixels, pair[0], pair[1], ra, rb, floor);
            segments.push([pair[0][0], pair[0][1], pair[1][0], pair[1][1], ra]);
        }
    }
    let trunk_pixels: HashSet<_> = pixels.keys().copied().collect();
    let count = if height > 220 { 12 } else { 8 };
    let style = n.hash(31, 17) % 3;
    let bias = (n.hash(3, 19) % 17) as f32 - 8.0;
    let mut crowns = Vec::new();
    let mut fronts = Vec::new();
    for k in 0..count {
        let h = n.hash(k, 21);
        let y = floor - height + 30 + k * (height - 65) / count;
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        let start = [trunk_at(y, k), y as f32];
        let end = [
            start[0] + side * (18.0 + (n.hash(k, 2) % 23) as f32),
            start[1] - 6.0 - (n.hash(k, 4) % 14) as f32,
        ];
        let path = crate::branches::lightning(n, start, end, k * 31);
        for (j, pair) in path.windows(2).enumerate() {
            let t = j as f32 / (path.len() - 1) as f32;
            let r = (2.7 - t * 1.8) * if shape == TreeShape::Giant { 1.35 } else { 1.0 };
            stroke(&mut pixels, pair[0], pair[1], r, (r - 0.35).max(0.8), floor);
            segments.push([pair[0][0], pair[0][1], pair[1][0], pair[1][1], r]);
        }
        let fork = path[path.len() * 2 / 3];
        let tip = [
            fork[0] + side * (7.0 + (n.hash(k, 119) % 9) as f32),
            fork[1] - 8.0 - (n.hash(k, 121) % 13) as f32,
        ];
        for pair in crate::branches::lightning(n, fork, tip, k * 31 + 7).windows(2) {
            stroke(&mut pixels, pair[0], pair[1], 1.3, 0.8, floor);
            segments.push([pair[0][0], pair[0][1], pair[1][0], pair[1][1], 1.3]);
        }
        let bare = k > 2 && h.is_multiple_of(5) || k > 5 && style != 2 && h.is_multiple_of(2);
        if bare {
            continue;
        }
        let scale = if k > 5 {
            0.7
        } else if k < 3 {
            1.25
        } else {
            1.0
        };
        let rx = (10.0 + (n.hash(k, 23) % 15) as f32) * scale * if style == 1 { 0.8 } else { 1.0 };
        let ry = (9.0 + (n.hash(k, 25) % 13) as f32) * scale;
        let x = end[0] - side * if k < 4 { 5.0 } else { 1.0 } + bias * 0.3;
        let yy = end[1] - 2.0 + (n.hash(k, 27) % 7) as f32 - 3.0;
        crowns.push([x, yy, rx, ry]);
        for l in 0..1 + n.hash(k, 29) % 4 {
            let h = n.hash(k * 7 + l as i32, 31);
            let angle = (h % 100) as f32 / 100.0 * std::f32::consts::TAU;
            crowns.push([
                x + angle.cos() * rx * 0.65,
                yy + angle.sin() * ry * 0.6,
                5.0 + (n.hash(k * 7 + l as i32, 33) % 10) as f32,
                5.0 + (n.hash(k * 7 + l as i32, 35) % 11) as f32,
            ]);
        }
        if k < 4 && style == 0 {
            crowns.push([(x + cx as f32) * 0.5, yy + ry * 0.3, rx * 0.85, ry * 0.8]);
        }
        if k % 2 == 0 {
            let t = 0.15 + (n.hash(k, 95) % 36) as f32 / 100.0;
            fronts.push([
                start[0] + (end[0] - start[0]) * t,
                start[1] + (end[1] - start[1]) * t - 2.0,
                8.0 + (n.hash(k, 97) % 6) as f32,
                6.0 + (n.hash(k, 99) % 5) as f32,
            ]);
        }
    }
    crowns.push([
        trunk_at(floor - height, 0) + bias,
        (floor - height) as f32 + 5.0,
        if style == 0 {
            25.0
        } else if style == 1 {
            16.0
        } else {
            20.0
        },
        if style == 1 { 24.0 } else { 18.0 },
    ]);
    crowns.push([
        trunk_at(floor - height + 12, 1) + bias - 12.0,
        (floor - height + 6 + (n.hash(4, 41) % 13) as i32) as f32,
        9.0 + (n.hash(5, 41) % 10) as f32,
        9.0 + (n.hash(6, 41) % 9) as f32,
    ]);
    if shape == TreeShape::Forked {
        for path in spines.iter().skip(1) {
            let tip = path.last().unwrap();
            crowns.push([tip[0], tip[1] + 4.0, 20.0, 18.0]);
        }
    }
    if leafless {
        crowns.clear();
        fronts.clear();
    }
    for (i, c) in crowns.iter().chain(fronts.iter()).enumerate() {
        let front = i >= crowns.len();
        let [x, y, rx, ry] = *c;
        for yy in (y - ry - 3.0).floor() as i32..=(y + ry + 3.0).ceil() as i32 {
            for xx in (x - rx - 3.0).floor() as i32..=(x + rx + 3.0).ceil() as i32 {
                let d = ((xx as f32 - x) / rx).powi(2) + ((yy as f32 - y) / ry).powi(2);
                let edge = n.sample(xx as f64 * 0.19, yy as f64 * 0.23) as f32 * 0.25
                    + n.sample(xx as f64 * 0.47 + 13.0, yy as f64 * 0.41) as f32 * 0.08;
                if d < 0.9 + edge && yy < floor {
                    let old = pixels.get(&(xx, yy)).copied().unwrap_or(0);
                    pixels.insert(
                        (xx, yy),
                        if matches!(old, 8 | 15) {
                            if front { 15 } else { old }
                        } else {
                            14
                        },
                    );
                }
            }
        }
    }
    let voxels: Vec<_> = pixels
        .into_iter()
        .map(|((x, y), mat)| Voxel { x, y, mat })
        .collect();
    let mut r = Raster::from_full_voxels(&voxels).unwrap();
    let width = r.width + 4;
    let height = r.height + 2;
    let mut cells = vec![0; width * height];
    for y in 0..r.height {
        cells[(y + 2) * width + 2..(y + 2) * width + 2 + r.width]
            .copy_from_slice(&r.cells[y * r.width..(y + 1) * r.width]);
    }
    r.origin[0] -= 2;
    r.origin[1] -= 2;
    r.width = width;
    r.height = height;
    r.cells = cells;
    r.trunk = (0..r.cells.len())
        .map(|i| {
            u8::from(trunk_pixels.contains(&(
                r.origin[0] + (i % r.width) as i32,
                r.origin[1] + (i / r.width) as i32,
            )))
        })
        .collect();
    crowns.extend(fronts);
    crate::tree_art::paint(&mut r, seed, &crowns, &segments);
    r
}

pub(crate) fn stroke(
    pixels: &mut HashMap<(i32, i32), u8>,
    a: [f32; 2],
    b: [f32; 2],
    ra: f32,
    rb: f32,
    floor: i32,
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let length = (dx * dx + dy * dy).max(0.0001);
    for y in (a[1].min(b[1]) - ra - 1.0) as i32..=(a[1].max(b[1]) + ra + 1.0) as i32 {
        for x in (a[0].min(b[0]) - ra - 1.0) as i32..=(a[0].max(b[0]) + ra + 1.0) as i32 {
            let t = (((x as f32 + 0.5 - a[0]) * dx + (y as f32 + 0.5 - a[1]) * dy) / length)
                .clamp(0.0, 1.0);
            let distance = (x as f32 + 0.5 - a[0] - dx * t).hypot(y as f32 + 0.5 - a[1] - dy * t);
            if distance < ra + (rb - ra) * t && y < floor {
                pixels.insert((x, y), 8);
            }
        }
    }
}
