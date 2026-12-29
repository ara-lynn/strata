//! Actual GPU 2D contacts, with independent momentum/energy and analytic cases.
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
pub fn run(g: &mut Renderer) -> Result<()> {
    for side in [3usize, 4] {
        for reverse in [false, true] {
            g.reset_world(0);
            let mut s = setup();
            g.advance_environment(&mut s)?;
            let n = side * side;
            let mut incoming = Vec::new();
            for j in 0..n {
                let i = if reverse { n - 1 - j } else { j };
                let vx = if i % side == 0 { 60.0 } else { 0.0 };
                add(
                    &mut s,
                    4,
                    100.5 + (i % side) as f32,
                    150.5 + (i / side) as f32,
                    vx,
                    0.0,
                    1 + i as u32,
                )?;
                incoming.push((4, vx, 0.0));
            }
            steps(g, &mut s, 1, true)?;
            let p = read(g, n)?;
            unique(&p)?;
            conserved(&p, &incoming)?;
            ensure!(
                p.iter()
                    .all(|p| (p.motion[2] - damped(60.0) / side as f32).abs() < 0.003
                        && p.motion[3].abs() < 0.003),
                "2D {side}x{side} grid failed normal mass projection: {p:?}"
            );
            drain(g, &mut s)?;
            ensure!(s.grains.len() == n, "2D grid lost mass");
        }
    }
    println!(
        "GPU CLUSTER GRID PASS: 3x3/4x4 contact graphs share a mass-weighted impulse, with permuted slots and conserved momentum/energy/count"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut incoming = Vec::new();
    for i in 0..16 {
        let vx = if i % 4 == 0 {
            30.0
        } else if i % 4 == 3 {
            -30.0
        } else {
            0.0
        };
        let vy = if i / 4 == 0 {
            30.0
        } else if i / 4 == 3 {
            -30.0
        } else {
            0.0
        };
        add(
            &mut s,
            4,
            100.5 + (i % 4) as f32,
            150.5 + (i / 4) as f32,
            vx,
            vy,
            1 + i as u32,
        )?;
        incoming.push((4, vx, vy));
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 16)?;
    unique(&p)?;
    conserved(&p, &incoming)?;
    ensure!(
        p.iter()
            .all(|p| p.motion[2].abs() < 0.003 && p.motion[3].abs() < 0.003),
        "2D biaxial compression failed: {p:?}"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 16, "biaxial cluster lost material");
    println!(
        "GPU CLUSTER BIAXIAL PASS: simultaneous X/Y compression settles without momentum loss or energy creation"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut incoming = Vec::new();
    for i in 0..9 {
        let vx = [60.0, 0.0, 90.0][i % 3];
        add(
            &mut s,
            4,
            100.5 + (i % 3) as f32,
            150.5 + (i / 3) as f32,
            vx,
            0.0,
            1 + i as u32,
        )?;
        incoming.push((4, vx, 0.0));
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 9)?;
    unique(&p)?;
    conserved(&p, &incoming)?;
    ensure!(
        p.iter()
            .enumerate()
            .all(
                |(i, p)| (p.motion[2] - damped(if i % 3 == 2 { 90.0 } else { 30.0 })).abs() < 0.003
            ),
        "2D separating contacts were glued"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 9, "unilateral grid lost material");
    println!(
        "GPU CLUSTER UNILATERAL PASS: separating columns keep their speed; only closing contacts receive impulses"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..9 {
        add(
            &mut s,
            4,
            100.5 + (i % 3) as f32 - if i % 3 == 0 { 0.4 } else { 0.0 },
            150.5 + (i / 3) as f32,
            if i % 3 == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
        if i % 3 == 2 {
            s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
        }
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 9)?;
    unique(&p)?;
    ensure!(
        p.iter().enumerate().all(|(i, p)| if i % 3 == 2 {
            p.meta[2] & 65536 != 0
        } else {
            p.motion[2].abs() < 0.003
        }),
        "2D held columns failed"
    );
    ensure!(
        p[0].motion[0] > 100.45,
        "held group fell back instead of reaching its first TOI"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 9, "held grid lost material");
    println!(
        "GPU CLUSTER HELD PASS: kinematic contact columns keep ownership and stop the free contact graph"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut incoming = Vec::new();
    for i in (0..9).rev() {
        let mat = [3u8, 4, 7][i % 3];
        let vx = if i % 3 == 0 { 60.0 } else { 0.0 };
        add(
            &mut s,
            mat,
            100.5 + (i % 3) as f32,
            150.5 + (i / 3) as f32,
            vx,
            0.0,
            1 + i as u32,
        )?;
        incoming.push((mat, vx, 0.0));
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 9)?;
    unique(&p)?;
    conserved(&p, &incoming)?;
    let density = |m| strata_native::catalog::get().material(m).density;
    let expected =
        density(3) * 60.0 * (-1.0f32 / 60.0).exp() / (density(3) + density(4) + density(7));
    ensure!(
        p.iter().all(|p| (p.motion[2] - expected).abs() < 0.003),
        "2D mass response ignores density"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 9, "mixed cluster lost material");
    println!(
        "GPU CLUSTER MASS PASS: mixed density and reversed slot ordering retain the analytic weighted response"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..9 {
        add(
            &mut s,
            4,
            100.5 + (i % 3) as f32 - if i % 3 == 0 { 0.4 } else { 0.0 },
            150.5 + (i / 3) as f32,
            if i % 3 == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 9)?;
    unique(&p)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - damped(60.0) / 3.0).abs() < 0.003)
            && p[0].motion[0] > 100.45
            && p[0].motion[0] < 100.5,
        "2D group missed first TOI"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 9, "gapped cluster lost material");
    println!(
        "GPU CLUSTER TOI PASS: gapped columns stop at a common first impact and transfer the impulse before crossing"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    // A long non-collinear normal-contact path converges much more slowly
    // than square grids. Accept a certified projection or whole raster fallback,
    // never publish the finite-iteration intermediate velocities.
    for i in 0..16 {
        add(
            &mut s,
            4,
            100.5 + i as f32,
            150.5 + (i % 2) as f32 * 0.25,
            if i == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 16)?;
    unique(&p)?;
    let projected = p
        .iter()
        .all(|p| (p.motion[2] - damped(60.0) / 16.0).abs() < 0.003);
    let rejected = p.iter().all(|p| p.motion[2] == 0.0);
    ensure!(
        projected || rejected,
        "unconverged cluster published partial impulses"
    );
    ensure!(
        p.iter()
            .enumerate()
            .all(|(i, p)| p.motion[0] == 100.5 + i as f32),
        "slow graph changed a subset of first-contact poses"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 16, "residual fallback lost material");
    println!(
        "GPU CLUSTER RESIDUAL PASS: slow graph {}, no intermediate impulses or partial commit",
        if projected {
            "converged"
        } else {
            "rejected whole"
        }
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..33 {
        let (x, y) = if i < 30 {
            (100.5 + (i % 6) as f32, 150.5 + (i / 6) as f32)
        } else {
            (106.5, 151.5 + (i - 30) as f32)
        };
        add(
            &mut s,
            4,
            x,
            y,
            if i % 6 == 0 && i < 30 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 33)?;
    unique(&p)?;
    ensure!(
        crate::gpu_group_checks::args(g)? == [0, 1, 1],
        "oversized cluster entered the work queue"
    );
    ensure!(
        p.iter().all(|p| p.motion[2] == 0.0),
        "oversized 2D component projected an arbitrary subset"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 33, "oversized cluster lost material");
    println!(
        "GPU CLUSTER LIMIT PASS: component of 33 falls back whole, without partial impulses or material loss"
    );
    let mut outcomes = Vec::new();
    for poll in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        for i in 0..9 {
            add(
                &mut s,
                4,
                100.5 + (i % 3) as f32,
                150.5 + (i / 3) as f32,
                if i % 3 == 0 { 60.0 } else { 0.0 },
                0.0,
                1 + i as u32,
            )?;
        }
        steps(g, &mut s, 20, poll)?;
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 9, "2D replay lost material");
        let mut outcome: Vec<_> = s
            .grains
            .iter()
            .map(|p| {
                (
                    p.seed,
                    [p.x.to_bits(), p.y.to_bits(), p.vx.to_bits(), p.vy.to_bits()],
                )
            })
            .collect();
        outcome.sort_unstable();
        outcomes.push(outcome);
    }
    ensure!(
        outcomes[0] == outcomes[1],
        "2D contact solve depends on polling frequency"
    );
    println!(
        "GPU CLUSTER REPLAY PASS: contact trajectories are byte-identical under early/late feedback polling"
    );
    Ok(())
}
pub fn benchmark(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let n = strata_native::gpu_grains::CAPACITY;
    for group in 0..n / 16 {
        for j in 0..16 {
            add(
                &mut s,
                4,
                (group % 60 * 6 + j % 4) as f32 + 0.5,
                (110 + group / 60 * 6 + j / 4) as f32 + 0.5,
                if j % 4 == 0 { 60.0 } else { 0.0 },
                0.0,
                (group * 16 + j + 1) as u32,
            )?;
        }
    }
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    time_step(g, &mut s, &initial, "GPU CLUSTER BENCH")?;
    let p = read(g, n)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - damped(60.0) / 4.0).abs() < 0.003),
        "2D benchmark skipped a projection"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == n, "2D benchmark lost material");
    println!(
        "GPU CLUSTER BENCH PASS: all 1024 sixteen-grain 2D contact graphs execute their mass projection"
    );
    Ok(())
}
