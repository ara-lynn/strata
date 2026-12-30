//! Frozen STRATA compatibility recipe, separate from engine damping algorithms.
use crate::engine::particle_motion::DampingProfile;
use serde::Deserialize;
use std::sync::OnceLock;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    version: u32,
    fallback: DampingProfile,
    overrides: Vec<Override>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Override {
    id: u8,
    profile: DampingProfile,
}
pub fn legacy() -> &'static [DampingProfile; 256] {
    static TABLE: OnceLock<[DampingProfile; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let d: Legacy = serde_json::from_str(include_str!(
            "../../games/strata/compat/particle-motion-v1.json"
        ))
        .expect("legacy particle motion");
        assert_eq!(d.version, 1);
        assert!(d.fallback.valid());
        let mut table = [d.fallback; 256];
        for row in d.overrides {
            assert!(row.profile.valid());
            table[row.id as usize] = row.profile;
        }
        table
    })
}
pub fn valid(profile: DampingProfile) -> bool {
    profile.valid() && profile.air_drag <= 100.0 && profile.floor_drag <= 100.0
}
