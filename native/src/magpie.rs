pub const FRAME_WIDTH: usize = 24;
pub const FRAME_HEIGHT: usize = 18;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    4, 4, 5, 5, 3, 3, 4, 4, 1, 5, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 1, 1, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    include_bytes!("../assets/magpie.rgba")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32)
        .collect()
}
pub fn settings() -> crate::kikimora::Settings {
    crate::kikimora::Settings {
        health: 18.0,
        speed: 96.0,
        notice_radius: 85.0,
        damage: 0.0,
        attack_cooldown: 1.0,
        jump_speed: 120.0,
        attack_range: 16.0,
        lunge_speed: 0.0,
    }
}
