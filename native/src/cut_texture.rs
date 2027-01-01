//! Game material appearance. Values compile into shader constants at startup.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct CutTexture {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    pub kind: Kind,
    pub relief: f32,
    pub edge_width: f32,
    pub seed: u32,
    pub contrast: f32,
    pub scale: f32,
    pub coverage: f32,
    pub max_size: u8,
    pub cluster_threshold: f32,
}
impl Default for CutTexture {
    fn default() -> Self {
        Self {
            enabled: None,
            kind: Kind::Inclusions,
            relief: 1.0,
            edge_width: 32.0,
            seed: 0,
            contrast: 0.0,
            scale: 0.0,
            coverage: 0.0,
            max_size: 7,
            cluster_threshold: 0.0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Stone,
    Sand,
    Gravel,
    #[default]
    Inclusions,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stone => "Камни · Cellular / Voronoi",
            Self::Sand => "Песок",
            Self::Gravel => "Щебень",
            Self::Inclusions => "Каменные вкрапления",
        }
    }
    pub fn code(self) -> f32 {
        match self {
            Self::Stone => 0.0,
            Self::Sand => -1.0,
            Self::Gravel => -2.0,
            Self::Inclusions => -3.0,
        }
    }
}
impl CutTexture {
    pub fn active(self) -> bool {
        self.enabled.unwrap_or(self.contrast > 0.0) && self.kind != Kind::Stone
    }
    pub fn gpu_contrast(self) -> f32 {
        if self.active() { self.contrast } else { 0.0 }
    }
    pub fn preset(kind: Kind) -> Self {
        Self {
            enabled: Some(true),
            kind,
            contrast: match kind {
                Kind::Sand => 0.22,
                Kind::Gravel => 0.38,
                _ => 0.42,
            },
            scale: match kind {
                Kind::Sand => 0.8,
                Kind::Gravel => 0.42,
                _ => 0.13,
            },
            coverage: if kind == Kind::Inclusions { 0.45 } else { 0.8 },
            relief: if kind == Kind::Sand { 0.45 } else { 1.0 },
            ..Default::default()
        }
    }

    pub fn surface(
        self,
        p: [i32; 2],
        seed: u32,
        base: [u8; 3],
        distance: impl Fn([i32; 2]) -> f32,
        fits: impl Fn([i32; 2]) -> bool,
    ) -> (u32, f32) {
        use crate::engine::grain_texture as grains;
        let inclusion = self.kind == Kind::Inclusions;
        let floor = if inclusion { 0.72 } else { 0.80 };
        let mut color = base.map(|b| f32::from(b) / 255.0 * if inclusion { 0.74 } else { 0.9 });
        let mut height = floor;
        if self.active() {
            if let Some(chip) = grains::sample(
                p,
                (-self.kind.code()) as u32,
                self.scale,
                self.coverage,
                self.max_size as i32,
                self.cluster_threshold,
                seed ^ self.seed,
            ) {
                let mut fade = 1.0;
                if inclusion {
                    let d = distance([
                        chip.origin[0] + chip.size[0] / 2,
                        chip.origin[1] + chip.size[1] / 2,
                    ]) + 1.0;
                    let t = ((d - 6.0) / (self.edge_width - 6.0)).clamp(0.0, 1.0);
                    fade = 1.0 - t * t * (3.0 - 2.0 * t);
                    for y in 0..chip.size[1] {
                        for x in 0..chip.size[0] {
                            if grains::contains([x, y], chip.size, chip.seed)
                                && !fits([chip.origin[0] + x, chip.origin[1] + y])
                            {
                                fade = 0.0;
                            }
                        }
                    }
                }
                let mut stone = std::array::from_fn::<_, 3, _>(|i| {
                    let b = f32::from(base[i]) / 255.0;
                    if inclusion {
                        (b * 0.62 + [0.39, 0.43, 0.49][i] * 0.38)
                            * (1.0 + self.contrast * (0.65 + chip.variation))
                    } else {
                        b * (1.0 + self.contrast * (chip.variation * 1.3 - 0.35))
                    }
                });
                if chip.shape[1] < -0.45 {
                    stone = stone.map(|v| v * 1.08);
                }
                if chip.shape[1] > 0.45 || chip.shape[0] > 0.65 {
                    stone = stone.map(|v| v * 0.78);
                }
                for i in 0..3 {
                    color[i] += (stone[i] - color[i]) * fade;
                }
                height += (chip.height - floor) * fade;
            }
        }
        let c = color.map(|v| (v.clamp(1.0 / 255.0, 1.0) * 255.0).round() as u32);
        (
            (c[0] << 16) | (c[1] << 8) | c[2],
            (1.0 + (height - 1.0) * self.relief).clamp(0.0, 1.0),
        )
    }
    pub fn valid(self) -> bool {
        self.relief.is_finite()
            && (0.0..=2.0).contains(&self.relief)
            && self.edge_width.is_finite()
            && (8.0..=48.0).contains(&self.edge_width)
            && self.seed <= 65535
            && self.contrast.is_finite()
            && (0.0..=0.6).contains(&self.contrast)
            && self.scale.is_finite()
            && (0.0..=1.0).contains(&self.scale)
            && (!self.active() || self.scale >= 0.02)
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
