//! STRATA's frozen response multipliers for existing radial grain impulses.
//! Compatibility defaults are game data, never material-ID branches in a solver.
use serde::Deserialize;
use std::sync::OnceLock;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    version: u32,
    fallback: f32,
    overrides: Vec<Row>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: u8,
    response: f32,
}
pub fn valid(response: f32) -> bool {
    response.is_finite() && (0.0..=16.0).contains(&response)
}
pub fn legacy() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let d: Legacy = serde_json::from_str(include_str!(
            "../../games/strata/compat/particle-blast-v1.json"
        ))
        .expect("legacy particle blast response");
        assert_eq!(d.version, 1);
        assert!(valid(d.fallback));
        let mut table = [d.fallback; 256];
        for row in d.overrides {
            assert!(valid(row.response));
            table[row.id as usize] = row.response;
        }
        table
    })
}
