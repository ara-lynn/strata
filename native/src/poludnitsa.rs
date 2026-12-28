//! Faceless sickle bearer: a committed leap followed by a swept blade strike.
pub const FRAME_WIDTH: usize = 28;
pub const FRAME_HEIGHT: usize = 40;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [0; 28];
pub const ATTACK_DURATION: f32 = 0.75;
pub const WINDUP: f32 = 0.10;
pub fn settings() -> crate::kikimora::Settings {
    crate::game_data::actor_defaults("poludnitsa")
}
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(4)
}
pub fn blade(position: [f32; 2], right: bool, age: f32) -> Option<[[f32; 2]; 2]> {
    if !(0.16..0.54).contains(&age) {
        return None;
    }
    let side = if right { 1.0 } else { -1.0 };
    let phase = (age - 0.16) / 0.38;
    let angle = -1.25 + phase * 2.75;
    let hand = [position[0] + side * 4.0, position[1] + 14.0];
    Some([
        hand,
        [
            hand[0] + side * angle.cos() * 20.0,
            hand[1] + angle.sin() * 20.0,
        ],
    ])
}
pub fn trail(position: [f32; 2], right: bool, age: f32) -> Vec<[f32; 2]> {
    if blade(position, right, age).is_none() {
        return Vec::new();
    }
    let mut pixels = Vec::with_capacity(24);
    for n in 0..20 {
        if let Some(p) = blade(position, right, age - n as f32 * 0.004) {
            let p = p[1].map(f32::floor);
            if pixels.last() != Some(&p) {
                pixels.push(p);
            }
        }
    }
    pixels
}
