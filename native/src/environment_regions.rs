//! Game world adapter for the engine's coarse environment mask.
pub use crate::engine::environment::{Region, Regions};
pub const CELL: i32 = 16;
pub const COLUMNS: u32 = (crate::terrain::WIDTH / CELL) as u32;
pub const ROWS: u32 = (crate::terrain::HEIGHT / CELL) as u32;
pub fn key(x: i32, y: i32) -> Option<u32> {
    if !(0..crate::terrain::WIDTH).contains(&x) || !(0..crate::terrain::HEIGHT).contains(&y) {
        return None;
    }
    Some(y as u32 / CELL as u32 * COLUMNS + x as u32 / CELL as u32)
}
pub fn coordinates(key: u32) -> [i32; 2] {
    [(key % COLUMNS) as i32 * CELL, (key / COLUMNS) as i32 * CELL]
}
pub fn terrain(material: u8) -> bool {
    matches!(
        crate::catalog::get().behavior(material),
        1 | 2 | 5 | 6 | 10 | 12
    )
}
