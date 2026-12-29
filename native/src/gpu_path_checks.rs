//! Certified subset projection and live colored-reference comparisons.
use crate::{
    gpu_exclusion_checks::{read, unique},
    gpu_grains_checks::{drain, setup, steps},
    gpu_group_checks::tags,
    gpu_island_checks::conserved,
    gpu_pair_checks::add,
    renderer::Renderer,
};
use anyhow::{Result, ensure};
fn damped(v: f32) -> f32 {
    v * (-0.22f32 / 60.0).exp()
}
pub fn run(g: &mut Renderer) -> Result<()> {
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let mut input = Vec::new();
    for i in 0..32 {
        let v = if i % 4 < 2 {
            if i % 4 == 0 { 60.0 } else { 0.0 }
        } else {
            90.0
        };
        add(
            &mut s,
            4,
            100.5 + (i % 4) as f32,
            150.5 + (i / 4) as f32,
            v,
            0.0,
            1 + i as u32,
        )?;
        input.push((4, v, 0.0));
    }
    steps(g, &mut s, 1, true)?;
    let p = read(g, 32)?;
    unique(&p)?;
    conserved(&p, &input)?;
    ensure!(
        tags(g, 1)?[0] & 0x80000000 != 0
            && p.iter().enumerate().all(|(i, p)| (p.motion[2]
                - damped(if i % 4 < 2 { 30.0 } else { 90.0 }))
            .abs()
                < 0.003),
        "path projection glued a separating suffix"
    );
    drain(g, &mut s)?;
    ensure!(s.grains.len() == 32, "unilateral path lost material");
    println!(
        "GPU PATH UNILATERAL PASS: certified 32-grain path cover merges only closing blocks, all diagonal constraints checked"
    );
    let mut results = Vec::new();
    for reference in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        g.environment.grains.as_mut().unwrap().contact_reference = reference;
        let mut input = Vec::new();
        for i in (0..32).rev() {
            let m = [3u8, 4, 7, 4][i % 4];
            let v = if i % 4 == 0 { 60.0 } else { 0.0 };
            add(
                &mut s,
                m,
                100.5 + (i % 4) as f32,
                150.5 + (i / 4) as f32,
                v,
                0.0,
                1 + i as u32,
            )?;
            input.push((m, v, 0.0));
        }
        steps(g, &mut s, 1, true)?;
        let p = read(g, 32)?;
        unique(&p)?;
        conserved(&p, &input)?;
        ensure!(
            tags(g, 1)?[0] & 0xc0000000 == if reference { 0x40000000 } else { 0x80000000 },
            "density comparison used wrong solver"
        );
        results.push(p);
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 32, "mixed density path lost material");
    }
    ensure!(
        results[0]
            .iter()
            .zip(&results[1])
            .all(|(a, b)| a.meta == b.meta
                && a.motion[..2] == b.motion[..2]
                && (2..4).all(|k| (a.motion[k] - b.motion[k]).abs() < 0.003)),
        "mixed-density projection differs from full solver"
    );
    println!(
        "GPU PATH MASS PASS: mixed-density certified solution agrees with the full colored projection in reversed slots"
    );
    let mut outputs = Vec::new();
    for reference in [false, true] {
        g.reset_world(0);
        let mut s = setup();
        g.advance_environment(&mut s)?;
        g.environment.grains.as_mut().unwrap().contact_reference = reference;
        let mut input = Vec::new();
        for i in 0..25 {
            let v = if i % 5 == 0 {
                if i / 5 % 2 == 0 { 60.0 } else { 59.0 }
            } else {
                0.0
            };
            add(
                &mut s,
                4,
                100.5 + (i % 5) as f32,
                150.5 + (i / 5) as f32,
                v,
                0.0,
                1 + i as u32,
            )?;
            input.push((4, v, 0.0));
        }
        steps(g, &mut s, 1, true)?;
        let p = read(g, 25)?;
        unique(&p)?;
        conserved(&p, &input)?;
        ensure!(
            tags(g, 1)?[0] & 0xc0000000 == 0x40000000,
            "infeasible independent row solution bypassed diagonal contacts"
        );
        outputs.push(bytemuck::cast_slice::<_, u8>(&p).to_vec());
        drain(g, &mut s)?;
        ensure!(s.grains.len() == 25, "rejected path candidate lost mass");
    }
    ensure!(
        outputs[0] == outputs[1],
        "failed path candidate did not reset to a bit-identical colored solution"
    );
    println!(
        "GPU PATH FALLBACK PASS: diagonal-infeasible candidate is discarded; colored result byte-identical to reference"
    );
    g.environment.grains.as_mut().unwrap().contact_reference = false;
    Ok(())
}
