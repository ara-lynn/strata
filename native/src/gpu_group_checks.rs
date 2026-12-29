//! Workgroup/indirect queue regressions. Readback here is diagnostic only.
use crate::{
    gpu_exclusion_checks::{read, time_step, unique},
    gpu_grains_checks::{drain, setup, steps},
    gpu_island_checks::conserved,
    gpu_pair_checks::add,
    renderer::Renderer,
};
use anyhow::{Result, ensure};
fn damped(v: f32) -> f32 {
    v * (-0.22f32 / 60.0).exp()
}
pub(super) fn args(g: &Renderer) -> Result<[u32; 3]> {
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().cluster_indirect,
        12,
    )?;
    Ok(std::array::from_fn(|i| {
        u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
    }))
}
pub fn run(g: &mut Renderer) -> Result<()> {
    for (width, height) in [(5usize, 5usize), (6, 5), (4, 8)] {
        for reverse in [false, true] {
            g.reset_world(0);
            let mut s = setup();
            g.advance_environment(&mut s)?;
            let n = width * height;
            let mut incoming = Vec::new();
            for j in 0..n {
                let i = if reverse { n - 1 - j } else { j };
                let vx = if i % width == 0 { 60.0 } else { 0.0 };
                add(
                    &mut s,
                    4,
                    100.5 + (i % width) as f32,
                    150.5 + (i / width) as f32,
                    vx,
                    0.0,
                    1 + i as u32,
                )?;
                incoming.push((4, vx, 0.0));
            }
            steps(g, &mut s, 1, true)?;
            ensure!(
                args(g)? == [1, 1, 1],
                "complete large grid did not create exactly one GPU job"
            );
            let p = read(g, n)?;
            unique(&p)?;
            conserved(&p, &incoming)?;
            ensure!(
                p.iter().all(
                    |p| (p.motion[2] - damped(60.0) / width as f32).abs() < 0.003
                        && p.motion[3].abs() < 0.003
                ),
                "workgroup {width}x{height} did not converge: {p:?}"
            );
            drain(g, &mut s)?;
            ensure!(s.grains.len() == n, "large grid lost population");
        }
    }
    println!(
        "GPU GROUP LARGE PASS: 25/30/32-grain 2D jobs, permuted tickets, analytic mass response, momentum/energy/count retained"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..32 {
        add(
            &mut s,
            4,
            100.5 + (i % 4) as f32 - if i % 4 == 0 { 0.4 } else { 0.0 },
            150.5 + (i / 4) as f32,
            if i % 4 == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
        if i % 4 == 3 {
            s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
        }
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 32)?;
    unique(&p)?;
    ensure!(
        args(g)? == [1, 1, 1]
            && p[0].motion[0] > 100.45
            && p.iter().enumerate().all(|(i, p)| if i % 4 == 3 {
                p.meta[2] & 65536 != 0
            } else {
                p.motion[2].abs() < 0.003
            }),
        "32-grain held workgroup failed actual first TOI"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 32, "held workgroup lost material");
    // Reuse the same backend after a nonempty queue, with just two independent
    // trajectories. Indirect X must reset to zero, not retain the previous job.
    s.grains.clear();
    s.gpu_grains.enabled = true;
    add(&mut s, 4, 220.5, 150.5, 60.0, 0.0, 100)?;
    add(&mut s, 4, 224.5, 150.5, -60.0, 0.0, 101)?;
    steps(g, &mut s, 1, true)?;
    ensure!(
        args(g)? == [0, 1, 1],
        "nonempty GPU queue survived an empty-job tick"
    );
    let p = read(g, 32)?;
    unique(&p)?;
    ensure!(
        p.iter().filter(|p| p.meta[1] != 0).count() == 2,
        "stale job wrote inactive slots"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 2, "empty indirect dispatch lost material");
    println!(
        "GPU GROUP QUEUE PASS: 32-grain held job reaches TOI; slot reuse resets indirect X to zero without stale work"
    );
    let mut outcomes = Vec::new();
    for poll in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        for i in 0..128 {
            add(
                &mut s,
                4,
                100.5 + (i / 32 * 8 + i % 4) as f32,
                150.5 + (i % 32 / 4) as f32,
                if i % 4 == 0 {
                    10.0 * (1 + i / 32) as f32
                } else {
                    0.0
                },
                0.0,
                1 + i as u32,
            )?;
        }
        steps(g, &mut s, 20, poll)?;
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 128, "large replay lost material");
        let mut result: Vec<_> = s
            .grains
            .iter()
            .map(|p| {
                (
                    p.seed,
                    [p.x.to_bits(), p.y.to_bits(), p.vx.to_bits(), p.vy.to_bits()],
                )
            })
            .collect();
        result.sort_unstable();
        outcomes.push(result);
    }
    ensure!(
        outcomes[0] == outcomes[1],
        "workgroup solve depends on feedback schedule"
    );
    println!(
        "GPU GROUP REPLAY PASS: four concurrent 32-grain jobs are byte-identical under early/late polling"
    );
    Ok(())
}
pub fn benchmark(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let n = strata_native::gpu_grains::CAPACITY;
    for group in 0..n / 32 {
        for j in 0..32 {
            add(
                &mut s,
                4,
                (group % 60 * 6 + j % 4) as f32 + 0.5,
                (110 + group / 60 * 10 + j / 4) as f32 + 0.5,
                if j % 4 == 0 { 60.0 } else { 0.0 },
                0.0,
                (group * 32 + j + 1) as u32,
            )?;
        }
    }
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    time_step(g, &mut s, &initial, "GPU GROUP32 BENCH")?;
    ensure!(
        args(g)? == [512, 1, 1],
        "large benchmark did not dispatch all 512 workgroups"
    );
    let p = read(g, n)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - damped(60.0) / 4.0).abs() < 0.003),
        "large workgroup benchmark skipped projections"
    );
    drain(g, &mut s)?;
    ensure!(
        s.grains.len() == n,
        "large workgroup benchmark lost material"
    );
    println!(
        "GPU GROUP32 BENCH PASS: all 512 thirty-two-grain groups execute a validated mass projection"
    );
    Ok(())
}
