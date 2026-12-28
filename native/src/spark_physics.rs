//! Cosmetic hot fragments: conservative grid sweep, rough contacts and ballistic arcs.
use crate::{
    noise::Noise,
    particle_contacts::{ParticleContacts, SolidQuery},
    physics::{GRAVITY, PX},
    raycast,
    weapons::Spark,
    world::World,
};
pub const MAX_SPARKS: usize = 2048;
pub fn explosion(out: &mut Vec<Spark>, position: [f32; 2], radius: f32, seed: u32, tick: u64) {
    let count = ((16.0 + radius * 0.7) as usize).clamp(18, 44);
    let excess = (out.len() + count).saturating_sub(MAX_SPARKS);
    if excess > 0 {
        out.drain(..excess.min(out.len()));
    }
    let noise = Noise(seed ^ (tick as u32).wrapping_mul(0x9e3779b9));
    let random = |n: usize, salt: i32| {
        noise.hash(
            position[0].floor() as i32 ^ (n as i32).wrapping_mul(31),
            position[1].floor() as i32 ^ salt,
        ) as f32
            / u32::MAX as f32
    };
    for n in 0..count {
        let angle = (n as f32 + random(n, 11) * 0.9) / count as f32 * std::f32::consts::TAU;
        let speed =
            (105.0 + random(n, 29).powf(0.65) * 280.0) * (radius / 22.0).sqrt().clamp(0.8, 1.5);
        out.push(Spark {
            water_id: 0,
            x: position[0],
            y: position[1],
            vx: angle.cos() * speed,
            vy: angle.sin() * speed - 40.0,
            life: 0.55 + random(n, 53) * 0.65,
            kind: 49,
        });
    }
}
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SparkContact {
    pub restitution: f32,
    pub tangent_retention: f32,
}
impl SparkContact {
    pub fn for_material(id: u8) -> Self {
        let (restitution, tangent_retention) = match id {
            3 | 5 | 6 | 7 | 10 | 11 | 12 | 14 | 17 => (0.18, 0.65),
            8 | 15 => (0.32, 0.72),
            1 => (0.38, 0.78),
            4 => (0.30, 0.72),
            9 => (0.62, 0.87),
            13 => (0.52, 0.88),
            _ => (0.48, 0.82),
        };
        Self {
            restitution,
            tangent_retention,
        }
    }
    pub fn valid(self) -> bool {
        self.restitution.is_finite()
            && self.tangent_retention.is_finite()
            && (0.0..=1.0).contains(&self.restitution)
            && (0.0..=1.0).contains(&self.tangent_retention)
    }
}
/// Life is decremented by the owning fixed-tick particle phase.
pub fn step(s: &mut Spark, world: &World, objects: &ParticleContacts<'_>, wind: f32, dt: f32) {
    advance(s, world, objects, wind, dt, |_, _| false);
}
pub fn step_with_water(
    s: &mut Spark,
    world: &World,
    objects: &ParticleContacts<'_>,
    wind: f32,
    dt: f32,
    water: &mut crate::spark_water::SparkWater,
) {
    let id = s.water_id;
    advance(s, world, objects, wind, dt, |from, to| {
        water.segment(world, id, from, to)
    });
}
fn advance(
    s: &mut Spark,
    world: &World,
    objects: &ParticleContacts<'_>,
    wind: f32,
    dt: f32,
    mut contact: impl FnMut([f32; 2], [f32; 2]) -> bool,
) {
    if dt <= 0.0 {
        return;
    }
    let blocked = |p: [i32; 2]| {
        world.solid(p[0], p[1]) || objects.point_solid(p[0] as f32 + 0.5, p[1] as f32 + 0.5)
    };
    if blocked([s.x.floor() as i32, s.y.floor() as i32]) {
        s.life = 0.0;
        return;
    }
    let drag = (-0.55 * dt).exp();
    s.vx = (s.vx + wind * 0.3 * dt) * drag;
    s.vy = (s.vy + GRAVITY * PX * dt) * drag;
    let speed = s.vx.hypot(s.vy);
    if speed > 1400.0 {
        s.vx *= 1400.0 / speed;
        s.vy *= 1400.0 / speed;
    }
    let mut remaining = dt;
    for _ in 0..4 {
        let from = [s.x, s.y];
        let to = [s.x + s.vx * remaining, s.y + s.vy * remaining];
        let Some(hit) = raycast::trace(from, to, blocked) else {
            s.x = to[0];
            s.y = to[1];
            if contact(from, to) {
                s.life = 0.0;
            }
            return;
        };
        let length = (to[0] - from[0]).hypot(to[1] - from[1]);
        if length < 1e-5 || hit.normal == [0.0; 2] {
            if contact(from, from) {
                s.life = 0.0;
                return;
            }
            s.vx = 0.0;
            s.vy = 0.0;
            s.life = s.life.min(0.12);
            return;
        }
        let travelled = (hit.point[0] - from[0]).hypot(hit.point[1] - from[1]);
        remaining *= 1.0 - (travelled / length).clamp(0.0, 1.0);
        let speed = s.vx.hypot(s.vy).max(0.001);
        s.x = hit.point[0] - s.vx / speed * 0.045;
        s.y = hit.point[1] - s.vy / speed * 0.045;
        if contact(from, [s.x, s.y]) {
            s.life = 0.0;
            return;
        }
        let sample = [hit.cell[0] as f32 + 0.5, hit.cell[1] as f32 + 0.5];
        let (material, surface) = match world.get(hit.cell[0], hit.cell[1]) {
            Some(m) if m != 0 => (m, [0.0; 2]),
            _ => objects
                .spark_surface(sample[0], sample[1])
                .unwrap_or((2, [0.0; 2])),
        };
        let mut normal = [0.0f32; 2];
        for d in -1..=1 {
            normal[0] += f32::from(blocked([hit.cell[0] - 1, hit.cell[1] + d]))
                - f32::from(blocked([hit.cell[0] + 1, hit.cell[1] + d]));
            normal[1] += f32::from(blocked([hit.cell[0] + d, hit.cell[1] - 1]))
                - f32::from(blocked([hit.cell[0] + d, hit.cell[1] + 1]));
        }
        let norm = normal[0].hypot(normal[1]);
        let grid_len = hit.normal[0].hypot(hit.normal[1]);
        let grid = hit.normal.map(|v| v / grid_len);
        if norm > 0.01 {
            normal[0] /= norm;
            normal[1] /= norm;
        } else {
            normal = grid;
        }
        let relative = [s.vx - surface[0], s.vy - surface[1]];
        if relative[0] * normal[0] + relative[1] * normal[1] >= -0.001 {
            normal = grid;
        }
        let contact = crate::catalog::get().material(material).spark_contact;
        let elasticity = contact.restitution;
        let friction = contact.tangent_retention;
        let rough = Noise(world.terrain.seed)
            .hash(hit.cell[0], hit.cell[1] ^ (s.life * 1000.0) as i32) as f32
            / u32::MAX as f32;
        let bounce = |n: [f32; 2]| {
            let incoming = (relative[0] * n[0] + relative[1] * n[1]).min(0.0);
            let restitution = elasticity * (0.85 + rough * 0.15);
            [
                (relative[0] - incoming * n[0]) * friction - incoming * n[0] * restitution,
                (relative[1] - incoming * n[1]) * friction - incoming * n[1] * restitution,
            ]
        };
        let mut v = bounce(normal);
        if v[0] * grid[0] + v[1] * grid[1] < 0.0 {
            v = bounce(grid);
        }
        if v[0].hypot(v[1]) < 22.0 {
            s.vx = surface[0];
            s.vy = surface[1];
            s.life = s.life.min(0.13);
            return;
        }
        s.vx = v[0] + surface[0];
        s.vy = v[1] + surface[1];
        let inherited_speed = s.vx.hypot(s.vy);
        if inherited_speed > 1400.0 {
            s.vx *= 1400.0 / inherited_speed;
            s.vy *= 1400.0 / inherited_speed;
        }
        s.life *= 0.93;
        if remaining <= 1e-5 {
            return;
        }
    }
    // Complex corners cannot generate an unbounded impact loop in one tick.
    s.vx *= 0.4;
    s.vy *= 0.4;
}
