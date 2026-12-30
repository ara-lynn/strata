//! STRATA weather recipes. Parsed at package load; never interpreted per drop.
//! Motion, collision, water ownership and forecast budgets remain unchanged.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeatherProfile {
    #[serde(default)]
    pub snow: SnowfallProfile,
    pub version: u32,
    pub max_drops: usize,
    pub noise_salt: u32,
    pub rain: RainProfile,
    pub drips: DripProfile,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RainProfile {
    #[serde(default)]
    pub region: Option<[i32; 2]>,
    pub enabled: bool,
    pub attempts_per_tick: u32,
    pub patch_scale: f64,
    pub patch_y: f64,
    pub patch_threshold: f64,
    pub surface_margin: i32,
    pub spawn_clearance: i32,
    pub initial_wind_scale: f32,
    pub initial_fall_speed: f32,
    pub speed_variants: u32,
    pub lifetime: f32,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DripProfile {
    pub enabled: bool,
    pub period_ticks: u64,
    pub hash_lane: i32,
    pub min_depth: i32,
    pub ceiling_materials: Vec<u8>,
    pub initial_fall_speed: f32,
    pub lifetime: f32,
}
/// Game-authored snowfall emission and initial terrain cover. Runtime contact
/// capacity and the snow material's mechanics belong to their existing models.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SnowfallProfile {
    pub enabled: bool,
    pub noise_salt: u32,
    pub spawn_limit: usize,
    pub attempts_per_tick: u32,
    pub initial_wind_scale: f32,
    pub initial_fall_speed: f32,
    pub speed_variants: u32,
    pub lifetime: f32,
    pub blanket_depth: [u8; 2],
}
impl Default for SnowfallProfile {
    fn default() -> Self {
        static LEGACY: OnceLock<SnowfallProfile> = OnceLock::new();
        LEGACY
            .get_or_init(|| {
                serde_json::from_str(include_str!("../../games/strata/compat/snowfall-v1.json"))
                    .expect("bundled legacy snowfall profile")
            })
            .clone()
    }
}
impl SnowfallProfile {
    pub fn valid(&self) -> bool {
        (1..=crate::snow::MAX_FLAKES).contains(&self.spawn_limit)
            && self.attempts_per_tick <= 16
            && self.spawn_limit - 1 + self.attempts_per_tick as usize <= crate::snow::MAX_FLAKES
            && (1..=37).contains(&self.speed_variants)
            && self.initial_wind_scale.is_finite()
            && (0.0..=8.0).contains(&self.initial_wind_scale)
            && self.initial_fall_speed.is_finite()
            && self.initial_fall_speed >= 0.0
            && self.initial_fall_speed + (self.speed_variants - 1) as f32 <= 36.0
            && self.lifetime.is_finite()
            && self.lifetime > 0.0
            && self.lifetime <= 30.0
            && self.blanket_depth[0] <= self.blanket_depth[1]
            && self.blanket_depth[1] <= 8
    }
}
/// Validated recipe plus a dense material-membership table. No string/Vec lookup
/// or allocation is needed when searching for a drip ceiling.
pub struct CompiledWeather {
    pub profile: WeatherProfile,
    ceiling: [bool; 256],
}
impl CompiledWeather {
    #[inline]
    pub fn supports_drip(&self, material: u8) -> bool {
        self.ceiling[usize::from(material)]
    }
}
impl Default for WeatherProfile {
    fn default() -> Self {
        static LEGACY: OnceLock<WeatherProfile> = OnceLock::new();
        LEGACY
            .get_or_init(|| {
                serde_json::from_str(include_str!("../../games/strata/compat/weather-v1.json"))
                    .expect("bundled legacy weather profile")
            })
            .clone()
    }
}
impl WeatherProfile {
    pub fn compile(&self, material_exists: impl Fn(u8) -> bool) -> Result<CompiledWeather> {
        let r = &self.rain;
        ensure!(
            r.region
                .is_none_or(|[a, b]| a >= 0 && a < b && b <= crate::terrain::WIDTH),
            "invalid rain region"
        );
        let d = &self.drips;
        ensure!(self.snow.valid(), "invalid snowfall recipe");
        ensure!(self.version == 1, "unsupported weather profile version");
        ensure!(
            (1..=1200).contains(&self.max_drops),
            "invalid weather drop budget"
        );
        ensure!(
            r.attempts_per_tick <= 16 && (1..=1024).contains(&r.speed_variants),
            "invalid rain spawn count"
        );
        ensure!(
            r.patch_scale.is_finite()
                && (0.000001..=1.0).contains(&r.patch_scale)
                && r.patch_y.is_finite()
                && r.patch_y.abs() <= 1e6
                && r.patch_threshold.is_finite()
                && (-1.0..=1.0).contains(&r.patch_threshold),
            "invalid rain patch profile"
        );
        ensure!(
            (0..=64).contains(&r.surface_margin) && (0..=64).contains(&r.spawn_clearance),
            "invalid rain surface clearance"
        );
        ensure!(
            r.initial_wind_scale.is_finite()
                && (0.0..=8.0).contains(&r.initial_wind_scale)
                && r.initial_fall_speed.is_finite()
                && (0.0..=220.0).contains(&r.initial_fall_speed)
                && r.initial_fall_speed + (r.speed_variants - 1) as f32 <= 220.0,
            "invalid rain initial velocity"
        );
        ensure!(
            (1..=36000).contains(&d.period_ticks) && (0..=65536).contains(&d.min_depth),
            "invalid cave drip period/depth"
        );
        ensure!(
            d.initial_fall_speed.is_finite() && (0.0..=220.0).contains(&d.initial_fall_speed),
            "invalid cave drip velocity"
        );
        ensure!(
            [r.lifetime, d.lifetime]
                .into_iter()
                .all(|v| v.is_finite() && v > 0.0 && v <= 30.0),
            "invalid weather lifetime"
        );
        ensure!(
            !d.ceiling_materials.is_empty() && d.ceiling_materials.len() <= 254,
            "invalid drip ceiling materials"
        );
        let mut ceiling = [false; 256];
        for &m in &d.ceiling_materials {
            ensure!(
                m != 0 && m != 255 && material_exists(m) && !ceiling[usize::from(m)],
                "invalid/duplicate drip ceiling material: {m}"
            );
            ceiling[usize::from(m)] = true;
        }
        Ok(CompiledWeather {
            profile: self.clone(),
            ceiling,
        })
    }
}
#[inline]
pub fn get() -> &'static CompiledWeather {
    &crate::game_data::initial().weather
}
