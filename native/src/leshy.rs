//! User-supplied Leshy atlas; motion/combat share the bounded enemy runtime.
pub const FRAME_WIDTH: usize = 28;
pub const FRAME_HEIGHT: usize = 40;
pub const FRAMES: usize = 28;
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 110.0,
        speed: 22.0,
        notice_radius: 180.0,
        damage: 14.0,
        attack_cooldown: 1.4,
        jump_speed: 205.0,
        lunge_speed: 0.0,
        attack_range: 24.0,
    }
}
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/leshy.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
