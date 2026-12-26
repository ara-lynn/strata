//! Game material appearance. Values compile into shader constants at startup.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CutTexture {
    pub contrast: f32,
    pub scale: f32,
    pub coverage: f32,
    pub max_size: u8,
    pub cluster_threshold: f32,
}
impl Default for CutTexture {
    fn default() -> Self {
        Self {
            contrast: 0.0,
            scale: 0.0,
            coverage: 0.0,
            max_size: 7,
            cluster_threshold: 0.0,
        }
    }
}
impl CutTexture {
    pub fn valid(self) -> bool {
        self.contrast.is_finite()
            && (0.0..=0.6).contains(&self.contrast)
            && self.scale.is_finite()
            && (0.0..=1.0).contains(&self.scale)
            && (self.contrast == 0.0 || self.scale >= 0.02)
            && self.coverage.is_finite()
            && (0.0..=0.8).contains(&self.coverage)
            && (2..=7).contains(&self.max_size)
            && self.cluster_threshold.is_finite()
            && (0.0..=0.7).contains(&self.cluster_threshold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profile_is_disabled_and_invalid_profiles_are_rejected() {
        let legacy: CutTexture = serde_json::from_str("{}").unwrap();
        assert!(legacy.valid());
        assert_eq!(legacy.contrast, 0.0);
        assert_eq!(legacy.max_size, 7);
        assert_eq!(legacy.cluster_threshold, 0.0);
        let mut enabled = CutTexture {
            contrast: 0.28,
            scale: 0.13,
            coverage: 0.3,
            ..Default::default()
        };
        assert!(enabled.valid());
        enabled.scale = 0.0;
        assert!(!enabled.valid());
        enabled.scale = 0.13;
        enabled.coverage = f32::NAN;
        assert!(!enabled.valid());
        assert!(serde_json::from_str::<CutTexture>(r#"{"unknown":1}"#).is_err());
        let mut grouping: CutTexture = serde_json::from_str(
            r#"{"contrast":0.3,"scale":0.2,"coverage":0.72,"max_size":3,"cluster_threshold":0.2}"#,
        )
        .unwrap();
        assert!(grouping.valid());
        grouping.max_size = 1;
        assert!(!grouping.valid());
        grouping.max_size = 3;
        grouping.cluster_threshold = f32::NAN;
        assert!(!grouping.valid());
    }
}
