//! CPU field-query benchmark; intentionally separate from GPU/frame timing.
use anyhow::Result;
use std::{hint::black_box, time::Instant};
use strata_native::engine::{
    fields::{Channel, Fields, RadialSource},
    material::FieldResponse,
};
pub fn run() -> Result<()> {
    let points: Vec<_> = (0..32768)
        .map(|i| [(i % 256) as f32 * 4.0, (i / 256) as f32 * 4.0])
        .collect();
    for (name, sources, response) in [
        ("empty", vec![], FieldResponse::default()),
        (
            "128 distributed",
            (0..128)
                .map(|i| RadialSource {
                    id: i + 1,
                    position: [(i % 16) as f32 * 64.0, (i / 16) as f32 * 64.0],
                    radius: 70.0,
                    core_radius: 8.0,
                    strength: 120.0,
                    channel: Channel::Acceleration,
                    owner: None,
                })
                .collect(),
            FieldResponse::default(),
        ),
        (
            "128 overlapping",
            (0..128)
                .map(|i| RadialSource {
                    id: i + 1,
                    position: [500.0, 250.0],
                    radius: 256.0,
                    core_radius: 8.0,
                    strength: 10.0,
                    channel: Channel::Acceleration,
                    owner: None,
                })
                .collect(),
            FieldResponse::default(),
        ),
        (
            "128 irrelevant magnets",
            (0..128)
                .map(|i| RadialSource {
                    id: i + 1,
                    position: [500.0, 250.0],
                    radius: 256.0,
                    core_radius: 8.0,
                    strength: 10.0,
                    channel: Channel::Magnetic,
                    owner: None,
                })
                .collect(),
            FieldResponse::default(),
        ),
    ] {
        let mut fields = Fields::default();
        fields.replace(sources)?;
        let mut indexed = Vec::new();
        let mut full = Vec::new();
        let count: usize = points
            .iter()
            .map(|&p| fields.candidate_count(p, response))
            .sum();
        let mut checksum = [0.0f64; 2];
        let reference = |p: [f32; 2]| {
            let mut sum = [0.0f32; 2];
            for &source in black_box(fields.sources()) {
                let q = source.sample(black_box(p), response, None);
                sum[0] += q[0];
                sum[1] += q[1];
            }
            let length = sum[0].hypot(sum[1]);
            if length > 6000.0 {
                sum[0] *= 6000.0 / length;
                sum[1] *= 6000.0 / length;
            }
            sum
        };
        // Correctness checks are outside timed loops, for both implementations.
        let mut max_error = 0.0f32;
        for &p in &points {
            let actual = fields.acceleration(p, response, None);
            let expected = reference(p);
            for axis in 0..2 {
                let error = (actual[axis] - expected[axis]).abs();
                max_error = max_error.max(error);
                anyhow::ensure!(
                    error <= 0.001 + expected[axis].abs() * 0.00001,
                    "field compilation differs from full reference"
                );
            }
        }
        for pass in 0..9 {
            let start = Instant::now();
            let mut a = [0.0f64; 2];
            for &p in &points {
                let q = black_box(&fields).acceleration(black_box(p), black_box(response), None);
                a[0] += q[0] as f64;
                a[1] += q[1] as f64;
            }
            indexed.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            let mut b = [0.0f64; 2];
            for &p in &points {
                let q = reference(p);
                b[0] += q[0] as f64;
                b[1] += q[1] as f64;
            }
            full.push(start.elapsed().as_secs_f64() * 1000.0);
            black_box(b);
            if pass == 8 {
                checksum = a;
            }
        }
        indexed.sort_by(f64::total_cmp);
        full.sort_by(f64::total_cmp);
        println!(
            "FIELD {name}: 32768 queries, median {:.3} ms / full scan {:.3} ms; candidates mean {:.2}; kernels {}; bins/entries {:?}; max error {:.6}; checksum {:?}",
            indexed[4],
            full[4],
            count as f64 / points.len() as f64,
            fields.compiled_count(),
            fields.index_size(),
            max_error,
            checksum
        );
    }
    flow_bench(&points)
}

fn flow_bench(points: &[[f32; 2]]) -> Result<()> {
    use strata_native::engine::flows::{FlowSample, FlowSource, Flows};
    for (name, sources) in [
        ("empty", vec![]),
        (
            "128 distributed",
            (0..128)
                .map(|i| FlowSource {
                    id: i + 1,
                    position: [(i % 16) as f32 * 64.0, (i / 16) as f32 * 64.0],
                    radius: 70.0,
                    velocity: [120.0, -30.0],
                    influence: 1.0,
                    owner: None,
                })
                .collect(),
        ),
        (
            "128 coincident",
            (0..128)
                .map(|i| FlowSource {
                    id: i + 1,
                    position: [500.0, 250.0],
                    radius: 256.0,
                    velocity: [120.0, (i % 3) as f32 * 20.0],
                    influence: 1.0,
                    owner: None,
                })
                .collect(),
        ),
    ] {
        let mut flows = Flows::default();
        flows.replace(sources)?;
        let reference = |p: [f32; 2]| {
            let mut sum = [0.0; 2];
            let mut weight = 0.0;
            for s in black_box(flows.sources()) {
                let dx = p[0] - s.position[0];
                let dy = p[1] - s.position[1];
                let edge = 1.0 - (dx * dx + dy * dy) / (s.radius * s.radius);
                if edge > 0.0 {
                    let w = edge * edge * s.influence;
                    weight += w;
                    sum[0] += w * s.velocity[0];
                    sum[1] += w * s.velocity[1];
                }
            }
            if weight > 0.0 {
                FlowSample {
                    velocity: [sum[0] / weight, sum[1] / weight],
                    coverage: weight.min(1.0),
                }
            } else {
                FlowSample::default()
            }
        };
        let mut max_error = 0.0f32;
        for &p in points {
            let a = flows.sample(p, None);
            let b = reference(p);
            for (x, y) in a
                .velocity
                .into_iter()
                .chain([a.coverage])
                .zip(b.velocity.into_iter().chain([b.coverage]))
            {
                let error = (x - y).abs();
                max_error = max_error.max(error);
                anyhow::ensure!(
                    error <= 0.001 + y.abs() * 0.00001,
                    "flow compilation differs from reference"
                );
            }
        }
        let mut indexed = Vec::new();
        let mut full = Vec::new();
        for _ in 0..9 {
            let start = Instant::now();
            for &p in points {
                black_box(
                    black_box(&flows)
                        .sample(black_box(p), None)
                        .delta_velocity([20.0, 0.0], 10.0 / 60.0),
                );
            }
            indexed.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            for &p in points {
                black_box(reference(black_box(p)).delta_velocity([20.0, 0.0], 10.0 / 60.0));
            }
            full.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        indexed.sort_by(f64::total_cmp);
        full.sort_by(f64::total_cmp);
        println!(
            "FLOW {name}: {} queries + drag; median {:.3} ms / full scan {:.3} ms; kernels {}; max error {:.6}",
            points.len(),
            indexed[4],
            full[4],
            flows.compiled_count(),
            max_error
        );
    }
    Ok(())
}

/// Synthetic CPU load: 32 coincident standing rigs, no GPU/Rapier integration.
pub fn skeletons() -> Result<()> {
    use strata_native::{
        fracture::{Raster, Voxel},
        physics::Physics,
    };
    let mut v = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            v.push(Voxel { x, y, mat: 14 });
        }
    }
    let raster = Raster::from_full_voxels(&v).unwrap();
    println!(
        "SKELETON FIELD BENCH · 32 overlapping rigs · CPU skeleton/contact/skin step · no GPU/Rapier integration · 300 measured ticks"
    );
    for n in [0, 1, 128] {
        for active in [false, true] {
            let mut p = Physics::new(20.0, 20.0);
            for _ in 0..32 {
                p.make_tree(raster.clone(), [100.0, 270.0], false).unwrap();
            }
            p.fields.replace(
                (1..=n)
                    .map(|id| RadialSource {
                        id,
                        position: [
                            200.5 + (id % 16) as f32 * 3.0,
                            160.5 + (id / 16) as f32 * 3.0,
                        ],
                        radius: 400.0,
                        core_radius: 8.0,
                        strength: 120.0 / n as f32,
                        channel: Channel::Acceleration,
                        owner: None,
                    })
                    .collect(),
            )?;
            let warm = if active { 120 } else { 1800 };
            for tick in 0..warm {
                p.step_skeletons([0.0; 2], tick, if active { 250.0 } else { 0.0 }, &[]);
            }
            let before = p
                .props
                .iter()
                .map(|p| {
                    let s = p.skeleton.as_ref().unwrap();
                    (s.field_queries(), s.load_rebuilds())
                })
                .fold((0, 0), |(a, b), (c, d)| (a + c, b + d));
            let mut times = Vec::with_capacity(300);
            for tick in warm..warm + 300 {
                let start = Instant::now();
                p.step_skeletons(
                    black_box([0.0; 2]),
                    black_box(tick),
                    if active { 250.0 } else { 0.0 },
                    &[],
                );
                black_box(&p);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let after = p
                .props
                .iter()
                .map(|p| {
                    let s = p.skeleton.as_ref().unwrap();
                    (s.field_queries(), s.load_rebuilds())
                })
                .fold((0, 0), |(a, b), (c, d)| (a + c, b + d));
            let queries = after.0 - before.0;
            let rebuilds = after.1 - before.1;
            if !active {
                anyhow::ensure!(queries == 0 && rebuilds == 0, "rest cache churned");
            }
            if active && n > 0 {
                anyhow::ensure!(
                    queries > 0 && rebuilds > 0,
                    "active benchmark had no bone movement"
                );
            }
            times.sort_by(f64::total_cmp);
            println!(
                "sources={n:3} {} · p50 {:.3}ms · p95 {:.3}ms · p99 {:.3}ms · max {:.3}ms · queries={queries} rebuilds={rebuilds} · bones={}",
                if active { "active" } else { "rest" },
                times[149],
                times[284],
                times[296],
                times[299],
                p.props[0].skeleton.as_ref().unwrap().bones.len()
            );
        }
    }
    Ok(())
}
