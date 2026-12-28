// Preserved exhaustive baseline: validates query pruning without changing placement.
use super::*;
use std::cell::Cell;

struct Counted<'a, Q> {
    inner: &'a Q,
    cells: Cell<usize>,
}

#[test]
#[ignore = "CPU diagnostic; run in release, without concurrent workloads"]
fn benchmark_ranked_deposition() {
    use crate::{
        particle_contacts::ParticleIndex,
        physics::{BodyKind, Physics},
    };
    use std::{hint::black_box, time::Instant};
    for mode in 0..3 {
        let mut original = World::new(137);
        for cy in 0..2 {
            for cx in 0..2 {
                let mut chunk = original.terrain.generate(cx, cy);
                chunk.cells.fill(0);
                original.chunks.insert((cx, cy), chunk);
            }
        }
        if mode != 1 {
            for y in (if mode == 0 { 140 } else { 110 })..160 {
                for x in 0..256 {
                    original.set(x, y, 2);
                }
            }
        }
        let mut physics = Physics::new(10.0, 10.0);
        if mode == 0 {
            physics.spawn(BodyKind::Rock, 128.0, 136.0).unwrap();
        }
        let mut index = ParticleIndex::default();
        index.rebuild(&physics);
        let contacts = index.contacts(&physics);
        let mut worlds = [World::new(137), World::new(137)];
        let mut samples: [Vec<f64>; 2] = Default::default();
        for batch in 0usize..136 {
            for strategy in if batch.is_multiple_of(2) {
                [0, 1]
            } else {
                [1, 0]
            } {
                let world = &mut worlds[strategy];
                world.chunks = original.chunks.clone();
                // Resolve checkpoint COW before timing the search.
                for chunk in world.chunks.values_mut() {
                    black_box(chunk);
                }
                let start = Instant::now();
                for n in 0..96 {
                    let pos = [100.5 + (n % 56) as f32, 139.5];
                    black_box(if strategy == 0 {
                        deposit(world, &contacts, pos, 21, n as u64)
                    } else {
                        reference_deposit(world, &contacts, pos, 21, n as u64)
                    });
                }
                if batch >= 8 {
                    samples[strategy].push(start.elapsed().as_secs_f64() * 1e6 / 96.0);
                }
            }
            for (&key, chunk) in &worlds[0].chunks {
                assert_eq!(chunk.cells, worlds[1].chunks[&key].cells);
            }
        }
        for s in &mut samples {
            s.sort_by(f64::total_cmp);
        }
        println!(
            "deposit {}: ranked_us p50={:.3} p95={:.3}; reference_us p50={:.3} p95={:.3}",
            ["supported", "unsupported", "blocked"][mode],
            samples[0][64],
            samples[0][121],
            samples[1][64],
            samples[1][121]
        );
    }
}
impl<Q: SolidQuery> SolidQuery for Counted<'_, Q> {
    fn point_solid(&self, x: f32, y: f32) -> bool {
        self.inner.point_solid(x, y)
    }
    fn cell_overlap(&self, x: i32, y: i32) -> bool {
        self.cells.set(self.cells.get() + 1);
        self.inner.cell_overlap(x, y)
    }
}

#[test]
fn ranked_deposition_matches_exhaustive_positions_and_preserves_material() {
    use crate::{
        particle_contacts::ParticleIndex,
        physics::{BodyKind, Physics},
    };
    let mut calls = [0; 2];
    for seed in [23, 137, 8191] {
        let mut original = World::new(seed);
        for cy in 0..2 {
            for cx in 0..2 {
                let mut chunk = original.terrain.generate(cx, cy);
                chunk.cells.fill(0);
                original.chunks.insert((cx, cy), chunk);
            }
        }
        let noise = Noise(seed);
        for x in 0..256 {
            let top = 140 + (noise.hash(x, 0) % 4) as i32;
            for y in top..160 {
                original.set(x, y, 2);
            }
            for y in 111..139 {
                if noise.hash(x, y).is_multiple_of(17) {
                    original.set(x, y, 2);
                }
            }
            if x % 5 == 0 {
                original.set(x, 130, 16);
            }
        }
        let mut physics = Physics::new(10.0, 10.0);
        physics.spawn(BodyKind::Crate, 128.0, 135.0).unwrap();
        physics.spawn(BodyKind::Rock, 151.0, 137.0).unwrap();
        let mut index = ParticleIndex::default();
        index.rebuild(&physics);
        let contacts = index.contacts(&physics);
        let fast_query = Counted {
            inner: &contacts,
            cells: Cell::new(0),
        };
        let reference_query = Counted {
            inner: &contacts,
            cells: Cell::new(0),
        };
        let mut fast = World::new(seed);
        let mut reference = World::new(seed);
        for mat in [3, 4, 5, 7, 11, 17, 21] {
            fast.chunks = original.chunks.clone();
            reference.chunks = original.chunks.clone();
            let mass = |world: &World| {
                world
                    .chunks
                    .values()
                    .map(|c| c.cells.iter().filter(|&&m| m != 0).count())
                    .sum::<usize>()
            };
            let before = mass(&fast);
            let mut placed = 0;
            for n in 0..192 {
                let pos = if n % 6 == 0 {
                    [127.0 + ((n / 6) % 3) as f32 * 0.5, 127.5 + (n % 17) as f32]
                } else {
                    [
                        (noise.hash(n, 2) % 270) as f32 - 7.25,
                        112.125 + (noise.hash(n, 3) % 34) as f32,
                    ]
                };
                let tick = [0, 1, 60, i32::MAX as u64, u32::MAX as u64, u64::MAX][n as usize % 6];
                let result = deposit(&mut fast, &fast_query, pos, mat, tick);
                placed += usize::from(result);
                assert_eq!(
                    result,
                    reference_deposit(&mut reference, &reference_query, pos, mat, tick),
                    "seed={seed} mat={mat} n={n} pos={pos:?}"
                );
                for (&key, chunk) in &fast.chunks {
                    assert_eq!(
                        chunk.cells, reference.chunks[&key].cells,
                        "placement differs: seed={seed} mat={mat} n={n} chunk={key:?}"
                    );
                    assert_eq!(
                        chunk.collision_revision,
                        reference.chunks[&key].collision_revision
                    );
                }
            }
            assert_eq!(mass(&fast), before + placed, "deposition changed volume");
        }
        calls[0] += fast_query.cells.get();
        calls[1] += reference_query.cells.get();
    }
    println!(
        "deposit cell queries: ranked={} exhaustive={}",
        calls[0], calls[1]
    );
    assert!(calls[0] < calls[1], "query pruning did not reduce work");
}

fn reference_deposit(
    world: &mut World,
    physics: &impl SolidQuery,
    position: [f32; 2],
    mat: u8,
    tick: u64,
) -> bool {
    let [px, py] = position;
    let x = px.floor() as i32;
    let y = py.floor() as i32;
    let blocked = |xx: i32, yy: i32| world.solid(xx, yy) || physics.cell_overlap(xx, yy);
    let embedded = world
        .get(x, y)
        .is_some_and(crate::reactive_liquids::solid_material)
        || physics.cell_overlap(x, y);
    let noise = Noise(world.terrain.seed);
    let mut best = None;
    let mut score = f32::MAX;
    for dy in -5i32..=2 {
        for dx in -3i32..=3 {
            if embedded && dy > 0 {
                continue;
            }
            let xx = x + dx;
            let yy = y + dy;
            if world.get(xx, yy) != Some(0) || physics.cell_overlap(xx, yy) {
                continue;
            }
            let supported = blocked(xx, yy + 1);
            let bonded = mat == 7
                && [(-1, 0), (1, 0), (0, -1)]
                    .iter()
                    .filter(|&&(a, b)| {
                        world
                            .get(xx + a, yy + b)
                            .is_some_and(|m| matches!(m, 1 | 2 | 6 | 10))
                    })
                    .count()
                    >= 2;
            if !supported && !bonded {
                continue;
            }
            // A deposited cell must satisfy the same repose rule as the next
            // cellular tick; otherwise it turns into a grain and deposits forever.
            if mat != 7 && downhill(world, physics, xx, yy, mat, false, 1).is_some() {
                continue;
            }
            let steps = ((dx.abs() + dy.abs()) * 2).max(1);
            let mut reachable = true;
            let mut escaped = !embedded;
            for n in 1..steps {
                let t = n as f32 / steps as f32;
                let a = (px + (xx as f32 + 0.5 - px) * t).floor() as i32;
                let b = (py + (yy as f32 + 0.5 - py) * t).floor() as i32;
                if blocked(a, b) {
                    if escaped {
                        reachable = false;
                        break;
                    }
                } else {
                    escaped = true;
                }
            }
            if !reachable {
                continue;
            }
            let value = dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25
                + (noise.hash(xx, yy ^ (tick as i32)) % 101) as f32 * 0.001;
            if value < score {
                score = value;
                best = Some((xx, yy));
            }
        }
    }
    if let Some((x, y)) = best {
        world.set(x, y, mat)
    } else {
        false
    }
}
