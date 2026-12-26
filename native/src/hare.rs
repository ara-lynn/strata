pub const FRAME_WIDTH: usize = 16;
pub const FRAME_HEIGHT: usize = 16;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    0, 0, 1, 2, 3, 2, 1, 0, 0, 1, 2, 0, 0, 1, 1, 0, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/hare.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 16.0,
        speed: 52.0,
        notice_radius: 115.0,
        damage: 0.0,
        attack_cooldown: 0.6,
        jump_speed: 170.0,
        attack_range: 16.0,
        lunge_speed: 0.0,
    }
}
