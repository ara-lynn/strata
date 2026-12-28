//! Local topology, independent of material names and anchoring rules.
/// Unknown neighbours are never evidence of an isolated cell.
pub fn isolated4(position: [i32; 2], mut occupied: impl FnMut(i32, i32) -> Option<bool>) -> bool {
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .all(|(dx, dy)| occupied(position[0] + dx, position[1] + dy) == Some(false))
}
