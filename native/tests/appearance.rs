use strata_native::appearance::{Appearance, legacy};
const CURRENT: &str = include_str!("../../games/strata/appearance.json");
#[test]
fn shipped_profile_preserves_legacy_palettes_and_fog() {
    let current = Appearance::parse(CURRENT).unwrap();
    assert!(current == *legacy());
    assert_eq!(current.foliage.bark[0], 0x3c3025);
    assert_eq!(current.grass.petals[2], 0xefb0bc);
    assert_eq!(current.needle_colors.len(), 8);
    assert_eq!(current.fog.forest.color, [104, 158, 185]);
}
#[test]
fn malformed_colors_palettes_density_and_style_collisions_are_rejected() {
    let value: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
    for bad in ["#000000", "#ffffff0", "notrgb", "#GG8811"] {
        let mut v = value.clone();
        v["foliage"]["green"][0] = bad.into();
        assert!(Appearance::parse(&v.to_string()).is_err());
    }
    let mut v = value.clone();
    v["grass"]["dry"].as_array_mut().unwrap().pop();
    assert!(Appearance::parse(&v.to_string()).is_err());
    let mut v = value.clone();
    v["fog"]["caves"]["rear"] = 1.2.into();
    assert!(Appearance::parse(&v.to_string()).is_err());
    let mut v = value.clone();
    v["foliage"]["needles"][0] = v["foliage"]["green"][0].clone();
    assert!(Appearance::parse(&v.to_string()).is_err());
    let mut v = value;
    v["unknown"] = 1.into();
    assert!(Appearance::parse(&v.to_string()).is_err());
}
#[test]
fn changing_needles_retains_historical_styles_without_growing_the_default_shader() {
    let mut v: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
    v["foliage"]["needle_history"] = serde_json::to_value(vec![vec!["#123456"; 8]]).unwrap();
    v["foliage"]["needles"] = serde_json::to_value(vec!["#235467"; 8]).unwrap();
    let changed = Appearance::parse(&v.to_string()).unwrap();
    assert!(changed.needle_colors.contains(&0x123456));
    assert!(changed.needle_colors.contains(&0x235467));
    assert!(
        legacy()
            .needle_colors
            .iter()
            .all(|c| changed.needle_colors.contains(c))
    );
    assert_eq!(
        Appearance::parse(CURRENT)
            .unwrap()
            .shader_constants()
            .matches("rgb==")
            .count(),
        8
    );
}
