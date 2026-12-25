//! Short-lived, bounded visual bubble trails. GPU-owned water is queried asynchronously.
use crate::{
    physics::{PX, Physics},
    reactive_liquids::{ACID, LAVA},
    simulation::Player,
    world::World,
};
use std::collections::{HashMap, HashSet};
pub const LIMIT: usize = 256;
#[derive(Clone, Copy)]
pub struct Bubble {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub kind: u8,
    pub surface: f32,
}
#[derive(Clone, Copy)]
struct Request {
    position: [f32; 2],
    velocity: [f32; 2],
    tick: u64,
}
#[derive(Default)]
pub struct Bubbles {
    pub particles: Vec<Bubble>,
    pub probes: Vec<[i32; 4]>,
    pending: HashMap<u32, Request>,
    ready: Vec<(Request, f32)>,
    seen: HashSet<(i32, i32)>,
    serial: u32,
    camera: [f32; 2],
    pub emitted: u64,
}
impl Bubbles {
    pub fn begin_tick(&mut self, world: &World, camera: [f32; 2], tick: u64, dt: f32) {
        let mut ready = std::mem::take(&mut self.ready);
        for (request, surface) in ready.drain(..) {
            self.spawn(request, 53, surface);
        }
        self.ready = ready;
        self.camera = camera;
        self.probes.clear();
        self.seen.clear();
        self.pending.retain(|_, r| tick.saturating_sub(r.tick) <= 8);
        self.particles.retain_mut(|p| {
            p.life -= dt;
            let rise = match p.kind {
                54 => 9.0,
                55 => 20.0,
                _ => 28.0,
            };
            p.vx *= (-4.0 * dt).exp();
            p.vy += (-rise - p.vy) * (1.0 - (-6.0 * dt).exp());
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if p.kind == 54 && world.get(p.x.floor() as i32, p.y.floor() as i32) != Some(LAVA)
                || p.kind == 55 && world.get(p.x.floor() as i32, p.y.floor() as i32) != Some(ACID)
            {
                return false;
            }
            p.life > 0.0
                && (p.surface < 0.0 || p.y > p.surface + 0.2)
                && !world.solid(p.x.floor() as i32, p.y.floor() as i32)
                && p.x > camera[0] - 12.0
                && p.x < camera[0] + 412.0
                && p.y > camera[1] - 12.0
                && p.y < camera[1] + 312.0
        });
    }
    fn spawn(&mut self, r: Request, kind: u8, surface: f32) {
        if self.particles.len() >= LIMIT {
            return;
        }
        self.emitted += 1;
        self.particles.push(Bubble {
            x: r.position[0],
            y: r.position[1],
            vx: -r.velocity[0] * 0.06,
            vy: -r.velocity[1].abs() * 0.04 - 5.0,
            life: 0.45
                + (((r.position[0] as u32).wrapping_mul(31) ^ r.position[1] as u32 ^ r.tick as u32)
                    % 7) as f32
                    * 0.07,
            kind,
            surface,
        });
    }
    pub fn request(&mut self, world: &World, position: [f32; 2], velocity: [f32; 2], tick: u64) {
        if position[0] < self.camera[0] - 12.0
            || position[0] > self.camera[0] + 412.0
            || position[1] < self.camera[1] - 12.0
            || position[1] > self.camera[1] + 312.0
        {
            return;
        }
        let pos = position.map(|v| v.floor() as i32);
        if !self
            .seen
            .insert((pos[0].div_euclid(2), pos[1].div_euclid(2)))
        {
            return;
        }
        let r = Request {
            position,
            velocity,
            tick,
        };
        let mat = world.get(pos[0], pos[1]);
        if matches!(mat, Some(LAVA | ACID)) {
            self.serial = self.serial.wrapping_add(1);
            let kind = if mat == Some(LAVA) { 54 } else { 55 };
            self.spawn(r, kind, -1.0);
            return;
        }
        if mat != Some(0) {
            return;
        }
        let (k, i) = World::location(pos[0], pos[1]);
        let Some(c) = world.chunks.get(&k) else {
            return;
        };
        if !c.water_on_gpu {
            if c.water[i] > 0.05 {
                let mut surface = -1.0;
                for d in 0..=32 {
                    let (k, i) = World::location(pos[0], pos[1] - d);
                    let Some(c) = world.chunks.get(&k) else {
                        break;
                    };
                    if c.water_on_gpu {
                        break;
                    }
                    if c.water[i] < 0.05 {
                        surface = (pos[1] - d + 1) as f32;
                        break;
                    }
                }
                self.serial = self.serial.wrapping_add(1);
                self.spawn(r, 53, surface);
            }
            return;
        }
        if self.probes.len() >= 256 || self.pending.len() >= 2048 {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        let id = self.serial;
        self.pending.insert(id, r);
        self.probes.push([pos[0], pos[1], id as i32, 3]);
    }
    pub fn feedback(&mut self, id: u32, water: f32, surface: f32) {
        if let Some(r) = self.pending.remove(&id)
            && water.is_finite()
            && water > 0.05
            && surface.is_finite()
            && self.ready.len() < LIMIT
        {
            self.ready.push((r, surface));
        }
    }
    pub fn trail(
        &mut self,
        world: &World,
        start: [f32; 2],
        end: [f32; 2],
        velocity: [f32; 2],
        tick: u64,
    ) {
        let length = (end[0] - start[0]).hypot(end[1] - start[1]);
        if length < 0.25 {
            return;
        }
        let steps = (length / 2.5).ceil().clamp(1.0, 24.0) as usize;
        for n in 0..steps {
            let t = (n as f32 + 0.5) / steps as f32;
            self.request(
                world,
                [
                    start[0] + (end[0] - start[0]) * t,
                    start[1] + (end[1] - start[1]) * t,
                ],
                velocity,
                tick,
            );
        }
    }
    pub fn bodies(&mut self, world: &World, physics: &Physics, player: Option<&Player>, tick: u64) {
        if let Some(p) = player
            && p.vx.hypot(p.vy) > 12.0
            && tick.is_multiple_of(2)
        {
            for dx in [-4.5, 4.5] {
                self.request(world, [p.x + dx, p.y + 18.5], [p.vx, p.vy], tick);
            }
        }
        if !tick.is_multiple_of(3) {
            return;
        }
        for p in &physics.props {
            let b = &physics.scene.bodies[p.handle];
            if !p.physics_enabled || p.passable || !b.is_enabled() || !b.is_dynamic() {
                continue;
            }
            let v = b.linvel() * PX;
            if v.length() < 8.0 {
                continue;
            }
            let t = b.translation() * PX;
            let a = b.rotation().angle();
            let hx = a.cos().abs() * p.size[0] * 0.5 + a.sin().abs() * p.size[1] * 0.5;
            let hy = a.sin().abs() * p.size[0] * 0.5 + a.cos().abs() * p.size[1] * 0.5;
            if t.x + hx < self.camera[0] - 12.0
                || t.x - hx > self.camera[0] + 412.0
                || t.y + hy < self.camera[1] - 12.0
                || t.y - hy > self.camera[1] + 312.0
            {
                continue;
            }
            for side in [-1.0, 1.0] {
                self.request(
                    world,
                    [t.x + side * (hx + 0.75), t.y + hy * 0.65],
                    [v.x, v.y],
                    tick,
                );
            }
        }
    }
}
