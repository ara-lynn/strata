//! CPU rain/forecast adapter timings; GPU shader execution is intentionally excluded.
use anyhow::{Result, ensure};
use strata_native::{
    engine::{
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::{FlowSource, Flows},
    },
    rain_surface::NO_STOP,
    weather::Weather,
    world::World,
};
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
    let drops=(0..1200).map(|i|serde_json::json!({"x":80.0+(i%40) as f32*6.0,"y":70.0+(i/40) as f32*5.0,"vx":0.0,"vy":20.0,"life":3.0})).collect::<Vec<_>>();
    let initial: Weather =
        serde_json::from_value(serde_json::json!({"enabled":false,"drops":drops}))?;
    println!(
        "WEATHER FORCES CPU: seed 137; 1200 drops; 30 warmup + 200 samples x 8 ticks; reset outside timing; no GPU; forecast-cache mode uses synthetic dry feedback"
    );
    for mode in [
        "legacy",
        "empty",
        "remote",
        "128 flows",
        "128 radial",
        "128 both",
        "forecast cache",
    ] {
        let mut fields = Fields::default();
        let mut flows = Flows::default();
        if mode == "remote"
            || mode.contains("flows")
            || mode.contains("both")
            || mode == "forecast cache"
        {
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
        for c in world.chunks.values_mut() {
            c.water_on_gpu = mode == "forecast cache";
        }
        let mut times = Vec::new();
        let mut queries = [0; 2];
        let mut max_probes = 0;
        for n in 0..230 {
            let mut r = initial.clone();
            let mut pours = vec![];
            let start = std::time::Instant::now();
            for tick in 1..=8 {
                if mode == "legacy" {
                    r.step(&world, [0.0; 2], tick, 0.0, &mut pours);
                } else {
                    r.step_with_forces(
                        &world,
                        |_, _| false,
                        [0.0; 2],
                        (tick, 0.0),
                        &mut pours,
                        Some(ForceSources {
                            fields: &fields,
                            flows: &flows,
                        }),
                    );
                }
                if mode == "forecast cache" {
                    for i in 0..r.surface.probes.len() {
                        let request = r.surface.probes[i];
                        r.surface
                            .feedback_sweep(request, false, [0.0; 2], NO_STOP, tick);
                    }
                }
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / 8.0;
            ensure!(
                r.drops.len() == 1200 && pours.is_empty(),
                "benchmark dropped water"
            );
            if n >= 30 {
                times.push(ms);
                for (max, count) in queries.iter_mut().zip(r.surface.force_queries) {
                    *max = (*max).max(count);
                }
                max_probes = max_probes.max(r.surface.probes.len());
            }
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{mode}: p50 {:.4} p95 {:.4} max {:.4} ms/tick; max radial/flow queries {queries:?}, probes {max_probes}; 1200 retained drops",
            times[99], times[189], times[199]
        );
    }
    Ok(())
}
