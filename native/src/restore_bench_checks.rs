use super::*;
use std::time::Instant;

#[test]
#[ignore = "CPU restore diagnostic; needs STRATA_RESTORE_FIXTURE; run in release"]
fn benchmark_contact_restore() {
    let path = std::env::var("STRATA_RESTORE_FIXTURE").unwrap();
    let snapshot = Snapshot::read(Path::new(&path)).unwrap();
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    let mut samples: [Vec<[f64; 3]>; 2] = Default::default();
    for run in 0usize..40 {
        for strategy in if run.is_multiple_of(2) {
            [0, 1]
        } else {
            [1, 0]
        } {
            let checkpoint: Snapshot = serde_json::from_slice(&bytes).unwrap();
            let start = Instant::now();
            let mut s = checkpoint.restore_with_contacts(strategy == 1).unwrap();
            let restore = start.elapsed().as_secs_f64() * 1000.0;
            s.free_camera = true;
            s.camera = [0.0; 2];
            s.weather.enabled = false;
            s.snow.enabled = false;
            s.wind = 0.0;
            let start = Instant::now();
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            let step = start.elapsed().as_secs_f64() * 1000.0;
            if run >= 8 {
                samples[strategy].push([restore, step, restore + step]);
            }
            std::hint::black_box(s);
        }
    }
    for (strategy, rows) in samples.iter_mut().enumerate() {
        for (column, name) in ["restore", "first_tick", "combined"].iter().enumerate() {
            rows.sort_by(|a, b| a[column].total_cmp(&b[column]));
            println!(
                "restore {} {name}: p50={:.3} p95={:.3} ms",
                ["reference cold", "initialized contacts"][strategy],
                rows[16][column],
                rows[30][column]
            );
        }
    }
    let s = Snapshot::read(Path::new(&path)).unwrap().restore().unwrap();
    let mut capture: [Vec<f64>; 2] = Default::default();
    for run in 0usize..72 {
        for strategy in if run.is_multiple_of(2) {
            [0, 1]
        } else {
            [1, 0]
        } {
            let start = Instant::now();
            let props = if strategy == 0 {
                s.physics.saved_props()
            } else {
                s.physics.saved_props_for_snapshot(&s.world)
            };
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            std::hint::black_box(props);
            if run >= 8 {
                capture[strategy].push(elapsed);
            }
        }
    }
    for (i, samples) in capture.iter_mut().enumerate() {
        samples.sort_by(f64::total_cmp);
        println!(
            "capture body records {}: p50={:.3} p95={:.3} ms",
            ["raw", "support validated"][i],
            samples[32],
            samples[60]
        );
    }
}
