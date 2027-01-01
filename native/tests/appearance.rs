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

#[test]
fn cave_relief_parameters_are_bounded_and_legacy_compatible() {
    let mut v: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
    v.as_object_mut().unwrap().remove("cave_relief");
    assert_eq!(
        Appearance::parse(&v.to_string()).unwrap().cave_relief,
        Appearance::parse(CURRENT).unwrap().cave_relief
    );
    for (key, value) in [
        ("shoulder_width", 200.0),
        ("shoulder_height", -1.0),
        ("shoulder_power", 0.0),
        ("relief_scale", 0.0),
        ("relief_amplitude", 5.0),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
        v["cave_relief"][key] = value.into();
        assert!(Appearance::parse(&v.to_string()).is_err());
    }
}

#[test]
fn radial_light_and_cut_profiles_are_bounded_and_have_defaults() {
    let mut value: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
    value.as_object_mut().unwrap().remove("player_light");
    value.as_object_mut().unwrap().remove("terrain_cut");
    let defaults = Appearance::parse(&value.to_string()).unwrap();
    let shipped = Appearance::parse(CURRENT).unwrap();
    assert_eq!(defaults.player_light, shipped.player_light);
    assert_eq!(defaults.terrain_cut, shipped.terrain_cut);
    for (section, key, bad) in [
        ("player_light", "radius", 0.0),
        ("player_light", "intensity", -1.0),
        ("terrain_cut", "depth", 128.0),
        ("terrain_cut", "edge_gain", 0.0),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(CURRENT).unwrap();
        v[section][key] = bad.into();
        assert!(Appearance::parse(&v.to_string()).is_err());
    }
}
