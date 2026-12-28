//! Chunk-local stencil; a missing halo is handled by the world adapter.
pub fn uniform_cross(cells: &[u8], index: usize, stride: usize) -> Option<bool> {
    if stride == 0 || index >= cells.len() {
        return None;
    }
    let x = index % stride;
    if x == 0 || x + 1 >= stride || index < stride || index + stride >= cells.len() {
        return None;
    }
    let value = cells[index];
    Some(
        cells[index - 1] == value
            && cells[index + 1] == value
            && cells[index - stride] == value
            && cells[index + stride] == value,
    )
}
