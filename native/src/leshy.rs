//! User-supplied Leshy atlas; motion/combat share the bounded enemy runtime.
pub const FRAME_WIDTH: usize = 28;
pub const FRAME_HEIGHT: usize = 40;
pub const FRAMES: usize = 28;
pub fn settings() -> crate::kikimora::Settings {
    crate::game_data::actor_defaults("leshy")
}
pub fn atlas() -> Vec<u32> {
    crate::game_data::atlas(2)
}
