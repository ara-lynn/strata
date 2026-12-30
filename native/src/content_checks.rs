//! Real GPU check of a live atlas update without recreating Renderer or Simulation.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use std::sync::Arc;
use strata_native::{
    game_data::{self, LiveData},
    simulation::Simulation,
    weapons::Weapon,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.weather.enabled = false;
    let aim = [sim.player.x + 80.0, sim.player.y + 5.0];
    let old = game_data::live();
    let table = strata_native::catalog::get().material_table() as *const _;
    let before = capture::read_frame(&mut gpu, &mut sim, aim)?;
    let mut atlases = old.atlases.clone();
    for pixel in &mut atlases[0] {
        if *pixel >> 24 != 0 {
            *pixel = (*pixel & 0xff000000) | 0x00ff00ff;
        }
    }
    let mut weapons = old.weapons.clone();
    weapons[0].cooldown = 0.42;
    let next = Arc::new(LiveData {
        gravity_gun: old.gravity_gun,
        blast_impulse: strata_native::weapon_data::BlastImpulseProfile {
            reference_radius: 16.0,
            scale_range: [1.0, 3.0],
        }
        .compile()?,
        effects: old.effects,
        atlas: atlases.iter().flatten().copied().collect(),
        atlases,
        weapons,
    });
    gpu.reload_actor_atlas(&next.atlas);
    game_data::install_live(next.clone());
    ensure!(
        Weapon::Launcher.cooldown() == 0.42,
        "weapon snapshot was not replaced"
    );
    ensure!(
        strata_native::weapons::blast_impulse(32.0) == 2.0,
        "weapon blast curve was not replaced"
    );
    ensure!(
        strata_native::actor::atlas() == next.atlases[0],
        "CPU atlas was not replaced"
    );
    ensure!(
        std::ptr::eq(table, strata_native::catalog::get().material_table()),
        "physical table changed during presentation reload"
    );
    let after = capture::read_frame(&mut gpu, &mut sim, aim)?;
    let changed = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    gpu.reload_actor_atlas(&old.atlas);
    let original_scale = old.blast_impulse.scale(32.0);
    game_data::install_live(old);
    ensure!(
        strata_native::weapons::blast_impulse(32.0) == original_scale,
        "blast curve did not restore"
    );
    let restored = capture::read_frame(&mut gpu, &mut sim, aim)?;
    ensure!(
        changed > 40,
        "live sprite did not appear on GPU: {changed} pixels"
    );
    ensure!(
        before == restored,
        "restoring the original atlas changed the frame"
    );
    capture::write_ppm("/tmp/strata-content-reload.ppm", 800, 600, &after)?;
    println!(
        "GPU CONTENT PASS: {changed} pixels changed, original frame restored exactly; physical table retained; live weapon impulse curve applied/restored"
    );
    Ok(())
}
