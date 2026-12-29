//! Closed multi-contact regression cases, independent of the partition solver.
use crate::{
    gpu_exclusion_checks::{read, unique},
    gpu_grains_checks::{drain, setup, steps},
    gpu_pair_checks::add,
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::engine::gpu_particles::Particle;
fn mass(mat: u8) -> f64 {
    f64::from(strata_native::catalog::get().material(mat).density)
}
fn velocity(mat: u8, v: f32) -> f64 {
    let drag = match mat {
        3 => 1.0f32,
        4 => 0.22,
        7 => 0.25,
        _ => 0.55,
    };
    f64::from(v * (-drag / 60.0).exp())
}
pub(super) fn conserved(p: &[Particle], incoming: &[(u8, f32, f32)]) -> Result<()> {
    let mut before = [0.0f64; 2];
    let mut after = [0.0f64; 2];
    let mut e0 = 0.0;
    let mut e1 = 0.0;
    for (p, &(mat, vx, vy)) in p.iter().zip(incoming) {
        let m = mass(mat);
        let v = [velocity(mat, vx), f64::from(vy)];
        for k in 0..2 {
            before[k] += m * v[k];
            after[k] += m * f64::from(p.motion[k + 2]);
        }
        e0 += m * (v[0] * v[0] + v[1] * v[1]);
        e1 += m * (f64::from(p.motion[2]).powi(2) + f64::from(p.motion[3]).powi(2));
    }
    ensure!(
        (0..2).all(|k| (before[k] - after[k]).abs() < 0.04 + before[k].abs() * 0.00002),
        "island momentum changed: {before:?} => {after:?}"
    );
    ensure!(
        e1 <= e0 * 1.00002 + 0.01,
        "island projection increased kinetic energy"
    );
    Ok(())
}
pub fn benchmark(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    for y in 256..272 {
        for x in 0..768 {
            s.world.set(x, y, 0);
        }
    }
    g.advance_environment(&mut s)?;
    let n = strata_native::gpu_grains::CAPACITY;
    for i in 0..n / 4 {
        let x = (i % 80) * 6;
        let y = 110 + (i / 80) * 4;
        for j in 0..4 {
            add(
                &mut s,
                4,
                x as f32 + 0.5 + j as f32,
                y as f32 + 0.5,
                if j == 0 { 60.0 } else { 0.0 },
                0.0,
                (4 * i + j + 1) as u32,
            )?;
        }
    }
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    crate::gpu_exclusion_checks::time_step(g, &mut s, &initial, "GPU ISLAND BENCH")?;
    let state = read(g, n)?;
    let expected = (velocity(4, 60.0) / 4.0) as f32;
    ensure!(
        state.iter().all(|p| (p.motion[2] - expected).abs() < 0.001),
        "group benchmark did not execute all four-body projections"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == n, "group benchmark lost population");
    println!(
        "GPU ISLAND BENCH PASS: all 4096 four-body contact islands share the simultaneous mass-weighted impulse"
    );
    Ok(())
}
pub fn run(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for (i, v) in [600.0, 0.0, -600.0].into_iter().enumerate() {
        add(&mut s, 4, 100.5 + i as f32, 150.5, v, 0.0, 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 3)?;
    unique(&p)?;
    ensure!(
        p.iter()
            .enumerate()
            .all(|(i, p)| p.motion[0] == 100.5 + i as f32 && p.motion[2].abs() < 0.001),
        "simultaneous three-way compression failed: {p:?}"
    );
    conserved(&p, &[(4, 600.0, 0.0), (4, 0.0, 0.0), (4, -600.0, 0.0)])?;
    ensure!(s.gpu_grains.returned == 0, "three-way contact used CPU");
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 3, "three-way population changed");
    println!(
        "GPU ISLAND TRIPLE PASS: simultaneous opposing impacts stop at first contact, conserve momentum and dissipate energy"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for (i, x) in [100.5, 104.5, 105.5].into_iter().enumerate() {
        add(
            &mut s,
            4,
            x,
            150.5,
            if i == 0 { 600.0 } else { 0.0 },
            40.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 3)?;
    unique(&p)?;
    let expected = (velocity(4, 600.0) / 3.0) as f32;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - expected).abs() < 0.001 && (p.motion[3] - 40.0).abs() < 0.0001)
            && p[0].motion[0] > 103.0
            && p[0].motion[0] < 103.5,
        "touching stationary neighbour did not receive the same-time impulse: {p:?}"
    );
    conserved(&p, &[(4, 600.0, 40.0), (4, 0.0, 40.0), (4, 0.0, 40.0)])?;
    drain(g, &mut s)?;
    println!(
        "GPU ISLAND CHAIN PASS: a newly struck grain transfers impulse to its touching neighbour in the same tick; tangent retained"
    );

    for order in [[0usize, 1, 2, 3], [2, 0, 3, 1]] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        let mats = [4u8, 3, 4, 7];
        let mut incoming = Vec::new();
        for &i in &order {
            let v = if i == 0 { 600.0 } else { 0.0 };
            add(
                &mut s,
                mats[i],
                100.5 + i as f32,
                150.5,
                v,
                0.0,
                1 + i as u32,
            )?;
            incoming.push((mats[i], v, 0.0));
        }
        steps(g, &mut s, 1, true)?;
        let p = read(g, 4)?;
        unique(&p)?;
        let expected =
            (mass(4) * velocity(4, 600.0) / mats.iter().map(|m| mass(*m)).sum::<f64>()) as f32;
        ensure!(
            p.iter().all(|p| (p.motion[2] - expected).abs() < 0.002),
            "four-body mass solution depends on slot ordering: {p:?}"
        );
        conserved(&p, &incoming)?;
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 4, "four-body population changed");
    }
    println!(
        "GPU ISLAND MASS PASS: four different-profile grains receive the mass-weighted solution in permuted slots"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let speeds = [0.0, 120.0, -120.0, 300.0];
    for (i, v) in speeds.into_iter().enumerate() {
        add(&mut s, 4, 100.5 + i as f32, 150.5, v, 0.0, 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 4)?;
    unique(&p)?;
    ensure!(
        p[..3].iter().all(|p| p.motion[2].abs() < 0.001)
            && (p[3].motion[2] as f64 - velocity(4, 300.0)).abs() < 0.001,
        "separating contact was glued into an aggregate: {p:?}"
    );
    conserved(
        &p,
        &[
            (4, 0.0, 0.0),
            (4, 120.0, 0.0),
            (4, -120.0, 0.0),
            (4, 300.0, 0.0),
        ],
    )?;
    steps(g, &mut s, 1, true)?;
    ensure!(
        read(g, 4)?[3].motion[0] > 107.0,
        "separating grain remained frozen on the next tick"
    );
    drain(g, &mut s)?;
    println!(
        "GPU ISLAND UNILATERAL PASS: separating grain keeps its speed and resumes motion; only closing contacts are constrained"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let square = [
        [100.5, 150.5, 60.0, 60.0],
        [101.5, 150.5, -60.0, 60.0],
        [100.5, 151.5, 60.0, -60.0],
        [101.5, 151.5, -60.0, -60.0],
    ];
    for (i, p) in square.iter().enumerate() {
        add(&mut s, 4, p[0], p[1], p[2], p[3], 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 4)?;
    unique(&p)?;
    ensure!(
        p.iter()
            .all(|p| p.motion[2].abs() < 0.001 && p.motion[3].abs() < 0.001),
        "two-axis four-body compression failed: {p:?}"
    );
    conserved(&p, &square.map(|p| (4, p[2], p[3])))?;
    drain(g, &mut s)?;
    println!(
        "GPU ISLAND CORNER PASS: four-body X/Y contact network preserves momentum without overlap or kinetic energy gain"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 102.5, 150.5, 0.0, 0.0, 2)?;
    s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
    add(&mut s, 4, 100.5, 150.5, 240.0, 0.0, 1)?;
    add(&mut s, 4, 104.5, 150.5, -240.0, 0.0, 3)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g, 3)?;
    unique(&p)?;
    ensure!(
        p[0].motion[0] == 102.5
            && p[1].motion[0] > 101.0
            && p[2].motion[0] < 104.0
            && p[1..].iter().all(|p| p.motion[2].abs() < 0.001),
        "held-root group response failed: {p:?}"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 3, "held island lost a particle");
    println!(
        "GPU ISLAND HELD PASS: held ticket may lead an island without rewriting its pending state"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let cyclic = [
        [100.5, 150.5, 600.0, 0.0],
        [110.5, 150.5, -300.0, 600.0],
        [105.5, 160.5, -300.0, -600.0],
        [90.5, 150.5, 1000.0, 0.0],
    ];
    for (i, p) in cyclic.iter().enumerate() {
        add(&mut s, 4, p[0], p[1], p[2], p[3], 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 4)?;
    unique(&p)?;
    let endpoints = [(110, 150), (105, 160), (100, 150), (107, 150)];
    ensure!(
        p.iter()
            .zip(endpoints)
            .all(|(p, c)| (p.motion[0].floor() as i32, p.motion[1].floor() as i32) == c),
        "raster rollback invalidated the closed island's collision-free cycle: {p:?}"
    );
    conserved(&p, &cyclic.map(|p| (4, p[2], p[3])))?;
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 4, "closed cycle lost material");
    println!(
        "GPU ISLAND COMMIT PASS: verified cyclic trajectories commit together; no subset is frozen into another path"
    );

    let mut outcomes = Vec::new();
    for wait_each in [true, false] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        for (i, x) in [100.5, 104.5, 105.5].into_iter().enumerate() {
            add(
                &mut s,
                4,
                x,
                150.5,
                if i == 0 { 600.0 } else { 0.0 },
                0.0,
                1 + i as u32,
            )?;
        }
        steps(g, &mut s, 20, wait_each)?;
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 3, "island replay population changed");
        let mut result: Vec<_> = s
            .grains
            .iter()
            .map(|g| {
                (
                    g.seed,
                    [g.x.to_bits(), g.y.to_bits(), g.vx.to_bits(), g.vy.to_bits()],
                )
            })
            .collect();
        result.sort_unstable();
        outcomes.push(result);
    }
    ensure!(
        outcomes[0] == outcomes[1],
        "island solve depends on polling frequency"
    );
    println!(
        "GPU ISLAND REPLAY PASS: early/late readback produces byte-identical group trajectories"
    );
    Ok(())
}
