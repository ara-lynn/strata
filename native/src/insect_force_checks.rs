//! CPU-only, bounded flight workload. Resetting/cloning stays outside timing.
use anyhow::{Result, ensure};
use strata_native::{
    engine::{
        fields::{Channel, Fields, RadialSource},
        flows::{FlowSource, Flows},
    },
    insects::{FlightForces, Insects, Kind, MAX_INSECTS},
    particle_contacts::SolidQuery,
    world::World,
};
struct Air;
impl SolidQuery for Air {
    fn point_solid(&self, _: f32, _: f32) -> bool {
        false
    }
}
pub fn bench() -> Result<()> {
    let mut world = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = world.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            world.chunks.insert((x, y), c);
        }
    }
    let mut initial = Insects::default();
    for i in 0..MAX_INSECTS {
        initial.spawn(
            if i % 2 == 0 { Kind::Fly } else { Kind::Firefly },
            [80.0 + (i % 32) as f32 * 7.5, 70.0 + (i / 32) as f32 * 5.0],
        );
    }
    println!(
        "INSECT FORCES CPU: seed 137; 1024 active; 30 warmup + 200 samples of 8 fixed ticks; reset outside timing; no renderer/GPU"
    );
    for mode in [
        "legacy",
        "empty",
        "remote",
        "128 flows",
        "128 radial",
        "128 both",
    ] {
        let mut fields = Fields::default();
        let mut flows = Flows::default();
        if mode == "remote" || mode.contains("flows") || mode.contains("both") {
            flows.replace(
                (0..128)
                    .map(|i| FlowSource {
                        id: i + 1,
                        position: [
                            if mode == "remote" { 4000.0 } else { 40.0 } + (i % 16) as f32 * 20.0,
                            50.0 + (i / 16) as f32 * 24.0,
                        ],
                        radius: 256.0,
                        velocity: [120.0, 10.0],
                        influence: 1.0,
                        owner: None,
                    })
                    .collect(),
            )?;
        }
        if mode == "remote" || mode.contains("radial") || mode.contains("both") {
            fields.replace(
                (0..128)
                    .map(|i| RadialSource {
                        id: i + 1,
                        position: [
                            if mode == "remote" { 4000.0 } else { 40.0 } + (i % 16) as f32 * 20.0,
                            50.0 + (i / 16) as f32 * 24.0,
                        ],
                        radius: 256.0,
                        core_radius: 4.0,
                        strength: 60.0,
                        channel: Channel::Acceleration,
                        owner: None,
                    })
                    .collect(),
            )?;
        }
        let mut times = Vec::new();
        let mut queries = [0; 2];
        for sample in 0..230 {
            let mut bugs = initial.clone();
            let start = std::time::Instant::now();
            for _ in 0..8 {
                if mode == "legacy" {
                    bugs.step(&world, &Air, None, [0.0; 2], 0.0, 1.0 / 60.0);
                } else {
                    bugs.step_with_forces(
                        &world,
                        &Air,
                        None,
                        [0.0; 2],
                        (0.0, 1.0 / 60.0),
                        Some(FlightForces {
                            fields: &fields,
                            flows: &flows,
                        }),
                    );
                }
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / 8.0;
            if sample >= 30 {
                times.push(ms);
                for (max, n) in queries.iter_mut().zip(bugs.force_queries) {
                    *max = (*max).max(n);
                }
            }
            ensure!(
                bugs.entities.iter().all(|e| e.visible([0.0; 2], 48.0)),
                "benchmark lost active insects"
            );
            ensure!(bugs.valid(), "flight produced invalid state");
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{mode}: p50 {:.4} p95 {:.4} max {:.4} ms/tick; max radial/flow queries {queries:?}; 1024 active",
            times[99], times[189], times[199]
        );
    }
    Ok(())
}
