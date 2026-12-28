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
    Ok(())
}
