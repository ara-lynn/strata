pub const FRAME_WIDTH: usize = 32;
pub const FRAME_HEIGHT: usize = 20;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/wolf.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 65.0,
        speed: 48.0,
        notice_radius: 180.0,
        damage: 10.0,
        attack_cooldown: 1.3,
        jump_speed: 145.0,
        attack_range: 50.0,
        lunge_speed: 190.0,
    }
}

use crate::{
    kikimora::{Enemy, Kind, Mode},
    physics::Physics,
    simulation::Player,
    world::World,
};
pub const ATTACK_DURATION: f32 = 0.70;
pub const WINDUP: f32 = 0.08;
pub struct Signal {
    pub id: u32,
    pub pack: u32,
    pub position: [f32; 2],
    pub target: [f32; 2],
    pub remaining: f32,
}
pub fn signals(
    actors: &[Enemy],
    world: &World,
    physics: &Physics,
    player: Option<&Player>,
    camera: [f32; 2],
    dt: f32,
) -> Vec<Signal> {
    actors
        .iter()
        .filter(|e| e.kind == Kind::Wolf && e.mode != Mode::Dead && e.visible(camera, 64.0))
        .map(|e| {
            let seen = player.filter(|p| {
                (p.x - e.position[0]).hypot(p.y - e.position[1]) < e.kind.settings().notice_radius
                    && crate::raycast::trace(
                        [e.position[0], e.position[1] + 5.0],
                        [p.x, p.y + 8.0],
                        |q| {
                            world.solid(q[0], q[1])
                                || physics.point_actor_solid(q[0] as f32 + 0.5, q[1] as f32 + 0.5)
                        },
                    )
                    .is_none()
            });
            Signal {
                id: e.id,
                pack: e.pack,
                position: e.position,
                target: seen.map_or(e.last_seen, |p| [p.x, p.y]),
                remaining: if seen.is_some() {
                    2.0
                } else {
                    (e.alert - dt).max(0.0)
                },
            }
        })
        .collect()
}
pub fn shared<'a>(e: &Enemy, signals: &'a [Signal]) -> Option<&'a Signal> {
    signals
        .iter()
        .filter(|s| {
            s.remaining > 0.0
                && s.pack == e.pack
                && (s.position[0] - e.position[0]).hypot(s.position[1] - e.position[1]) < 240.0
        })
        .max_by(|a, b| a.remaining.total_cmp(&b.remaining))
}
pub fn steer(e: &Enemy, signals: &[Signal], direction: f32) -> f32 {
    let mut result = direction;
    let mut count = 0;
    let mut sum = 0.0;
    for s in signals.iter().filter(|s| {
        s.id != e.id && s.pack == e.pack && (s.position[0] - e.position[0]).abs() < 180.0
    }) {
        count += 1;
        sum += s.position[0];
        let dx = s.position[0] - e.position[0];
        if dx.abs() < 22.0 {
            result -= dx.signum() * 0.45;
        }
    }
    if e.alert <= 0.0 && count > 0 {
        let centre = sum / count as f32;
        if (centre - e.position[0]).abs() > 65.0 {
            result = (centre - e.position[0]).signum();
        }
    }
    result.clamp(-1.0, 1.0)
}
