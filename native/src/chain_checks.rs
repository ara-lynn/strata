//! Finite CPU/Metal acceptance and cost checks for material-driven chains.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    engine::{
        fields::{Channel, Fields, ForceSources, RadialSource},
        flows::{FlowSource, Flows},
    },
    flexible::{FlexibleBody, Vegetation},
    physics::Physics,
    simulation::{Player, Simulation},
    world::World,
};
fn radial(id: u32, n: u32) -> RadialSource {
    RadialSource {
        id,
        position: [
            180.5 + (id % 16) as f32 * 2.0,
            90.5 + (id / 16) as f32 * 2.0,
        ],
        radius: 400.0,
        core_radius: 8.0,
        strength: 300.0 / n as f32,
        channel: Channel::Acceleration,
        owner: None,
    }
}
fn flow(id: u32, n: u32) -> FlowSource {
    FlowSource {
        id,
        position: [
            180.5 + (id % 16) as f32 * 2.0,
            90.5 + (id / 16) as f32 * 2.0,
        ],
        radius: 400.0,
        velocity: [30.0, 0.0],
        influence: 1.0 / n as f32,
        owner: None,
    }
}
fn clear(w: &mut World) {
    w.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.anchors.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((x, y), c);
        }
    }
}
pub fn run() -> Result<()> {
    render_check(false)
}
pub fn rest() -> Result<()> {
    render_check(true)
}
fn render_check(check_rest: bool) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for mode in ["attract", "repel", "flow"] {
        let mut s = Simulation::new(137);
        s.physics = Physics::new(40.0, 250.0);
        s.camera = [0.0; 2];
        s.free_camera = true;
        s.night = false;
        s.weather.enabled = false;
        s.wind = 0.0;
        s.map_metadata.far_plan.generated = true;
        s.map_metadata.far_plan.ground = Some(Default::default());
        clear(&mut s.world);
        for x in 90..330 {
            s.world.set(x, 79, 2);
        }
        for x in 0..512 {
            for y in 280..300 {
                s.world.set(x, y, 10);
            }
        }
        let player = Player {
            x: 40.0,
            y: 250.0,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        };
        for (x, length) in [(120.0, 18), (220.0, 12), (300.0, 16)] {
            s.vegetation
                .chains
                .push(FlexibleBody::vine(x, 80.0, length));
        }
        for tick in 0..480 {
            s.vegetation.step(&s.world, &player, s.camera, tick, 0.0);
        }
        gpu.reset_world(0);
        let before = capture::read_frame(&mut gpu, &mut s, [380.0, 250.0])?;
        if mode == "flow" {
            s.physics.flows.replace(vec![FlowSource {
                velocity: [120.0, 0.0],
                position: [220.0, 110.0],
                ..flow(1, 1)
            }])?;
        } else {
            s.physics.fields.replace(vec![RadialSource {
                position: [
                    350.0,
                    if check_rest && mode == "repel" {
                        -60.0
                    } else {
                        130.0
                    },
                ],
                strength: if mode == "attract" { 600.0 } else { -600.0 },
                ..radial(1, 1)
            }])?;
        }
        for tick in 480..960 {
            s.vegetation.step_with_forces(
                &s.world,
                &player,
                s.camera,
                tick,
                0.0,
                ForceSources {
                    fields: &s.physics.fields,
                    flows: &s.physics.flows,
                },
            );
        }
        ensure!(s.vegetation.valid(), "nonfinite chain");
        for (c, x) in s.vegetation.chains.iter().zip([120.0, 220.0, 300.0]) {
            ensure!(c.nodes[0].position == [x, 80.0], "lost vine anchor");
        }
        let after = capture::read_frame(&mut gpu, &mut s, [380.0, 250.0])?;
        let changed = before
            .as_chunks::<3>()
            .0
            .iter()
            .zip(after.as_chunks::<3>().0)
            .filter(|(a, b)| a != b)
            .count();
        ensure!(changed > 100, "no visible {mode} response: {changed}");
        capture::write_ppm(
            &format!("/tmp/strata-chain-{mode}-before.ppm"),
            800,
            600,
            &before,
        )?;
        capture::write_ppm(
            &format!("/tmp/strata-chain-{mode}-after.ppm"),
            800,
            600,
            &after,
        )?;
        if check_rest {
            // Different lengths converge at different rates; wait for the actual gate.
            let mut rest_tick = 960;
            while rest_tick < 6000 && !s.vegetation.chains.iter().all(FlexibleBody::is_sleeping) {
                s.vegetation.step_with_forces(
                    &s.world,
                    &player,
                    s.camera,
                    rest_tick,
                    0.0,
                    ForceSources {
                        fields: &s.physics.fields,
                        flows: &s.physics.flows,
                    },
                );
                rest_tick += 1;
            }
            ensure!(
                s.vegetation.chains.iter().all(FlexibleBody::is_sleeping),
                "{mode} chains did not sleep by {rest_tick}"
            );
            let frozen = capture::read_frame(&mut gpu, &mut s, [380.0, 250.0])?;
            let counts: Vec<_> = s
                .vegetation
                .chains
                .iter()
                .map(|c| (c.field_queries(), c.flow_queries(), c.simulated_steps()))
                .collect();
            for tick in rest_tick..rest_tick + 120 {
                s.vegetation.step_with_forces(
                    &s.world,
                    &player,
                    s.camera,
                    tick,
                    0.0,
                    ForceSources {
                        fields: &s.physics.fields,
                        flows: &s.physics.flows,
                    },
                );
            }
            ensure!(
                counts
                    == s.vegetation
                        .chains
                        .iter()
                        .map(|c| (c.field_queries(), c.flow_queries(), c.simulated_steps()))
                        .collect::<Vec<_>>(),
                "sleep churn"
            );
            ensure!(
                frozen == capture::read_frame(&mut gpu, &mut s, [380.0, 250.0])?,
                "sleep changed rendered pixels"
            );
            s.vegetation.blast(220.0, 110.0, 70.0);
            for tick in rest_tick + 120..rest_tick + 150 {
                s.vegetation.step_with_forces(
                    &s.world,
                    &player,
                    s.camera,
                    tick,
                    0.0,
                    ForceSources {
                        fields: &s.physics.fields,
                        flows: &s.physics.flows,
                    },
                );
            }
            let awake = capture::read_frame(&mut gpu, &mut s, [380.0, 250.0])?;
            let changed = frozen.iter().zip(&awake).filter(|(a, b)| a != b).count();
            ensure!(changed > 50, "blast did not visibly wake {mode} vines");
            println!(
                "GPU CHAIN REST {mode} PASS: settled tick {rest_tick} · exact frozen frame · zero physics/queries for 120 ticks · blast wake {changed} changed RGB components"
            );
        }
        println!(
            "GPU CHAIN {mode} PASS: {changed} changed RGB pixels · fixed roots · finite nodes · lit one-pixel stems/leaves"
        );
    }
    Ok(())
}
pub fn bench() -> Result<()> {
    use std::{hint::black_box, time::Instant};
    let reference = std::env::args().any(|a| a == "--reference-chain-rest");
    let mut w = World::new(137);
    clear(&mut w);
    w.set(100, 59, 2);
    let player = Player {
        x: 350.0,
        y: 220.0,
        vx: 0.0,
        vy: 0.0,
        grounded: false,
    };
    println!(
        "CHAIN FORCE BENCH · 128 overlapping vines ×17 nodes · CPU vegetation/constraint/contact step · no GPU/Rapier · 300 measured ticks"
    );
    for n in [0, 1, 128] {
        for active in [false, true] {
            let mut fields = Fields::default();
            let mut flows = Flows::default();
            fields.replace((1..=n).map(|id| radial(id, n)).collect())?;
            flows.replace((1..=n).map(|id| flow(id, n)).collect())?;
            let mut v = Vegetation::default();
            for _ in 0..128 {
                v.chains.push(FlexibleBody::vine(100.0, 60.0, 16));
            }
            let step = |v: &mut Vegetation, tick: u64| {
                let sources = ForceSources {
                    fields: &fields,
                    flows: &flows,
                };
                if reference {
                    v.step_reference(
                        &w,
                        &player,
                        [0.0; 2],
                        tick,
                        if active { 15.0 } else { 0.0 },
                        sources,
                    );
                } else {
                    v.step_with_forces(
                        &w,
                        &player,
                        [0.0; 2],
                        tick,
                        if active { 15.0 } else { 0.0 },
                        sources,
                    );
                }
            };
            let warm = if active { 120 } else { 1800 };
            for tick in 0..warm {
                step(&mut v, tick);
            }
            let counts = |v: &Vegetation| {
                v.chains
                    .iter()
                    .map(|c| {
                        (
                            c.field_queries(),
                            c.flow_queries(),
                            c.simulated_steps(),
                            c.sleeping_steps(),
                        )
                    })
                    .fold((0, 0, 0, 0), |(a, b, e, f), (c, d, g, h)| {
                        (a + c, b + d, e + g, f + h)
                    })
            };
            let before = counts(&v);
            let mut times = Vec::with_capacity(300);
            for tick in warm..warm + 300 {
                let start = Instant::now();
                step(black_box(&mut v), black_box(tick));
                black_box(&v);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let after = counts(&v);
            ensure!(v.valid(), "benchmark invalid chain");
            if !reference && !active {
                ensure!(
                    after.0 == before.0 && after.1 == before.1 && after.2 == before.2,
                    "calm physics did not stop"
                );
            }
            if reference || active {
                ensure!(after.3 == before.3, "reference/wind unexpectedly slept");
            }
            println!(
                "reference={reference} sleeping={} simulated={} skipped={}",
                v.chains.iter().filter(|c| c.is_sleeping()).count(),
                after.2 - before.2,
                after.3 - before.3
            );

            times.sort_by(f64::total_cmp);
            let max_link = v
                .chains
                .iter()
                .flat_map(|c| c.nodes.windows(2))
                .map(|p| {
                    (p[1].position[0] - p[0].position[0]).hypot(p[1].position[1] - p[0].position[1])
                })
                .fold(0.0, f32::max);
            println!(
                "sources={n:3} {} · p50 {:.3}ms · p95 {:.3}ms · p99 {:.3}ms · max {:.3}ms · field queries={} flow queries={} · max link {:.3}px",
                if active { "wind" } else { "calm" },
                times[149],
                times[284],
                times[296],
                times[299],
                after.0 - before.0,
                after.1 - before.1,
                max_link
            );
        }
    }
    Ok(())
}
