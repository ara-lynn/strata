//! Peaceful fox artwork and numerical defaults. AI uses the shared actor runtime.
pub const FRAME_WIDTH: usize = 22;
pub const FRAME_HEIGHT: usize = 14;
pub const FRAMES: usize = 28;
pub const FOOT_ADJUST: [u8; 28] = [
    1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0,
];
pub fn settings() -> crate::kikimora::Settings {
    crate::game_data::actor_defaults("fox")
}
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(3)
}
