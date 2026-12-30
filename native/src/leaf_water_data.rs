//! STRATA's leaf-surface recipe. Numerical evolution belongs to the engine;
//! contact geometry/budgets and mapping waterlogging to Grain stay in the adapter.
use crate::engine::surface_float::Profile;
use anyhow::{Result, ensure};
use std::sync::OnceLock;
#[derive(Clone, Copy, Debug)]
pub struct CompiledProfile(Profile);
impl CompiledProfile {
    pub fn data(&self) -> &Profile {
        &self.0
    }
}
pub fn compile(p: Profile) -> Result<CompiledProfile> {
    ensure!(
        p.valid()
            && p.drying_rate <= 100.0
            && p.max_wet_time <= 3600.0
            && p.hold_time_base + p.hold_time_spread <= 3600.0
            && p.saturation_time <= 3600.0
            && p.lateral_drag <= 100.0
            && p.max_flow_speed <= 1000.0
            && p.flow_coupling <= 4.0
            && p.wind_coupling <= 4.0
            && p.surface_offset <= 16.0
            && p.bob_angular_frequency <= 100.0
            && p.bob_amplitude <= 4.0
            && p.surface_offset + p.bob_amplitude <= 1.6
            && p.surface_relaxation <= 1000.0
            && p.sink_speed <= 1000.0
            && p.soaked_sink_increment <= 1000.0
            && p.sink_seed_step <= 100.0,
        "invalid leaf water profile"
    );
    Ok(CompiledProfile(p))
}
pub fn legacy() -> Profile {
    static DATA: OnceLock<Profile> = OnceLock::new();
    *DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../games/strata/compat/leaf-water-v1.json"))
            .expect("legacy leaf water")
    })
}
