//! Isolated linear pair CCD / impulse regressions through the real GPU pool.
use crate::{
    gpu_grains_checks::{drain, setup, steps},
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use strata_native::{
    engine::gpu_particles::Particle,
    simulation::{Grain, Simulation},
};
pub(super) fn add(
    s: &mut Simulation,
    mat: u8,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    seed: u32,
) -> Result<()> {
    let catalog_lease = strata_native::catalog::get();
    let m = catalog_lease.material(mat);
    ensure!(
        s.gpu_grains
            .enroll(Grain {
                x,
                y,
                vx,
                vy: vy - m.acceleration[0] * (1.0 / 60.0),
                mat,
                seed,
                color: 0,
                ember: 0.0,
                burning: 0.0
            })
            .is_ok(),
        "pair fixture capacity"
    );
    Ok(())
}
fn read(g: &Renderer) -> Result<[Particle; 2]> {
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        64,
    )?;
    Ok([
        bytemuck::pod_read_unaligned(&bytes[..32]),
        bytemuck::pod_read_unaligned(&bytes[32..]),
    ])
}
fn density(mat: u8) -> f32 {
    strata_native::catalog::get().material(mat).density
}
fn before_velocity(mat: u8, vx: f32) -> f32 {
    let drag = if mat == 3 { 1.0f32 } else { 0.22f32 };
    vx * (-drag / 60.0).exp()
}
fn conserved(p: &[Particle; 2], initial: [(u8, f32, f32); 2]) -> Result<()> {
    let mut before = [0.0f32; 2];
    let mut after = [0.0f32; 2];
    let mut e0 = 0.0;
    let mut e1 = 0.0;
    for i in 0..2 {
        let (m, vx, vy) = initial[i];
        let mass = density(m);
        let v = [before_velocity(m, vx), vy];
        for k in 0..2 {
            before[k] += mass * v[k];
            after[k] += mass * p[i].motion[k + 2];
        }
        e0 += mass * (v[0] * v[0] + v[1] * v[1]);
        e1 += mass * (p[i].motion[2] * p[i].motion[2] + p[i].motion[3] * p[i].motion[3]);
    }
    ensure!(
        (0..2).all(|k| (before[k] - after[k]).abs() < 0.03 + before[k].abs() * 0.00001),
        "pair momentum changed: {before:?} => {after:?}"
    );
    ensure!(e1 <= e0 * 1.00001 + 0.01, "pair contact created energy");
    Ok(())
}
fn separated(p: &[Particle; 2]) -> bool {
    let d = [
        (p[0].motion[0] - p[1].motion[0]).abs(),
        (p[0].motion[1] - p[1].motion[1]).abs(),
    ];
    d[0] >= 0.9999 || d[1] >= 0.9999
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
    for i in 0..n / 2 {
        let x = (i % 120) * 4;
        let y = 110 + (i / 120) * 4;
        add(
            &mut s,
            4,
            x as f32 + 0.5,
            y as f32 + 0.5,
            60.0,
            0.0,
            (2 * i + 1) as u32,
        )?;
        add(
            &mut s,
            4,
            x as f32 + 2.5,
            y as f32 + 0.5,
            -60.0,
            0.0,
            (2 * i + 2) as u32,
        )?;
    }
    // Reset to the incoming trajectories, not the already stopped outcome, for
    // every sample. This requires actual CCD/impulses on all 8192 pairs.
    let initial: Vec<_> = s.gpu_grains.spawns.iter().map(|(_, p)| *p).collect();
    crate::gpu_exclusion_checks::time_step(g, &mut s, &initial, "GPU PAIR BENCH")?;
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        (n * 32) as u64,
    )?;
    for (i, b) in bytes.as_chunks::<32>().0.iter().enumerate() {
        let p: Particle = bytemuck::pod_read_unaligned(b);
        let x = ((i / 2) % 120) * 4;
        ensure!(
            p.motion[2].abs() < 0.001
                && p.motion[0] > x as f32 + 0.9
                && p.motion[0] < x as f32 + 2.1,
            "pair benchmark skipped active contacts at {i}: {p:?}"
        );
    }
    drain(g, &mut s)?;
    ensure!(
        s.grains.len() == n,
        "pair benchmark checkpoint lost material"
    );
    println!(
        "GPU PAIR BENCH PASS: all 8192 approaching pairs executed CCD and finite-mass impulses"
    );
    Ok(())
}
pub fn run(g: &mut Renderer) -> Result<()> {
    for (mats, reverse) in [([4, 4], false), ([4, 3], false), ([4, 3], true)] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        if reverse {
            add(&mut s, mats[1], 110.5, 150.5, -600.0, 0.0, 2)?;
            add(&mut s, mats[0], 100.5, 150.5, 600.0, 0.0, 1)?;
        } else {
            add(&mut s, mats[0], 100.5, 150.5, 600.0, 0.0, 1)?;
            add(&mut s, mats[1], 110.5, 150.5, -600.0, 0.0, 2)?;
        }
        steps(g, &mut s, 1, true)?;
        let raw = read(g)?;
        let p = if reverse { [raw[1], raw[0]] } else { raw };
        ensure!(
            p[0].motion[0] < p[1].motion[0]
                && p[0].motion[0] > 104.0
                && p[1].motion[0] < 107.0
                && separated(&p),
            "fast pair crossed or was rewound instead of stopped near TOI: {p:?}"
        );
        conserved(&p, [(mats[0], 600.0, 0.0), (mats[1], -600.0, 0.0)])?;
        ensure!(
            (p[0].motion[2] - p[1].motion[2]).abs() < 0.001,
            "inelastic normal velocity did not equalize"
        );
        ensure!(
            s.gpu_grains.returned == 0 && s.gpu_grains.leases.len() == 2,
            "pair contact fell back to CPU"
        );
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 2, "pair checkpoint changed population");
    }
    println!(
        "GPU PAIR HEADON PASS: high-speed distinct endpoints stop at TOI; equal/unequal masses conserve momentum and dissipate energy"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 50.5, 150.5, 10000.0, 0.0, 1)?;
    add(&mut s, 4, 350.5, 150.5, -10000.0, 0.0, 2)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p[0].motion[0] > 190.0
            && p[1].motion[0] < 210.0
            && p[0].motion[0] < p[1].motion[0]
            && separated(&p),
        "multi-bin sweep missed contact: {p:?}"
    );
    conserved(&p, [(4, 10000.0, 0.0), (4, -10000.0, 0.0)])?;
    drain(g, &mut s)?;
    println!(
        "GPU PAIR MULTIBIN PASS: 10000 px/s opposing paths deduplicate one peer across swept bins"
    );

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 100.5, 150.5, 240.0, 0.0, 1)?;
    add(&mut s, 4, 102.5, 148.5, 0.0, 240.0, 2)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p[0].motion[0] < 102.0 && p[1].motion[1] < 150.0 && separated(&p),
        "perpendicular swept contact was missed: {p:?}"
    );
    conserved(&p, [(4, 240.0, 0.0), (4, 0.0, 240.0)])?;
    drain(g, &mut s)?;
    println!(
        "GPU PAIR CROSS PASS: perpendicular paths/corner contact are detected before different endpoints cross"
    );
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let corner_speed = 240.0 / (-0.22f32 / 60.0).exp();
    add(&mut s, 4, 100.5, 150.5, corner_speed, 0.0, 1)?;
    add(&mut s, 4, 102.5, 148.5, 0.0, 240.0, 2)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p.iter()
            .all(|p| (p.motion[2] - 120.0).abs() < 0.001 && (p.motion[3] - 120.0).abs() < 0.001)
            && separated(&p),
        "simultaneous corner normals were not resolved: {p:?}"
    );
    conserved(&p, [(4, corner_speed, 0.0), (4, 0.0, 240.0)])?;
    drain(g, &mut s)?;
    println!("GPU PAIR CORNER PASS: simultaneous X/Y entry resolves both normal impulses");

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 100.5, 150.5, 240.0, 40.0, 1)?;
    add(&mut s, 4, 102.5, 150.5, 0.0, 40.0, 2)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p.iter().all(|p| (p.motion[3] - 40.0).abs() < 0.0001),
        "normal impulse changed tangential speed"
    );
    conserved(&p, [(4, 240.0, 40.0), (4, 0.0, 40.0)])?;
    drain(g, &mut s)?;
    println!("GPU PAIR TANGENT PASS: normal contact leaves tangential velocity unchanged");

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 100.5, 150.5, 240.0, 0.0, 1)?;
    add(&mut s, 4, 102.5, 151.5, 0.0, 0.0, 2)?;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p[0].motion[0] > 104.0 && p[1].motion[0] == 102.5,
        "parallel grazing was treated as a blocking corner"
    );
    drain(g, &mut s)?;
    println!("GPU PAIR GRAZE PASS: edge grazing without normal approach does not stop motion");

    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    add(&mut s, 4, 100.5, 150.5, 600.0, 0.0, 1)?;
    add(&mut s, 4, 106.5, 150.5, 0.0, 0.0, 2)?;
    s.gpu_grains.spawns.last_mut().unwrap().1.meta[2] = 65536;
    steps(g, &mut s, 1, true)?;
    let p = read(g)?;
    ensure!(
        p[0].motion[0] < 105.5
            && p[0].motion[0] > 105.0
            && p[0].motion[2].abs() < 0.001
            && p[1].motion[0] == 106.5,
        "pending grain did not act as a held contact: {p:?}"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 2, "held pair checkpoint lost material");
    println!(
        "GPU PAIR HELD PASS: pending ownership holds geometry without consuming another impulse or particle"
    );
    Ok(())
}
