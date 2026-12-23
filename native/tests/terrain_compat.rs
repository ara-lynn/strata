use serde::Deserialize;
use strata_native::{
    noise::Noise,
    terrain::{CHUNK, GENERATOR_VERSION, HEIGHT, Terrain, WIDTH},
    world::World,
};
#[derive(Deserialize)]
struct Fixture {
    version: u32,
    width: i32,
    height: i32,
    chunks: Vec<Case>,
    noise: Vec<NoiseCase>,
}
#[derive(Deserialize)]
struct Case {
    seed: u32,
    cx: i32,
    cy: i32,
    cells: u32,
    background: u32,
    water: u32,
    anchors: u32,
}
#[derive(Deserialize)]
struct NoiseCase {
    seed: u32,
    x: f64,
    y: f64,
    hash: u32,
    sample: f64,
    fbm: f64,
}
fn hash(bytes: impl IntoIterator<Item = u8>) -> u32 {
    bytes
        .into_iter()
        .fold(2166136261, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}
#[test]
fn generated_chunks_are_byte_compatible_with_javascript() {
    let f: Fixture = serde_json::from_str(include_str!("terrain-compat.json")).unwrap();
    assert_eq!(
        (f.version, f.width, f.height),
        (GENERATOR_VERSION, WIDTH, HEIGHT)
    );
    for c in f.chunks {
        let chunk = Terrain::new(c.seed).generate(c.cx, c.cy);
        let actual = (
            hash(chunk.cells),
            hash(chunk.background),
            hash(chunk.water.into_iter().flat_map(f32::to_le_bytes)),
            hash(chunk.anchors),
        );
        assert_eq!(
            actual,
            (c.cells, c.background, c.water, c.anchors),
            "seed {}, chunk {},{}",
            c.seed,
            c.cx,
            c.cy
        );
    }
}
#[test]
fn seeded_noise_matches_js_including_negative_coordinates() {
    let f: Fixture = serde_json::from_str(include_str!("terrain-compat.json")).unwrap();
    for c in f.noise {
        let n = Noise(c.seed);
        assert_eq!(n.hash(c.x.floor() as i32, c.y.floor() as i32), c.hash);
        assert!((n.sample(c.x, c.y) - c.sample).abs() < 1e-13);
        assert!((n.fbm(c.x, c.y, 4) - c.fbm).abs() < 1e-13);
    }
}
#[test]
fn edits_cross_chunk_seams_without_changing_neighbours() {
    let mut w = World::new(137);
    w.chunks.insert((0, 9), w.terrain.generate(0, 9));
    w.chunks.insert((1, 9), w.terrain.generate(1, 9));
    let y = 9 * CHUNK + 100;
    let neighbour = w.get(126, y);
    assert!(w.set(127, y, 3));
    assert!(w.set(128, y, 7));
    assert_eq!(w.get(127, y), Some(3));
    assert_eq!(w.get(128, y), Some(7));
    assert_eq!(w.get(126, y), neighbour);
    assert!(w.chunks[&(0, 9)].modified && w.chunks[&(1, 9)].modified);
}

#[test]
fn streaming_retains_edits_after_gpu_dirty_flag_is_cleared() {
    let mut w = World::new(137);
    for y in 0..2 {
        for x in 0..90 {
            w.chunks.insert((x, y), w.terrain.generate(x, y));
        }
    }
    assert!(w.set(10, 10, 3));
    w.chunks.get_mut(&(0, 0)).unwrap().dirty = false;
    w.chunks.get_mut(&(2, 0)).unwrap().water_on_gpu = true;
    w.stream([6000.0, 3500.0]);
    assert_eq!(w.get(10, 10), Some(3));
    assert!(!w.chunks.contains_key(&(1, 0)));
    assert!(
        w.chunks.contains_key(&(2, 0)),
        "GPU-owned water must remain pinned until its asynchronous checkpoint arrives"
    );
}
