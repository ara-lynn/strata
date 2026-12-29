//! Surface equilibrium in rough, sloping cave basins (actual GPU state).
use crate::{audit_checks, capture, renderer::Renderer, water::UNIT};
use anyhow::{Result, ensure};
use strata_native::world::World;
const FIELD: usize = 1048576;
fn at(bytes: &[u8], field: usize, x: i32, y: i32) -> u32 {
    let (key, i) = World::location(x, y);
    let slot = (key.1.rem_euclid(8) * 8 + key.0.rem_euclid(8)) as usize;
    let offset = (field * FIELD + slot * 16384 + i) * 4;
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for case in 0..12 {
        if std::env::args().any(|a| a == "--shallow-only") && case != 11 {
            continue;
        }
        gpu.reset_world(0);
        let mut s = audit_checks::scene(0);
        s.wind = 0.0;
        s.night = false;
        let mut initial = 0u64;
        for c in s.world.chunks.values_mut() {
            c.cells.fill(0);
            c.water.fill(0.0);
            c.background.fill(0);
        }
        for x in 40..360 {
            let dx = (x as f32 - 200.0) / 160.0;
            let floor = if case == 11 {
                203 - x % 2
            } else if case == 4 {
                278
            } else if case == 1 {
                225 + ((x - 40) / 8).min(35)
            } else {
                220 + (60.0 * (1.0 - dx * dx)) as i32
            };
            let floor = floor + if case == 11 { 0 } else { x * 17 % 5 };
            for y in floor..300 {
                s.world.set(x, y, 2);
            }
            let top = if case == 11 {
                200
            } else if case == 6 {
                128
            } else if case == 7 {
                129 + (x - 200) / 12
            } else if case == 4 {
                274 - (x - 40) / 100
            } else if case == 2 {
                200
            } else {
                205 - (x - 40) / 8
            };
            for y in top..floor {
                let (k, i) = World::location(x, y);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
                initial += u64::from(UNIT);
            }
        }
        if case == 3 {
            for x in 40..360 {
                if x % 80 < 65 {
                    s.world.set(x, 135, 2);
                    for y in 128..135 {
                        let (k, i) = World::location(x, y);
                        s.world.chunks.get_mut(&k).unwrap().water[i] = 1.0;
                        initial += u64::from(UNIT);
                    }
                }
            }
        }
        if case == 5 {
            // A trace mist film sits ahead of the visible surface.
            for x in 40..360 {
                let top = 205 - (x - 40) / 8;
                let (k, i) = World::location(x, top - 1);
                s.world.chunks.get_mut(&k).unwrap().water[i] = 0.125;
                initial += u64::from(UNIT / 8);
            }
        }
        for y in 100..300 {
            s.world.set(39, y, 2);
            s.world.set(360, y, 2);
        }
        let shift = if (8..=10).contains(&case) { 1024 } else { 0 };
        if shift != 0 {
            let chunks: Vec<_> = s
                .world
                .chunks
                .iter()
                .map(|(k, c)| (*k, c.clone()))
                .collect();
            s.world.chunks.clear();
            for ((x, y), c) in chunks {
                s.world.chunks.insert((x + shift / 128, y + shift / 128), c);
            }
            s.camera = [shift as f32; 2];
        }
        gpu.advance_environment(&mut s)?;
        if case == 2 || case == 11 {
            for x in 40..360 {
                let h = if case == 11 {
                    if x % 4 == 0 { 0.01f32 } else { -0.01f32 }
                } else {
                    (x - 200) as f32 / 20.0
                };
                let (k, i) = World::location(x, 200);
                let slot = (k.1.rem_euclid(8) * 8 + k.0.rem_euclid(8)) as usize;
                gpu.queue.write_buffer(
                    &gpu.environment.water.buffer,
                    ((FIELD * 3 + slot * 16384 + i) * 4) as u64,
                    &h.to_le_bytes(),
                );
            }
        }
        for tick in 1..=600 {
            s.tick = tick;
            if case == 9 {
                s.camera = [
                    shift as f32 + if tick < 120 { 0.0 } else { 96.0 },
                    shift as f32 + if tick < 120 { 0.0 } else { 32.0 },
                ];
            }
            if case == 10 {
                s.camera = [
                    shift as f32
                        + if (30..90).contains(&tick) {
                            1024.0
                        } else {
                            0.0
                        },
                    shift as f32,
                ];
            }
            gpu.advance_environment(&mut s)?;
            if ![60, 180, 600].contains(&tick) || case == 10 && tick == 60 {
                continue;
            }
            let bytes = capture::read_storage(
                &gpu.device,
                &gpu.queue,
                &gpu.environment.water.buffer,
                (FIELD * 5 * 4) as u64,
            )?;
            let total = bytes[..FIELD * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u64::from(u32::from_le_bytes(*b)))
                .sum::<u64>();
            ensure!(total == initial, "volume changed: {total} vs {initial}");
            let mut heights = Vec::new();
            let mut peak = 0.0f32;
            let mut speed = 0.0f32;
            for x in if case == 9 && tick >= 120 { 145 } else { 65 }..335 {
                for y in 100..290 {
                    peak = peak.max(f32::from_bits(at(&bytes, 3, x + shift, y + shift)).abs());
                    speed = speed
                        .max(f32::from_bits(at(&bytes, 1, x + shift, y + shift)).abs())
                        .max(f32::from_bits(at(&bytes, 2, x + shift, y + shift)).abs());
                    let v = at(&bytes, 0, x + shift, y + shift);
                    if v >= UNIT / 4 && at(&bytes, 0, x + shift, y + shift - 1) < UNIT / 4 {
                        heights.push(y as f32 + 1.0 - (v as f32 / UNIT as f32).min(1.0));
                        break;
                    }
                }
            }
            let lo = heights.iter().copied().fold(f32::INFINITY, f32::min);
            let hi = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            println!(
                "EQUILIBRIUM case={case} tick={tick} height={lo:.3}..{hi:.3} spread={:.3} wave={peak:.5} speed={speed:.4}",
                hi - lo
            );
            if tick == 600 {
                let pixels = capture::read_frame(
                    &mut gpu,
                    &mut s,
                    [200.0 + shift as f32, 220.0 + shift as f32],
                )?;
                capture::write_ppm(
                    &format!("/tmp/strata-water-equilibrium-{case}.ppm"),
                    800,
                    600,
                    &pixels,
                )?;
                ensure!(
                    hi - lo < 1.0,
                    "water remains tilted in rough basin: case={case}, spread={}",
                    hi - lo
                );
                ensure!(peak < 0.1, "wave persists in quiet basin: {peak}");
            }
        }
    }
    Ok(())
}

pub fn snapshot(path: &std::path::Path) -> Result<()> {
    let mut s = strata_native::save::Snapshot::read(path)?.restore()?;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    s.free_camera = true;
    s.weather.enabled = false;
    s.wind = 0.0;
    for p in &s.physics.props {
        s.physics.scene.bodies[p.handle].set_linvel(rapier2d::prelude::Vector::ZERO, false);
        s.physics.scene.bodies[p.handle].set_angvel(0.0, false);
    }
    gpu.reset_world(s.tick);
    gpu.synchronize_environment(&mut s)?;
    let raw = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 5 * 4) as u64,
    )?;
    let initial = raw[..FIELD * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u64::from(u32::from_le_bytes(*b)))
        .sum::<u64>();
    let cx = s.camera[0] as i32;
    let cy = s.camera[1] as i32;
    let mut seeds = vec![0.0f32; FIELD];
    for x in cx..cx + 400 {
        for y in cy..cy + 300 {
            if at(&raw, 0, x, y) < UNIT / 4
                || at(&raw, 0, x, y - 1) >= UNIT / 4
                || at(&raw, 0, x, y + 2) < UNIT * 3 / 5
                || s.world.solid(x, y)
            {
                continue;
            }
            let (k, i) = World::location(x, y);
            let slot = (k.1.rem_euclid(8) * 8 + k.0.rem_euclid(8)) as usize;
            seeds[slot * 16384 + i] = 0.01 * ((x * 17 + y * 31).rem_euclid(7) - 3) as f32 / 3.0;
        }
    }
    gpu.queue.write_buffer(
        &gpu.environment.water.buffer,
        (FIELD * 3 * 4) as u64,
        bytemuck::cast_slice(&seeds),
    );
    for n in 1..=600 {
        s.tick += 1;
        gpu.advance_environment(&mut s)?;
        if ![60, 180, 600].contains(&n) {
            continue;
        }
        let raw = capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.water.buffer,
            (FIELD * 5 * 4) as u64,
        )?;
        let volume = raw[..FIELD * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u64::from(u32::from_le_bytes(*b)))
            .sum::<u64>();
        let peak = raw[FIELD * 3 * 4..FIELD * 4 * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b).abs())
            .fold(0.0f32, f32::max);
        println!(
            "SNAPSHOT quiet seeded ripples n={n}: peak={peak:.6}px, volume={volume}/{initial}"
        );
        ensure!(volume == initial, "snapshot volume changed");
        if n == 600 {
            ensure!(peak < 0.1, "quiet surface amplifies tiny ripples: {peak}");
        }
    }
    Ok(())
}
