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
    for mode in 0..4 {
        let mut original = World::new(137);
        for cy in 0..2 {
            for cx in 0..2 {
                let mut chunk = original.terrain.generate(cx, cy);
                chunk.cells.fill(0);
                original.chunks.insert((cx, cy), chunk);
            }
        }
        if mode == 0 || mode == 2 {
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
        if mode == 3 {
            physics.spawn(BodyKind::Beam, 128.0, 155.0).unwrap();
        }
        let mut index = ParticleIndex::default();
        index.rebuild(&physics);
        let contacts = index.contacts(&physics);
        let mut worlds = [World::new(137), World::new(137), World::new(137)];
        let mut samples: [Vec<f64>; 3] = Default::default();
        for batch in 0usize..136 {
            for strategy in if batch.is_multiple_of(2) {
                [0, 1, 2]
            } else {
                [2, 1, 0]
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
                    black_box(match strategy {
                        0 => deposit_search(world, &contacts, pos, 21, n as u64),
                        1 => previous_ranked_deposit(world, &contacts, pos, 21, n as u64),
                        _ => reference_deposit(world, &contacts, pos, 21, n as u64),
                    });
                }
                if batch >= 8 {
                    samples[strategy].push(start.elapsed().as_secs_f64() * 1e6 / 96.0);
                }
            }
            for (&key, chunk) in &worlds[0].chunks {
                for world in &worlds[1..] {
                    assert_eq!(chunk.cells, world.chunks[&key].cells);
                }
            }
        }
        for s in &mut samples {
            s.sort_by(f64::total_cmp);
        }
        for (strategy, sample) in samples.iter().enumerate() {
            println!(
                "deposit {} {}: p50={:.3} p95={:.3} us/attempt",
                [
                    "supported",
                    "unsupported",
                    "blocked",
                    "nearby false-positive"
                ][mode],
                ["memoized", "previous ranked", "exhaustive"][strategy],
                sample[64],
                sample[121]
            );
        }
    }
}
impl<Q: SolidQuery> SolidQuery for Counted<'_, Q> {
    fn may_overlap_cells(&self, min: [i32; 2], max: [i32; 2]) -> bool {
        self.inner.may_overlap_cells(min, max)
    }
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

// Frozen ranked implementation from 2d3709d for paired diagnostics.
fn previous_ranked_deposit(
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
    let mut minimum = crate::engine::ranked_search::Minimum::new();
    for dy in (-5i32..=2).rev() {
        if embedded && dy > 0 {
            continue;
        }
        for dx in [0i32, -1, 1, -2, 2, -3, 3] {
            let ordinal = ((dy + 5) * 7 + dx + 3) as usize;
            // No incumbent means no pruning: defer ranking until a valid site exists.
            let pending = if minimum.is_empty() {
                None
            } else {
                let base = dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25;
                if !minimum.can_improve(base, ordinal) {
                    continue;
                }
                let value =
                    base + (noise.hash(x + dx, (y + dy) ^ tick as i32) % 101) as f32 * 0.001;
                if !minimum.can_improve(value, ordinal) {
                    continue;
                }
                Some(value)
            };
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
            let value = pending.unwrap_or_else(|| {
                dx.abs() as f32 * 0.9 + dy.abs() as f32 * 0.35 - dy as f32 * 1.25
                    + (noise.hash(xx, yy ^ tick as i32) % 101) as f32 * 0.001
            });
            minimum.offer(value, ordinal, (xx, yy));
        }
    }
    let best = minimum.get();
    if let Some((x, y)) = best {
        world.set(x, y, mat)
    } else {
        false
    }
}

thread_local! { static ATTEMPTS: Cell<Option<[u64;3]>> = const { Cell::new(None) }; }
pub(super) fn observe_attempt(
    world: &World,
    physics: &impl SolidQuery,
    position: [f32; 2],
    placed: bool,
) {
    ATTEMPTS.with(|stats| {
        if let Some(mut n) = stats.get() {
            n[0] += 1;
            n[1] += u64::from(!placed);
            if !placed
                && no_support_in_window(
                    world,
                    physics,
                    position[0].floor() as i32,
                    position[1].floor() as i32,
                )
            {
                n[2] += 1;
            }
            stats.set(Some(n));
        }
    });
}

#[test]
fn unsupported_window_skips_queries_but_unknown_and_missing_cells_stay_conservative() {
    struct Empty {
        known: bool,
        calls: Cell<usize>,
    }
    impl SolidQuery for Empty {
        fn point_solid(&self, _x: f32, _y: f32) -> bool {
            false
        }
        fn cell_overlap(&self, _x: i32, _y: i32) -> bool {
            self.calls.set(self.calls.get() + 1);
            false
        }
        fn may_overlap_cells(&self, _min: [i32; 2], _max: [i32; 2]) -> bool {
            !self.known
        }
    }
    let mut world = World::new(137);
    let mut c = world.terrain.generate(0, 0);
    c.cells.fill(0);
    world.chunks.insert((0, 0), c);
    for known in [true, false] {
        let q = Empty {
            known,
            calls: Cell::new(0),
        };
        for mat in [3, 4, 5, 7, 11, 17, 21] {
            assert!(!deposit(&mut world, &q, [60.5, 60.5], mat, 0));
        }
        if known {
            assert_eq!(q.calls.get(), 0);
        } else {
            assert!(q.calls.get() > 0);
        }
        for pos in [[0.5, 0.5], [125.5, 125.5], [127.5, 127.5], [-0.5, 126.5]] {
            for mat in [3, 7, 21] {
                let mut control = World::new(137);
                control.chunks = world.chunks.clone();
                assert_eq!(
                    deposit(&mut world, &q, pos, mat, 99),
                    reference_deposit(&mut control, &q, pos, mat, 99)
                );
                for (key, c) in &world.chunks {
                    assert_eq!(c.cells, control.chunks[key].cells);
                }
            }
        }
    }
}

#[test]
#[ignore = "counts actual Simulation deposition calls; CPU diagnostic, not a timing benchmark"]
fn profile_simulation_deposition_outcomes() {
    use crate::{
        physics::{BodyKind, Physics},
        simulation::{Grain, Simulation},
    };
    for rocky in [false, true] {
        let mut s = Simulation::new(137);
        s.camera = [0.0; 2];
        s.free_camera = true;
        s.weather.enabled = false;
        s.snow.enabled = false;
        s.wind = 0.0;
        s.physics = Physics::new(20.0, 220.0);
        s.world.chunks.clear();
        for cy in 0..3 {
            for cx in 0..4 {
                let mut c = s.world.terrain.generate(cx, cy);
                c.cells.fill(0);
                c.background.fill(0);
                c.anchors.fill(0);
                c.water.fill(0.0);
                s.world.chunks.insert((cx, cy), c);
            }
        }
        for y in 260..300 {
            for x in 0..512 {
                s.world.set(x, y, 2);
            }
        }
        if rocky {
            let id = s.physics.spawn(BodyKind::Rock, 200.0, 225.0).unwrap();
            let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
            s.physics.scene.bodies[h].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
        }
        for i in 0..12000 {
            s.grains.push(Grain {
                x: 30.5 + (i % 340) as f32,
                y: 20.5 + (i / 340) as f32,
                vx: 0.0,
                vy: 0.0,
                mat: 21,
                seed: i + 1,
                color: 0,
                ember: 0.0,
                burning: 0.0,
            });
        }
        ATTEMPTS.with(|n| n.set(Some([0; 3])));
        for _ in 0..240 {
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        }
        let counts = ATTEMPTS.with(|n| n.replace(None).unwrap());
        println!(
            "DEPOSIT PROFILE {}: ticks=240 initial_grains=12000 attempts={} failed={} proven_empty={} remaining_grains={}",
            if rocky { "boulder" } else { "flat floor" },
            counts[0],
            counts[1],
            counts[2],
            s.grains.len()
        );
        assert!(counts[0] > 0);
    }
}

// Diagnostic classification only, not part of production or timing paths.
fn no_support_in_window(world: &World, physics: &impl SolidQuery, x: i32, y: i32) -> bool {
    if physics.may_overlap_cells([x - 4, y - 6], [x + 4, y + 3]) {
        return false;
    }
    let mut row = [0; 9];
    (y - 6..=y + 3).all(|yy| {
        world.material_row(x - 4, yy, &mut row, 2);
        !row.into_iter().any(crate::reactive_liquids::solid_material)
    })
}
