//! Long collinear CCD regressions with independent momentum/energy checks.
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
    for n in [5usize, 8, 17, 32] {
        for (vertical, reverse) in [(false, false), (false, true), (true, true)] {
            g.reset_world(0);
            let mut s = setup();
            g.advance_environment(&mut s)?;
            let mut incoming = Vec::new();
            for j in 0..n {
                let i = if reverse { n - 1 - j } else { j };
                let speed = if i == 0 { 60.0 } else { 0.0 };
                let (x, y, vx, vy) = if vertical {
                    (100.5, 150.5 + i as f32, 0.0, speed)
                } else {
                    (100.5 + i as f32, 150.5, speed, 0.0)
                };
                add(&mut s, 4, x, y, vx, vy, 1 + i as u32)?;
                incoming.push((4, vx, vy));
            }
            steps(g, &mut s, 1, true)?;
            let p = read(g, n)?;
            unique(&p)?;
            conserved(&p, &incoming)?;
            let expected = if vertical {
                60.0 / n as f32
            } else {
                damped(60.0) / n as f32
            };
            ensure!(
                p.iter()
                    .all(|p| (p.motion[if vertical { 3 } else { 2 }] - expected).abs() < 0.002),
                "chain {n} failed simultaneous projection: {p:?}"
            );
            drain(g, &mut s)?;
            ensure!(s.grains.len() == n, "chain population changed");
        }
    }
    println!(
        "GPU CHAIN LENGTH PASS: 5/8/17/32 horizontal/vertical grains share impulse, independent of slot ordering; momentum/energy/count retained"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let speeds = [0.0, 60.0, -60.0, 0.0, 0.0, 0.0, 30.0, 60.0];
    for (i, v) in speeds.into_iter().enumerate() {
        add(&mut s, 4, 100.5 + i as f32, 150.5, v, 0.0, 1 + i as u32)?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 8)?;
    unique(&p)?;
    conserved(&p, &speeds.map(|v| (4, v, 0.0)))?;
    ensure!(
        p[..6].iter().all(|p| p.motion[2].abs() < 0.001)
            && (p[6].motion[2] - damped(30.0)).abs() < 0.001
            && (p[7].motion[2] - damped(60.0)).abs() < 0.001,
        "chain glued separating blocks"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 8, "unilateral chain lost material");
    println!(
        "GPU CHAIN UNILATERAL PASS: only violating touching blocks merge; separating velocities remain unchanged"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..8 {
        add(
            &mut s,
            4,
            100.5 + i as f32 + if i > 0 { 0.4 } else { 0.0 },
            150.5,
            if i == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 8)?;
    unique(&p)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - damped(60.0) / 8.0).abs() < 0.001)
            && p[0].motion[0] > 100.8
            && p[0].motion[0] < 100.91,
        "gapped chain missed first TOI"
    );
    conserved(
        &p,
        &std::array::from_fn::<_, 8, _>(|i| (4, if i == 0 { 60.0 } else { 0.0 }, 0.0)),
    )?;
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 8, "gapped chain lost material");
    println!(
        "GPU CHAIN TOI PASS: first impact across a gap transfers impulse to the full touching run without tunnelling"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..8 {
        add(
            &mut s,
            4,
            100.5 + i as f32,
            150.5,
            if i == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
        if i == 7 {
            s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
        }
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 8)?;
    unique(&p)?;
    ensure!(
        p[..7].iter().all(|p| p.motion[2].abs() < 0.001) && p[7].meta[2] & 65536 != 0,
        "held chain endpoint failed"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 8, "held chain lost material");
    println!(
        "GPU CHAIN HELD PASS: pending endpoint pins its touching block without changing its ownership"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    for i in 0..33 {
        add(
            &mut s,
            4,
            100.5 + i as f32,
            150.5,
            if i == 0 { 60.0 } else { 0.0 },
            0.0,
            1 + i as u32,
        )?;
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 33)?;
    unique(&p)?;
    ensure!(
        p.iter()
            .enumerate()
            .all(|(i, p)| p.motion[0] == 100.5 + i as f32 && p.motion[2] == 0.0),
        "oversized chain solved an arbitrary subset"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 33, "overflow chain lost material");
    println!(
        "GPU CHAIN LIMIT PASS: component of 33 falls back whole, without partial projection or material loss"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut incoming = Vec::new();
    let mut total_mass = 0.0f64;
    for i in (0..8).rev() {
        let mat = [3u8, 4, 7][i % 3];
        let v = if i == 0 { 60.0 } else { 0.0 };
        add(&mut s, mat, 100.5 + i as f32, 150.5, v, 0.0, 1 + i as u32)?;
        incoming.push((mat, v, 0.0));
        total_mass += f64::from(strata_native::catalog::get().material(mat).density);
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 8)?;
    unique(&p)?;
    conserved(&p, &incoming)?;
    let expected = f64::from(strata_native::catalog::get().material(3).density)
        * f64::from(60.0f32 * (-1.0f32 / 60.0).exp())
        / total_mass;
    ensure!(
        p.iter()
            .all(|p| (f64::from(p.motion[2]) - expected).abs() < 0.002),
        "mixed chain ignored material mass"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 8, "mixed chain lost material");
    println!(
        "GPU CHAIN MASS PASS: mixed material densities and reversed slots give the weighted simultaneous solution"
    );
    let mut outcomes = Vec::new();
    for poll in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        for i in 0..17 {
            add(
                &mut s,
                4,
                100.5 + i as f32,
                150.5,
                if i == 0 { 60.0 } else { 0.0 },
                0.0,
                1 + i as u32,
            )?;
        }
        steps(g, &mut s, 20, poll)?;
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 17, "replay chain lost material");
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
    ensure!(outcomes[0] == outcomes[1], "chain solve depends on polling");
    println!(
        "GPU CHAIN REPLAY PASS: 17-grain trajectories are byte-identical under early/late feedback polling"
    );
    Ok(())
}
pub fn benchmark(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    for y in 256..300 {
        for x in 0..768 {
            s.world.set(x, y, 0);
        }
    }
    g.advance_environment(&mut s)?;
    let n = strata_native::gpu_grains::CAPACITY;
    for group in 0..n / 32 {
        for j in 0..32 {
            add(
                &mut s,
                4,
                (group % 12 * 40 + j) as f32 + 0.5,
                (110 + group / 12 * 4) as f32 + 0.5,
                if j == 0 { 60.0 } else { 0.0 },
                0.0,
                (group * 32 + j + 1) as u32,
            )?;
        }
    }
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    time_step(g, &mut s, &initial, "GPU CHAIN BENCH")?;
    let p = read(g, n)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - damped(60.0) / 32.0).abs() < 0.001),
        "chain benchmark skipped projections"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == n, "chain benchmark lost material");
    println!("GPU CHAIN BENCH PASS: all 512 chains of 32 execute simultaneous mass projection");
    Ok(())
}
