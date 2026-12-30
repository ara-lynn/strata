//! STRATA's optional flutter definitions. Validation and legacy identity are
//! game-side; the engine only evaluates a numeric harmonic profile.
use crate::engine::flutter::FlutterProfile;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "model", rename_all = "snake_case", deny_unknown_fields)]
pub enum Definition {
    Disabled {},
    Harmonic { profile: FlutterProfile },
}
impl Definition {
    pub fn compile(self) -> Result<Option<FlutterProfile>> {
        match self {
            Self::Disabled {} => Ok(None),
            Self::Harmonic { profile: p } => {
                ensure!(
                    p.valid()
                        && p.air_drag.max() <= 100.0
                        && p.lateral_angular_frequency.max() <= 100.0
                        && p.vertical_angular_frequency.max() <= 100.0
                        && p.lateral_air_speed.max() <= 1000.0
                        && p.vertical_acceleration <= 10000.0,
                    "invalid particle flutter profile"
                );
                Ok(Some(p))
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    version: u32,
    fallback: Definition,
    overrides: Vec<Row>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: u8,
    definition: Definition,
}
pub fn legacy(id: u8) -> Definition {
    static DATA: OnceLock<Legacy> = OnceLock::new();
    let d = DATA.get_or_init(|| {
        let d: Legacy = serde_json::from_str(include_str!(
            "../../games/strata/compat/particle-flutter-v1.json"
        ))
        .expect("legacy particle flutter");
        assert_eq!(d.version, 1);
        d
    });
    d.overrides
        .iter()
        .find(|r| r.id == id)
        .map_or(d.fallback, |r| r.definition)
}
