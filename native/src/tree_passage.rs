//! STRATA's fallen-wood policy. Geometry/contact filtering lives in engine.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub speed_scale: f32,
    pub support_skin: f32,
    pub min_up_normal: f32,
}
impl Default for Settings {
    fn default() -> Self {
        static LEGACY: std::sync::OnceLock<Settings> = std::sync::OnceLock::new();
        *LEGACY.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../games/strata/compat/tree-passage-v1.json"
            ))
            .expect("legacy tree passage")
        })
    }
}
impl Settings {
    pub fn valid(self) -> bool {
        self.speed_scale.is_finite()
            && (0.5..=1.0).contains(&self.speed_scale)
            && self.support_skin.is_finite()
            && (0.1..=1.5).contains(&self.support_skin)
            && self.min_up_normal.is_finite()
            && (0.2..=0.9).contains(&self.min_up_normal)
    }
}
