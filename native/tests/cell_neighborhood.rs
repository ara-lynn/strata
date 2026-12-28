use strata_native::{engine::cell_neighborhood::uniform_cross, world::World};
#[test]
fn stencil_matches_world_reads_on_chunk_seams_missing_chunks_and_world_limits() {
    let mut w = World::new(137);
    for y in 0..2 {
        for x in 0..2 {
            let mut c = w.terrain.generate(x, y);
            for i in 0..c.cells.len() {
                let xx = x * 128 + (i % 128) as i32;
                let yy = y * 128 + (i / 128) as i32;
                c.cells[i] = if (xx / 23 + yy / 19) % 3 == 0 { 37 } else { 42 };
            }
            w.chunks.insert((x, y), c);
        }
    }
    for y in 0..256 {
        for x in 0..256 {
            let m = w.get(x, y).unwrap();
            let expected = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .all(|(dx, dy)| w.get(x + dx, y + dy) == Some(m));
            assert_eq!(w.material_cross(x, y), Some((m, expected)), "{x},{y}");
        }
    }
    assert_eq!(w.material_cross(-1, 20), None);
    assert_eq!(w.material_cross(10, -1), None);
    w.chunks.remove(&(1, 0));
    assert_eq!(w.material_cross(128, 20), None);
    assert!(!w.material_cross(127, 20).unwrap().1);
}
#[test]
fn local_stencil_rejects_missing_halo_and_detects_a_changed_neighbor() {
    let mut cells = vec![17; 25];
    assert_eq!(uniform_cross(&cells, 12, 5), Some(true));
    cells[13] = 21;
    assert_eq!(uniform_cross(&cells, 12, 5), Some(false));
    assert_eq!(uniform_cross(&cells, 0, 5), None);
    assert_eq!(uniform_cross(&cells, 24, 5), None);
    assert_eq!(uniform_cross(&cells, 12, 0), None);
}
