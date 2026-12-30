//! STRATA's cosmetic effect recipes. Loading/validation happens outside a tick;
//! Effects owns a small Copy snapshot, never a global lookup per particle.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FlashStyle {
    pub color: [f32; 3],
    pub energy: f32,
    pub duration: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MuzzlePreset {
    pub radius: f32,
    pub flash: FlashStyle,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WavePreset {
    pub radius_scale: f32,
    pub radius_range: [f32; 2],
    pub duration: f32,
    pub strength_scale: f32,
    pub strength_range: [f32; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SmokePreset {
    pub radius_scale: f32,
    pub duration: f32,
    pub velocity: [f32; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImpactPreset {
    pub large_threshold: f32,
    pub small_radius: f32,
    pub large_radius_scale: f32,
    pub small_flash: FlashStyle,
    pub large_flash: FlashStyle,
    pub wave: WavePreset,
    pub smoke: SmokePreset,
}
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectPresets {
    #[serde(default = "legacy_motion_wind")]
    pub motion_wind: crate::engine::air_wake::Profile,
    #[serde(default = "legacy_motion_air")]
    pub motion_air: crate::engine::refraction::Profile,
    pub version: u32,
    pub muzzle: MuzzlePreset,
    pub impact: ImpactPreset,
}
/// Construction is restricted to the package validator; mutable raw definitions
/// cannot enter a running Effects instance without validation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledEffects(EffectPresets);
impl CompiledEffects {
    #[inline]
    pub fn data(&self) -> &EffectPresets {
        &self.0
    }
}
fn bounded(v: f32, max: f32) -> bool {
    v.is_finite() && v >= 0.0 && v <= max
}
fn duration(v: f32) -> bool {
    v.is_finite() && v > 0.0 && v <= 10.0
}
fn range(v: [f32; 2], max: f32) -> bool {
    bounded(v[0], max) && bounded(v[1], max) && v[0] <= v[1]
}
impl FlashStyle {
    fn valid(self) -> bool {
        self.color.into_iter().all(|v| bounded(v, 1.0))
            && bounded(self.energy, 32.0)
            && duration(self.duration)
    }
}
impl EffectPresets {
    pub fn compile(self) -> Result<CompiledEffects> {
        let i = self.impact;
        let w = i.wave;
        let s = i.smoke;
        ensure!(self.motion_air.valid(), "invalid motion air preset");
        ensure!(self.motion_wind.valid(), "invalid motion wind preset");
        ensure!(self.version == 1, "unsupported effect preset version");
        ensure!(
            bounded(self.muzzle.radius, 4096.0) && self.muzzle.flash.valid(),
            "invalid muzzle flash preset"
        );
        ensure!(
            bounded(i.large_threshold, 128.0)
                && bounded(i.small_radius, 4096.0)
                && bounded(i.large_radius_scale, 32.0)
                && i.small_flash.valid()
                && i.large_flash.valid(),
            "invalid impact flash preset"
        );
        ensure!(
            bounded(w.radius_scale, 32.0)
                && range(w.radius_range, 1024.0)
                && duration(w.duration)
                && bounded(w.strength_scale, 8.0)
                && range(w.strength_range, 32.0),
            "invalid shockwave preset"
        );
        ensure!(
            bounded(s.radius_scale, 32.0)
                && duration(s.duration)
                && s.velocity
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 512.0),
            "invalid cosmetic smoke preset"
        );
        Ok(CompiledEffects(self))
    }
    pub fn parse(text: &str) -> Result<CompiledEffects> {
        serde_json::from_str::<Self>(text)?.compile()
    }
}
pub fn legacy() -> CompiledEffects {
    static LEGACY: OnceLock<CompiledEffects> = OnceLock::new();
    *LEGACY.get_or_init(|| {
        EffectPresets::parse(include_str!("../../games/strata/compat/effects-v1.json"))
            .expect("bundled legacy effect presets")
    })
}

fn legacy_motion_air() -> crate::engine::refraction::Profile {
    static DATA: OnceLock<crate::engine::refraction::Profile> = OnceLock::new();
    *DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../games/strata/compat/motion-air-v1.json"))
            .expect("legacy motion air")
    })
}

fn legacy_motion_wind() -> crate::engine::air_wake::Profile {
    static DATA: OnceLock<crate::engine::air_wake::Profile> = OnceLock::new();
    *DATA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../games/strata/compat/motion-wind-v1.json"
        ))
        .expect("legacy motion wind")
    })
}
