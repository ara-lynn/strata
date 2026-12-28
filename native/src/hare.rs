pub const FRAME_WIDTH: usize = 16;
pub const FRAME_HEIGHT: usize = 16;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    0, 0, 1, 2, 3, 2, 1, 0, 0, 1, 2, 0, 0, 1, 1, 0, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0,
];
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(5)
}
pub fn settings() -> crate::kikimora::Settings {
    crate::game_data::actor_defaults("hare")
}
