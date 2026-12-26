//! Faceless sickle bearer: a committed leap followed by a swept blade strike.
pub const FRAME_WIDTH: usize = 28;
pub const FRAME_HEIGHT: usize = 40;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [0; 28];
pub const ATTACK_DURATION: f32 = 0.75;
pub const WINDUP: f32 = 0.10;
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 70.0,
        speed: 28.0,
        notice_radius: 190.0,
        damage: 16.0,
        attack_cooldown: 1.5,
        jump_speed: 150.0,
        attack_range: 60.0,
        lunge_speed: 200.0,
    }
}
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/poludnitsa.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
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
