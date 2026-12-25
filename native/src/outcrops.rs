//! Faceted boulders and terraced rock outcrops. Art and collision share one mask.
use crate::{
    fracture::{Raster, ReleasedPixel, Voxel, components},
    noise::Noise,
    physics::{BodyKind, MAX_BODIES, MAX_BODY_PIXELS, PX, Physics},
};
use rapier2d::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RockForm {
    Boulder,
    Cliff,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RockPlane {
    Background,
    Actor,
    Foreground,
}
/// `base` is the footprint centre; dimensions are virtual world pixels.
pub fn rock_raster(
    base: [i32; 2],
    width: usize,
    height: usize,
    seed: u32,
    form: RockForm,
) -> Raster {
    crate::rock_art::generate(base, width, height, seed, form)
}
impl Physics {
    pub fn make_outcrop(
        &mut self,
        raster: Raster,
        plane: RockPlane,
        anchored: bool,
    ) -> Option<u32> {
        let id = self.spawn_raster(raster)?;
        let p = self.props.iter_mut().find(|p| p.id == id)?;
        p.kind = BodyKind::Outcrop;
        p.passable = plane != RockPlane::Actor;
        p.foreground = plane == RockPlane::Foreground;
        let b = &mut self.scene.bodies[p.handle];
        if anchored {
            b.set_body_type(RigidBodyType::Fixed, true);
        }
        for &c in b.colliders() {
            self.scene.colliders[c].set_sensor(p.passable);
        }
        Some(id)
    }
    /// Local cuts preserve the original palette. Detached pieces enter the actor plane.
    pub fn damage_outcrop(&mut self, id: u32, x: f32, y: f32, radius: f32) -> Vec<ReleasedPixel> {
        let Some(index) = self.props.iter().position(|p| {
            p.id == id && matches!(p.kind, BodyKind::Outcrop | BodyKind::StoneFragment)
        }) else {
            return Vec::new();
        };
        let p = &self.props[index];
        if !p.destructible || p.fracture_cooldown > 0.0 {
            return Vec::new();
        }
        let intact = p.kind == BodyKind::Outcrop;
        let original = p.raster.as_ref().unwrap().clone();
        let b = &self.scene.bodies[p.handle];
        let pose = *b.position();
        let velocity = b.linvel();
        let omega = b.angvel();
        let com = b.center_of_mass();
        let fixed = b.is_fixed();
        let mut r = original.clone();
        let mut chips = Vec::new();
        let mut struck = Vec::new();
        for yy in 0..r.height {
            for xx in 0..r.width {
                let i = yy * r.width + xx;
                if r.cells[i] == 0 {
                    continue;
                }
                let local = Vector::new(
                    xx as f32 + 0.5 - r.width as f32 * 0.5,
                    yy as f32 + 0.5 - r.height as f32 * 0.5,
                ) / PX;
                let pos = pose.transform_point(local) * PX;
                if (pos.x - x).hypot(pos.y - y) > radius {
                    continue;
                }
                r.cells[i] = 0;
                struck.push(Voxel {
                    x: r.origin[0] + xx as i32,
                    y: r.origin[1] + yy as i32,
                    mat: 2,
                });
                if !intact {
                    chips.push(ReleasedPixel {
                        color: r.colors[i],
                        x: pos.x,
                        y: pos.y,
                        vx: (pos.x - x) * 7.0,
                        vy: (pos.y - y) * 7.0 - 24.0,
                        mat: 4,
                    });
                }
            }
        }
        if struck.is_empty() {
            return Vec::new();
        }
        let mut pieces: Vec<(Raster, bool)> = components(r.voxels())
            .into_iter()
            .map(|g| (Raster::from_full_voxels(&g).unwrap(), false))
            .collect();
        if intact {
            let mut queue: std::collections::VecDeque<_> = components(struck)
                .into_iter()
                .map(|g| Raster::from_full_voxels(&g).unwrap())
                .collect();
            while let Some(piece) = queue.pop_front() {
                if piece.count() > 72 {
                    let split = piece.split();
                    if split.len() > 1 {
                        queue.extend(split);
                        continue;
                    }
                }
                pieces.push((piece, true));
            }
        }
        let used: usize = self
            .props
            .iter()
            .filter_map(|p| p.raster.as_ref())
            .map(|r| r.cells.len())
            .sum();
        if self.props.len() - 1 + pieces.len() > MAX_BODIES
            || used - original.cells.len()
                + pieces.iter().map(|(r, _)| r.cells.len()).sum::<usize>()
                > MAX_BODY_PIXELS
        {
            return Vec::new();
        }
        let old = self.props.swap_remove(index);
        self.scene.remove_body(old.handle);
        let bottom = original.origin[1]
            + original
                .cells
                .iter()
                .rposition(|m| *m != 0)
                .map_or(0, |i| i / original.width) as i32
            - 2;
        let mut kept_id = false;
        for (mut piece, struck) in pieces {
            let attached = !struck && fixed && piece.voxels().iter().any(|v| v.y >= bottom);
            piece.copy_colors_from(&original);
            let offset = Vector::new(
                (piece.origin[0] - r.origin[0]) as f32 + piece.width as f32 * 0.5
                    - r.width as f32 * 0.5,
                (piece.origin[1] - r.origin[1]) as f32 + piece.height as f32 * 0.5
                    - r.height as f32 * 0.5,
            ) / PX;
            let centre = pose.transform_point(offset);
            let new = self.spawn_raster(piece).expect("reserved outcrop capacity");
            let child = self.props.iter_mut().find(|p| p.id == new).unwrap();
            child.kind = BodyKind::StoneFragment;
            child.glow = old.glow;
            child.fracture_cooldown = 0.12;
            if attached {
                child.fracture_cooldown = 0.0;
                child.kind = BodyKind::Outcrop;
                child.passable = old.passable;
                child.foreground = old.foreground;
                if !kept_id {
                    child.id = id;
                    kept_id = true;
                }
            }
            let body = &mut self.scene.bodies[child.handle];
            body.set_translation(centre, true);
            body.set_rotation(pose.rotation, true);
            if attached {
                body.set_body_type(RigidBodyType::Fixed, true);
            } else {
                let d = body.center_of_mass() - com;
                let mut speed = velocity + Vector::new(-d.y, d.x) * omega;
                if struck {
                    let outward = Vector::new(x, y) - pose.translation * PX;
                    let direction = outward / outward.length().max(1.0);
                    speed += (direction * 45.0 + Vector::new(0.0, -24.0)) / PX;
                }
                body.set_linvel(speed, true);
                body.set_angvel(omega + if struck { 0.65 } else { 0.0 }, true);
            }
            for &c in body.colliders() {
                self.scene.colliders[c].set_sensor(child.passable);
            }
        }
        chips
    }
}

/// Generate each surface sector once, independently of chunk loading order.
pub fn populate(
    world: &mut crate::world::World,
    physics: &mut Physics,
    camera: [f32; 2],
    visited: &mut std::collections::HashSet<i32>,
) {
    let n = Noise(world.terrain.seed ^ 0xb047);
    for sector in
        ((camera[0] as i32 - 160).div_euclid(256))..=((camera[0] as i32 + 560).div_euclid(256))
    {
        if visited.contains(&sector) || physics.props.len() >= MAX_BODIES - 24 {
            continue;
        }
        let x = if sector == 0 {
            300
        } else {
            sector * 256 + 80 + (n.hash(sector, 0) % 100) as i32
        };
        if !(120..crate::terrain::WIDTH - 160).contains(&x) {
            continue;
        }
        let seed = n.hash(sector, 1);
        let cliff = seed.is_multiple_of(4);
        let w = if cliff {
            100 + (seed % 60) as usize
        } else {
            24 + (seed % 43) as usize
        };
        let h = if cliff {
            64 + (n.hash(sector, 2) % 60) as usize
        } else {
            18 + (n.hash(sector, 2) % 25) as usize
        };
        let surface = world.terrain.surface(x);
        if (surface as f32) < camera[1] - 80.0 || surface as f32 - h as f32 > camera[1] + 360.0 {
            continue;
        }
        let floors: Vec<_> = (-(w as i32) / 2..=w as i32 / 2)
            .map(|dx| world.terrain.surface(x + dx))
            .collect();
        let top = *floors.iter().min().unwrap();
        let low = *floors.iter().max().unwrap();
        let radius = w as i32 * 3 / 4 + 30;
        if !(x - radius..=x + radius).all(|xx| {
            world.get(xx, world.terrain.surface(xx) + 28).is_some()
                && world.get(xx, world.terrain.surface(xx) - 32).is_some()
        }) {
            continue;
        }
        visited.insert(sector);
        if low - top > 22 {
            continue;
        }
        let plane = match if sector == 0 {
            3
        } else {
            n.hash(sector, 3) % 6
        } {
            0 => RockPlane::Foreground,
            1 | 2 => RockPlane::Background,
            _ => RockPlane::Actor,
        };
        let form = if cliff {
            RockForm::Cliff
        } else {
            RockForm::Boulder
        };
        rocky_ground(world, x, radius, seed);
        let rock = rock_raster([x, low + 4], w, h, seed, form);
        physics.make_outcrop(rock, plane, true);
        for i in 0..2 + (seed % 2) as i32 {
            let side = if i % 2 == 0 { -1 } else { 1 };
            let sx = x + side * (w as i32 / 2 + 8 + (n.hash(x, i + 21) % 28) as i32);
            let sw = 12 + (n.hash(x, i + 22) % 20) as usize;
            let sh = 8 + (n.hash(x, i + 23) % 16) as usize;
            let sy = (sx - sw as i32 / 2..=sx + sw as i32 / 2)
                .map(|xx| world.terrain.surface(xx))
                .max()
                .unwrap();
            if world.get(sx, sy).is_some_and(|m| matches!(m, 2 | 4)) {
                let small = rock_raster([sx, sy + 2], sw, sh, n.hash(x, i + 24), RockForm::Boulder);
                physics.make_outcrop(small, plane, plane != RockPlane::Actor);
            }
        }
    }
}

/// A contiguous weathered stone lens with a thin gravel cover, blended into soil.
fn rocky_ground(world: &mut crate::world::World, centre: i32, radius: i32, seed: u32) {
    let n = Noise(seed ^ 0x713a);
    for x in centre - radius..=centre + radius {
        let edge = 1.0 - (x - centre).abs() as f32 / radius as f32;
        let profile = n.fbm(x as f64 * 0.026, 7.1, 3) as f32;
        let depth = (edge.powf(0.6) * 19.0 + profile * 8.0).max(0.0) as i32;
        if depth < 2 {
            continue;
        }
        let surface = world.terrain.surface(x);
        let cover = if edge > 0.28 && n.sample(x as f64 * 0.17, 3.2) > 0.12 {
            1 + (n.hash(x, 0) % 2) as i32
        } else {
            0
        };
        for dy in 0..depth {
            let Some(m) = world.get(x, surface + dy) else {
                continue;
            };
            if !matches!(m, 1 | 2 | 4 | 5 | 6 | 10 | 12) {
                continue;
            }
            // Leave soil pockets along the feathered rim; empty excavations stay empty.
            if edge < 0.24 && n.sample(x as f64 * 0.09, dy as f64 * 0.12) > edge as f64 {
                continue;
            }
            world.set(x, surface + dy, if dy < cover { 4 } else { 2 });
        }
    }
}

/// Anchored rocks lose support if terrain under their actual footprint is removed.
pub fn release_unsupported(world: &crate::world::World, physics: &mut Physics, camera: [f32; 2]) {
    for p in &mut physics.props {
        if !p.physics_enabled || p.kind != BodyKind::Outcrop {
            continue;
        }
        let b = &mut physics.scene.bodies[p.handle];
        if !b.is_fixed() {
            continue;
        }
        let t = b.translation() * PX;
        if (t.x - camera[0] - 200.0).abs() > 360.0 || (t.y - camera[1] - 150.0).abs() > 300.0 {
            continue;
        }
        let r = p.raster.as_ref().unwrap();
        let required = (((r.width * r.height) as f32).sqrt() * 0.12)
            .ceil()
            .max(2.0) as usize;
        let mut contacts = std::collections::HashSet::new();
        let mut supported = false;
        let mut unloaded = false;
        'footprint: for x in 0..r.width {
            let Some(y) = (0..r.height).rev().find(|y| r.cells[y * r.width + x] != 0) else {
                continue;
            };
            let q = b.position().transform_point(
                Vector::new(
                    x as f32 + 0.5 - r.width as f32 * 0.5,
                    y as f32 + 0.5 - r.height as f32 * 0.5,
                ) / PX,
            ) * PX;
            for dy in 0..=5 {
                match world.get(q.x.floor() as i32, q.y.floor() as i32 + dy) {
                    Some(m) if m != 0 => {
                        contacts.insert((q.x.floor() as i32, q.y.floor() as i32 + dy));
                        if contacts.len() >= required {
                            supported = true;
                            break 'footprint;
                        }
                        break;
                    }
                    None => {
                        unloaded = true;
                        break 'footprint;
                    }
                    _ => {}
                }
            }
        }
        if supported || unloaded {
            continue;
        }
        p.passable = false;
        p.foreground = false;
        p.kind = BodyKind::StoneFragment;
        p.fracture_cooldown = 0.12;
        b.set_body_type(RigidBodyType::Dynamic, true);
        if !contacts.is_empty() {
            let centre = contacts.iter().map(|p| p.0 as f32).sum::<f32>() / contacts.len() as f32;
            b.set_angvel(if centre < t.x { 0.12 } else { -0.12 }, true);
        }
        for &c in b.colliders() {
            physics.scene.colliders[c].set_sensor(false);
        }
    }
}
