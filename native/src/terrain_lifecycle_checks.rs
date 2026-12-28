use super::*;

type RawHandle = (u32, u32);
type TerrainEntry = ((i32, i32), [i32; 4], RawHandle);
type CoverEntry = (u32, Vec<RawHandle>);

fn terrain_handles(p: &Physics) -> Vec<TerrainEntry> {
    let mut out = Vec::new();
    for (&key, tile) in &p.tiles {
        for (&rect, h) in tile.rects.iter().zip(&tile.colliders) {
            out.push((key, rect, h.into_raw_parts()));
        }
    }
    out.sort_unstable();
    out
}

#[test]
fn terrain_lifecycle_keeps_handles_stable_across_hash_seeds() {
    let mut world = World::new(137);
    for cy in 0..4 {
        for cx in 0..4 {
            let mut chunk = world.terrain.generate(cx, cy);
            chunk.cells.fill(0);
            world.chunks.insert((cx, cy), chunk);
        }
    }
    for y in (100..132).step_by(2) {
        for x in (100..132).step_by(2) {
            world.set(x, y, 2);
        }
    }
    let mut scenes: Vec<_> = (0..8).map(|_| Physics::new(20.0, 20.0)).collect();
    for camera in [[0.0; 2], [512.0, 0.0], [0.0; 2]] {
        for p in &mut scenes {
            p.sync_terrain(&world, camera, 1.0 / 60.0);
        }
        let expected = terrain_handles(&scenes[0]);
        for p in &scenes[1..] {
            assert_eq!(terrain_handles(p), expected, "camera={camera:?}");
        }
    }
    // Replace many rectangles, then allocate again from the freed arena slots.
    for y in 100..132 {
        for x in 100..132 {
            world.set(x, y, u8::from(y == 131) * 2);
        }
    }
    for p in &mut scenes {
        p.sync_terrain(&world, [0.0; 2], 1.0 / 60.0);
    }
    world.set(110, 110, 2);
    for p in &mut scenes {
        p.sync_terrain(&world, [0.0; 2], 1.0 / 60.0);
    }
    let expected = terrain_handles(&scenes[0]);
    for p in &scenes[1..] {
        assert_eq!(terrain_handles(p), expected);
    }
}

#[test]
fn attached_cover_lifecycle_uses_stable_body_order() {
    fn snapshot(p: &Physics) -> Vec<CoverEntry> {
        let mut out: Vec<_> = p
            .snow_bodies
            .iter()
            .map(|(&id, s)| (id, s.colliders.iter().map(|h| h.into_raw_parts()).collect()))
            .collect();
        out.sort_unstable();
        out
    }
    let mut scenes: Vec<_> = (0..8)
        .map(|_| {
            let mut p = Physics::new(20.0, 20.0);
            for i in 0..6 {
                p.spawn(BodyKind::Crate, 100.0 + i as f32 * 30.0, 200.0)
                    .unwrap();
            }
            p
        })
        .collect();
    let strips: Vec<_> = scenes[0]
        .props
        .iter()
        .map(|p| (p.id, [-3.0, -8.0, 6.0, 1.0]))
        .collect();
    for selection in [
        strips.as_slice(),
        &strips[..2],
        &strips[2..],
        strips.as_slice(),
    ] {
        for p in &mut scenes {
            p.set_snow_cover(selection);
        }
        let expected = snapshot(&scenes[0]);
        for p in &scenes[1..] {
            assert_eq!(snapshot(p), expected);
        }
    }
}
