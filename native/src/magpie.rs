pub const FRAME_WIDTH: usize = 24;
pub const FRAME_HEIGHT: usize = 18;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    4, 4, 5, 5, 3, 3, 4, 4, 1, 5, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 1, 1, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(8)
}
pub fn settings() -> crate::kikimora::Settings {
    crate::game_data::actor_defaults("magpie")
}
