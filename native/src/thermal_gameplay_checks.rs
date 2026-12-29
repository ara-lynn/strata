//! Real generated lake, real weapons, real GPU liquid; no synthetic reservoir.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    simulation::{Input, Simulation},
    weapons::Weapon,
};
const FIELD: usize = 1048576;
fn settle(gpu: &mut Renderer, s: &mut Simulation) -> Result<()> {
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(30)),
    })?;
    gpu.environment.collect(&gpu.device, s)?;
    gpu.synchronize_environment(s)
}
fn matter(gpu: &Renderer, s: &Simulation) -> Result<(u64, u64)> {
    let bytes = capture::read_storage(
        &gpu.device,
        &gpu.queue,
        &gpu.environment.water.buffer,
        (FIELD * 7 * 4) as u64,
    )?;
    let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let water = (0..FIELD).map(|i| u64::from(word(i))).sum::<u64>();
    let ice = (0..FIELD)
        .map(|i| u64::from(word(FIELD * 6 + i) & 65535))
        .sum::<u64>();
    let bodies = s
        .physics
        .props
        .iter()
        .filter_map(|p| p.thermal)
        .map(|t| {
            (t.mass()
                / f64::from(
                    strata_native::game_data::initial()
                        .world
                        .thermal
                        .reference_mass_per_cell,
                )
                * 4096.0)
                .round() as u64
        })
        .sum::<u64>();
    Ok((water + ice + bodies, ice + bodies))
}
fn steps(gpu: &mut Renderer, s: &mut Simulation, aim: [f32; 2], n: u64, fire: bool) -> Result<()> {
    for _ in 0..n {
        while !gpu.environment_ready(s)? {
            settle(gpu, s)?;
        }
        s.step(
            &Input {
                fire,
                ..Default::default()
            },
            aim,
            1.0 / 60.0,
        );
        gpu.advance_environment(s)?;
    }
    settle(gpu, s)
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    let [left, level] = strata_native::thermal::visit_lake(&mut s)?;
    let position = [(left + 32) as f32, level as f32 - 40.0];
    s.teleport(position[0], position[1]);
    s.free_camera = true;
    s.weather.enabled = false;
    s.wind = 0.0;
    let aim = [position[0], level as f32 + 10.0];
    gpu.advance_environment(&mut s)?;
    let baseline = matter(&gpu, &s)?;
    s.weapon = Weapon::Freezer;
    steps(&mut gpu, &mut s, aim, 180, true)?;
    let mut frozen = matter(&gpu, &s)?;
    ensure!(
        frozen.0 == baseline.0,
        "freezing changed volume: {:?} -> {:?}",
        baseline,
        frozen
    );
    ensure!(
        frozen.1 > 4096 * 8,
        "freezer did not produce a walkable ice patch: {:?}",
        frozen
    );
    let pixels = s
        .world
        .chunks
        .values()
        .flat_map(|c| c.cells.iter())
        .filter(|&&m| m == 13)
        .count();
    ensure!(pixels > 8, "GPU ice did not enter CPU terrain/collision");
    // Drop the real player capsule onto the frozen surface, then let Rapier settle.
    let deck = (level - 2..level + 8)
        .find(|&y| s.world.get(position[0] as i32, y) == Some(13))
        .ok_or_else(|| anyhow::anyhow!("freezer did not form surface ice"))?;
    let camera = s.camera;
    s.thermal.cold.clear();
    s.teleport(position[0], deck as f32 - 25.0);
    s.free_camera = false;
    steps(&mut gpu, &mut s, aim, 60, false)?;
    ensure!(
        (19..=23).any(|offset| s
            .physics
            .point_actor_solid(s.player.x, s.player.y + offset as f32))
            || s.world.get(s.player.x as i32, (s.player.y + 20.0) as i32) == Some(13),
        "player fell through GPU-created ice: y={} deck={} grounded={}",
        s.player.y,
        deck,
        s.player.grounded
    );
    frozen = matter(&gpu, &s)?;
    ensure!(frozen.0 == baseline.0, "walking on ice changed mass");
    s.camera = camera;
    let frame = capture::read_frame(&mut gpu, &mut s, aim)?;
    capture::write_ppm(
        "/tmp/strata-lake-frozen.ppm",
        gpu.config.width,
        gpu.config.height,
        &frame,
    )?;
    // Save/checkpoint must include the exact integer ice quantity and thermal energy.
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut s.world)?;
    let thermal = s.world.water_thermal.clone();
    ensure!(
        !thermal.is_empty() || s.physics.props.iter().any(|p| p.thermal.is_some()),
        "thermal checkpoint is empty"
    );
    let snapshot = strata_native::save::Snapshot::capture(&s)?;
    let mut restored = snapshot.restore()?;
    ensure!(
        restored.world.water_thermal == thermal,
        "thermal state did not round-trip"
    );
    gpu.environment
        .reset(&gpu.device, &gpu.queue, restored.tick);
    restored.free_camera = true;
    restored.weather.enabled = false;
    restored.thermal.cold.clear();
    restored.teleport(position[0], position[1]);
    restored.free_camera = true;
    restored.camera = s.camera;
    restored.weapon = Weapon::Flamethrower;
    gpu.advance_environment(&mut restored)?;
    let loaded = matter(&gpu, &restored)?;
    ensure!(
        loaded == frozen,
        "load changed frozen quantity: {:?} != {:?}",
        loaded,
        frozen
    );
    // Crystal accretion now spreads beyond the core. Sweep the real flame over
    // that wider patch instead of heating only its original central pixel.
    for dx in [-16.0, -8.0, 0.0, 8.0, 16.0].into_iter().cycle().take(15) {
        steps(&mut gpu, &mut restored, [aim[0] + dx, aim[1]], 120, true)?;
    }
    let melted = matter(&gpu, &restored)?;
    ensure!(
        melted.0 == baseline.0,
        "melting changed volume: {:?} -> {:?}",
        baseline,
        melted
    );
    ensure!(
        melted.1 < frozen.1 / 2,
        "flamethrower did not melt enough ice: {:?} -> {:?}",
        frozen,
        melted
    );
    let frame = capture::read_frame(&mut gpu, &mut restored, aim)?;
    capture::write_ppm(
        "/tmp/strata-lake-melted.ppm",
        gpu.config.width,
        gpu.config.height,
        &frame,
    )?;
    println!(
        "THERMAL GAMEPLAY PASS: generated lake; Freezer -> {} ice units / {} terrain cells; player stands on ice; save/load exact; Flamethrower -> {} ice units; total matter {} units",
        frozen.1, pixels, melted.1, melted.0
    );
    Ok(())
}
