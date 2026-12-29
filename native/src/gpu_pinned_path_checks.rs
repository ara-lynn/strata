//! Fixed-boundary path projection, reactions, nonadhesion and reference checks.
use crate::{
    gpu_exclusion_checks::{read, time_step, unique},
    gpu_grains_checks::{drain, setup, steps},
    gpu_group_checks::{args, tags},
    gpu_pair_checks::add,
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::engine::gpu_particles::Particle;
fn damped(m: u8, v: f32) -> f32 {
    v * (-match m {
        3 => 1.0f32,
        4 => 0.22,
        7 => 0.25,
        _ => 0.55,
    } / 60.0)
        .exp()
}
fn input(kind: usize, i: usize) -> (u8, f32, bool, f32) {
    let col = i % 4;
    let m = if kind == 5 { [3, 4, 7, 4][col] } else { 4 };
    match kind {
        0 | 5 => (
            m,
            if col == 0 { 60.0 } else { 0.0 },
            col == 3,
            if col == 0 { -0.4 } else { 0.0 },
        ),
        1 => (
            m,
            if col == 3 { -60.0 } else { 0.0 },
            col == 0,
            if col == 3 { 0.4 } else { 0.0 },
        ),
        2 => (
            m,
            if col == 1 {
                -60.0
            } else if col == 2 {
                30.0
            } else {
                0.0
            },
            col == 0 || col == 3,
            0.0,
        ),
        3 => (
            m,
            if col == 0 {
                60.0
            } else if col >= 2 {
                30.0
            } else {
                0.0
            },
            col == 1,
            0.0,
        ),
        6 => (
            m,
            if col < 2 {
                -30.0
            } else if col == 2 {
                60.0
            } else {
                0.0
            },
            col == 3,
            0.0,
        ),
        _ => (
            m,
            if col == 0 {
                60.0
            } else if col == 3 {
                -60.0
            } else {
                0.0
            },
            col == 1 || col == 2,
            0.0,
        ),
    }
}
pub fn run(g: &mut Renderer) -> Result<()> {
    for kind in 0..7 {
        let mut results = Vec::new();
        for reference in [false, true] {
            g.reset_world(0);
            let mut s = setup();
            g.advance_environment(&mut s)?;
            g.environment.grains.as_mut().unwrap().contact_reference = reference;
            let mut infos = Vec::new();
            let mut energy_before = 0.0f64;
            for j in 0..32 {
                let i = if kind == 5 { 31 - j } else { j };
                let (m, v, pin, offset) = input(kind, i);
                add(
                    &mut s,
                    m,
                    100.5 + (i % 4) as f32 + offset,
                    150.5 + (i / 4) as f32,
                    v,
                    0.0,
                    1 + i as u32,
                )?;
                if pin {
                    s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
                } else {
                    energy_before += f64::from(strata_native::catalog::get().material(m).density)
                        * f64::from(damped(m, v)).powi(2);
                }
                infos.push((i, m, v, pin));
            }
            let original: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
            steps(g, &mut s, 1, true)?;
            let p = read(g, 32)?;
            unique(&p)?;
            ensure!(
                args(g)? == [1, 1, 1]
                    && tags(g, 1)?[0] & 0xc0000000
                        == if reference { 0x40000000 } else { 0x80000000 },
                "pinned case {kind} used an unexpected solver"
            );
            let mut energy_after = 0.0;
            for ((p, old), &(i, m, _, pin)) in p.iter().zip(&original).zip(&infos) {
                if pin {
                    ensure!(
                        p.meta == old.meta && p.motion == old.motion,
                        "path rewrote fixed geometry/ownership"
                    );
                    continue;
                }
                let expected = if kind == 3 && i % 4 >= 2 {
                    damped(m, 30.0)
                } else if kind == 6 && i % 4 < 2 {
                    damped(m, -30.0)
                } else {
                    0.0
                };
                ensure!(
                    (p.motion[2] - expected).abs() < 0.003 && p.motion[3].abs() < 0.003,
                    "pinned case {kind} produced wrong free velocity: {p:?}"
                );
                energy_after += f64::from(strata_native::catalog::get().material(m).density)
                    * (f64::from(p.motion[2]).powi(2) + f64::from(p.motion[3]).powi(2));
                if (kind == 0 || kind == 5) && i % 4 == 0 {
                    ensure!(p.motion[0] > 100.45, "anchored impact missed its first TOI");
                }
                if kind == 1 && i % 4 == 3 {
                    ensure!(p.motion[0] < 103.55, "left-anchor impact missed TOI");
                }
            }
            ensure!(
                energy_after <= energy_before * 1.00002 + 0.01,
                "fixed support created kinetic energy"
            );
            results.push(p);
            drain(g, &mut s)?;
            ensure!(s.grains.len() == 32, "pinned case lost material");
        }
        ensure!(
            results[0]
                .iter()
                .zip(&results[1])
                .all(|(a, b)| a.meta == b.meta
                    && a.motion[..2] == b.motion[..2]
                    && (2..4).all(|i| (a.motion[i] - b.motion[i]).abs() < 0.003)),
            "pinned case {kind} differs from colored reference"
        );
    }
    println!(
        "GPU PINNED PATH PASS: left/right/two anchors, separating suffix, adjacent pins and mixed masses agree with reference; held state/count/TOI/energy retained"
    );
    let mut outputs = Vec::new();
    for reference in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        g.environment.grains.as_mut().unwrap().contact_reference = reference;
        for i in 0..25 {
            add(
                &mut s,
                4,
                100.5 + (i % 5) as f32,
                150.5 + (i / 5) as f32,
                if i % 5 == 0 { 60.0 } else { 0.0 },
                0.0,
                1 + i as u32,
            )?;
            if i % 5 == 4 && (i / 5 == 1 || i / 5 == 3) {
                s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
            }
        }
        steps(g, &mut s, 1, true)?;
        let p = read(g, 25)?;
        unique(&p)?;
        ensure!(
            tags(g, 1)?[0] & 0xc0000000 == 0x40000000,
            "sparse anchors bypassed full diagonal constraints"
        );
        outputs.push(bytemuck::cast_slice::<Particle, u8>(&p).to_vec());
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 25, "sparse-anchor fallback lost material");
    }
    ensure!(
        outputs[0] == outputs[1],
        "pinned candidate rollback differs from reference"
    );
    g.environment.grains.as_mut().unwrap().contact_reference = false;
    println!(
        "GPU PINNED FALLBACK PASS: diagonal-infeasible fixed-boundary candidate is discarded, result byte-identical to reference"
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
            if j % 4 == 3 {
                s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
            }
        }
    }
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    time_step(g, &mut s, &initial, "GPU PINNED PATH BENCH")?;
    ensure!(
        args(g)? == [512, 1, 1] && tags(g, 512)?.iter().all(|v| v & 0xc0000000 == 0x80000000),
        "pinned benchmark did not certify every group"
    );
    let optimized = read(g, n)?;
    ensure!(
        optimized
            .iter()
            .enumerate()
            .all(|(i, p)| i % 4 == 3 || p.motion[2].abs() < 0.003),
        "pinned benchmark failed to stop free grains"
    );
    g.environment.grains.as_mut().unwrap().contact_reference = true;
    time_step(g, &mut s, &initial, "GPU PINNED REFERENCE BENCH")?;
    let reference = read(g, n)?;
    ensure!(
        tags(g, 512)?.iter().all(|v| v & 0xc0000000 == 0x40000000),
        "pinned reference skipped contact solving"
    );
    ensure!(
        optimized
            .iter()
            .zip(&reference)
            .all(|(a, b)| a.meta == b.meta
                && a.motion[..2] == b.motion[..2]
                && (2..4).all(|i| (a.motion[i] - b.motion[i]).abs() < 0.003)),
        "pinned benchmark/reference mismatch"
    );
    g.environment.grains.as_mut().unwrap().contact_reference = false;
    drain(g, &mut s)?;
    ensure!(s.grains.len() == n, "pinned benchmark lost material");
    println!(
        "GPU PINNED BENCH PASS: all 512 supported groups solved, fixed state unchanged and free results agree with reference"
    );
    Ok(())
}
