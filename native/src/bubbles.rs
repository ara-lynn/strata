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
    pub size: f32,
    pub age: f32,
    pub flow: [f32; 2],
    pub seed: u32,
    pub glow: f32,
}
#[derive(Clone, Copy)]
struct Request {
    position: [f32; 2],
    velocity: [f32; 2],
    tick: u64,
    emitter: Option<u32>,
}
#[derive(Default)]
struct Emitter {
    last_wet: u64,
    entry_tick: Option<u64>,
}
#[derive(Default)]
pub struct Bubbles {
    emitters: HashMap<u32, Emitter>,
    pub particles: Vec<Bubble>,
    pub probes: Vec<[i32; 4]>,
    pending: HashMap<u32, Request>,
    ready: Vec<(Request, f32, [f32; 2])>,
    seen: HashSet<(i32, i32)>,
    serial: u32,
    camera: [f32; 2],
    pub emitted: u64,
}
impl Bubbles {
    pub fn begin_tick(&mut self, world: &World, camera: [f32; 2], tick: u64, dt: f32) {
        let mut ready = std::mem::take(&mut self.ready);
        for (request, surface, flow) in ready.drain(..) {
            self.spawn(request, 53, surface, flow);
        }
        self.ready = ready;
        self.camera = camera;
        self.probes.clear();
        self.seen.clear();
        self.pending.retain(|_, r| tick.saturating_sub(r.tick) <= 8);
        self.emitters
            .retain(|_, e| tick.saturating_sub(e.last_wet) < 600);
        self.particles.retain_mut(|p| {
            p.life -= dt;
            p.age += dt;
            let rise = match p.kind {
                54 => 9.0,
                55 => 20.0,
                _ => 28.0,
            } * (0.85 + 0.15 * p.size);
            let phase = (p.seed % 4096) as f32 * (std::f32::consts::TAU / 4096.0);
            let curl = (p.age * 5.0 + phase).sin() * 3.5 + (p.age * 8.3 + phase * 0.37).sin() * 1.5;
            let target_x = p.flow[0].clamp(-60.0, 60.0) * 0.35 + curl;
            let drag = 1.0 - (-3.2 * dt).exp();
            p.vx += (target_x - p.vx) * drag;
            p.vy += (-rise + p.flow[1].clamp(-35.0, 35.0) * 0.20 - p.vy) * drag;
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
    fn spawn(&mut self, r: Request, kind: u8, surface: f32, flow: [f32; 2]) {
        if self.particles.len() >= LIMIT {
            return;
        }
        let seed = (r.position[0] as u32).wrapping_mul(73856093)
            ^ (r.position[1] as u32).wrapping_mul(19349663)
            ^ r.tick as u32;
        let noise = (seed % 997) as f32 / 997.0;
        let mut entry = 0.0;
        if let Some(id) = r.emitter {
            let state = self.emitters.entry(id).or_default();
            if state.entry_tick.is_none()
                && r.velocity[1] > 35.0
                && surface >= 0.0
                && r.position[1] - surface < 7.0
            {
                state.entry_tick = Some(r.tick);
            }
            if r.tick.saturating_sub(state.last_wet) > 60
                && r.velocity[1] > 35.0
                && surface >= 0.0
                && r.position[1] - surface < 7.0
            {
                state.entry_tick = Some(r.tick);
            }
            state.last_wet = r.tick;
            if let Some(t) = state.entry_tick {
                entry = (1.0 - r.tick.saturating_sub(t) as f32 / 27.0).max(0.0);
            }
        }
        let size = 1.0 + noise * 0.45 + entry * (0.65 + (r.velocity[1].abs() / 300.0).min(0.65));
        self.emitted += 1;
        self.particles.push(Bubble {
            x: r.position[0],
            y: r.position[1],
            vx: r.velocity[0] * 0.10 + (noise - 0.5) * (5.0 + entry * 14.0),
            vy: r.velocity[1] * 0.06 - 6.0,
            life: 0.45
                + (((r.position[0] as u32).wrapping_mul(31) ^ r.position[1] as u32 ^ r.tick as u32)
                    % 7) as f32
                    * 0.07
                + entry * 0.3,
            kind,
            surface,
            size,
            age: 0.0,
            flow,
            seed,
            glow: if kind == 54 { 1.0 } else { 0.0 },
        });
    }
    pub fn request(&mut self, world: &World, position: [f32; 2], velocity: [f32; 2], tick: u64) {
        self.request_from(world, position, velocity, tick, None);
    }
    fn request_from(
        &mut self,
        world: &World,
        position: [f32; 2],
        velocity: [f32; 2],
        tick: u64,
        emitter: Option<u32>,
    ) {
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
            emitter,
        };
        let mat = world.get(pos[0], pos[1]);
        if matches!(mat, Some(LAVA | ACID)) {
            self.serial = self.serial.wrapping_add(1);
            let kind = if mat == Some(LAVA) { 54 } else { 55 };
            let mut surface = -1.0;
            for dy in 0..=64 {
                if world.get(pos[0], pos[1] - dy) != mat {
                    surface = (pos[1] - dy + 1) as f32;
                    break;
                }
            }
            self.spawn(r, kind, surface, [0.0; 2]);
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
                self.spawn(r, 53, surface, [0.0; 2]);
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
        self.feedback_flow(id, water, surface, [0.0; 2]);
    }
    pub fn feedback_flow(&mut self, id: u32, water: f32, surface: f32, flow: [f32; 2]) {
        if let Some(r) = self.pending.remove(&id)
            && water.is_finite()
            && water > 0.05
            && surface.is_finite()
            && flow.into_iter().all(f32::is_finite)
            && self.ready.len() < LIMIT
        {
            self.ready.push((r, surface, flow));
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
    pub fn deflect(
        &mut self,
        world: &World,
        contacts: &impl crate::particle_contacts::SolidQuery,
        dt: f32,
    ) {
        self.particles.retain_mut(|p| {
            if !contacts.point_solid(p.x, p.y) && !contacts.point_solid(p.x, p.y - 0.8) {
                return true;
            }
            if contacts.point_solid(p.x, p.y) {
                let Some(d) = (1..=8).find(|d| {
                    !contacts.point_solid(p.x, p.y + *d as f32)
                        && !world.solid(p.x.floor() as i32, (p.y + *d as f32).floor() as i32)
                }) else {
                    return false;
                };
                p.y += d as f32;
            }
            let side = if p.seed & 1 == 0 { -1.0 } else { 1.0 };
            for sign in [side, -side] {
                let vx = sign * (12.0 + p.flow[0].abs() * 0.15);
                let x = p.x + vx * dt;
                if !contacts.point_solid(x, p.y)
                    && !world.solid(x.floor() as i32, p.y.floor() as i32)
                {
                    p.x = x;
                    p.vx = vx;
                    p.vy = 0.0;
                    return true;
                }
            }
            false
        });
    }
    pub fn bodies(&mut self, world: &World, physics: &Physics, player: Option<&Player>, tick: u64) {
        if let Some(p) = player
            && p.vx.hypot(p.vy) > 12.0
            && tick.is_multiple_of(2)
        {
            self.emit_footprint(
                world,
                ([p.x, p.y + 9.5], [4.0, 9.5]),
                ([p.vx, p.vy], 0.0),
                u32::MAX,
                tick,
            );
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
            if v.length() + b.angvel().abs() * p.size[0].hypot(p.size[1]) * 0.5 < 8.0 {
                continue;
            }
            let t = b.translation() * PX;
            let a = b.rotation().angle();
            let half = [
                a.cos().abs() * p.size[0] * 0.5 + a.sin().abs() * p.size[1] * 0.5,
                a.sin().abs() * p.size[0] * 0.5 + a.cos().abs() * p.size[1] * 0.5,
            ];
            if t.x + half[0] < self.camera[0] - 12.0
                || t.x - half[0] > self.camera[0] + 412.0
                || t.y + half[1] < self.camera[1] - 12.0
                || t.y - half[1] > self.camera[1] + 312.0
            {
                continue;
            }
            self.emit_footprint(
                world,
                ([t.x, t.y], half),
                ([v.x, v.y], b.angvel()),
                p.id,
                tick,
            );
        }
    }
    fn emit_footprint(
        &mut self,
        world: &World,
        (centre, half): ([f32; 2], [f32; 2]),
        (v, omega): ([f32; 2], f32),
        id: u32,
        tick: u64,
    ) {
        let mut h = id.wrapping_mul(747796405) ^ (tick as u32).wrapping_mul(2891336453);
        let mut random = || {
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            (h % 1009) as f32 / 1009.0
        };
        let vertical = v[1].abs() >= v[0].abs();
        // Leading face entrains air across its width; the trailing wake releases
        // pockets throughout the displaced footprint rather than two edge rails.
        let burst = self
            .emitters
            .get(&id)
            .is_none_or(|e| e.entry_tick.is_some_and(|t| tick.saturating_sub(t) < 27));
        let count = if burst { 8 } else { 4 };
        for i in 0..count {
            let u = (i as f32 + random()) / count as f32 * 2.0 - 1.0;
            let jitter = 0.7 + random() * 4.0;
            let pos = if vertical {
                let side = if i % 2 == 0 {
                    v[1].signum()
                } else {
                    -v[1].signum()
                };
                [
                    centre[0] + u * half[0] * 0.92,
                    centre[1] + side * (half[1] + jitter),
                ]
            } else {
                let side = if i % 2 == 0 {
                    v[0].signum()
                } else {
                    -v[0].signum()
                };
                [
                    centre[0] + side * (half[0] + jitter),
                    centre[1] + u * half[1] * 0.92,
                ]
            };
            let point_v = [
                v[0] - omega * (pos[1] - centre[1]),
                v[1] + omega * (pos[0] - centre[0]),
            ];
            self.request_from(world, pos, point_v, tick, Some(id));
        }
    }
}
