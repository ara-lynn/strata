use strata_native::terrain::{CHUNK, Terrain, WIDTH};

#[test]
fn biome_boundaries_and_chunk_seams_have_no_surface_cliffs() {
    for seed in [137, 4, 42, 1000, 1, 99, u32::MAX] {
        // Smooth v6 biomes; v7 intentionally contains cliffs (island_world).
        let terrain = Terrain::with_version(seed, 6).unwrap();
        for x in 1..WIDTH {
            assert!(
                (terrain.surface(x) - terrain.surface(x - 1)).abs() <= 1,
                "height discontinuity: seed {seed}, x {x}, chunk seam {}",
                x % CHUNK == 0
            );
        }
    }
    let old = Terrain::with_version(137, 2).unwrap();
    assert_eq!(old.surface(8190) - old.surface(8189), 8);
    assert_eq!(old.surface(317) - old.surface(316), -6);
}

fn cave_edges(terrain: &Terrain, x: i32) -> Vec<i32> {
    let surface = terrain.surface(x);
    let mut edges = Vec::new();
    let mut last = 2;
    for cy in surface / CHUNK..=(surface + 750) / CHUNK {
        let c = terrain.generate(x / CHUNK, cy);
        for y in 0..CHUNK {
            let gy = cy * CHUNK + y;
            let mat = c.cells[(y * CHUNK + x % CHUNK) as usize];
            if gy > surface + 30 && gy < surface + 720 && (mat == 0) != (last == 0) {
                edges.push(gy);
            }
            last = mat;
        }
    }
    edges
}

#[test]
fn geological_horizons_do_not_jump_with_biome_switches() {
    // Keep the original geological/biome test separate from new carved lake rooms.
    let terrain = Terrain::with_version(137, 4).unwrap();
    for x in [317, 2094, 8190, 12115] {
        let a = cave_edges(&terrain, x - 1);
        let b = cave_edges(&terrain, x);
        assert!(!a.is_empty() && !b.is_empty());
        for &y in a.iter().chain(&b) {
            let other = if a.contains(&y) { &b } else { &a };
            assert!(
                other.iter().any(|&p| (p - y).abs() <= 2),
                "cave ledge at x {x}, y {y}: {a:?} vs {b:?}"
            );
        }
    }
}
