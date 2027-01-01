use strata_native::{
    catalog,
    cut_texture::{CutTexture, Kind},
    editor_assets::MaterialAsset,
    stone_structure::Profile,
};
#[test]
fn textures_and_fracture_save_independently_and_reject_invalid_values() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("catalog");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("materials.json"), catalog::MATERIALS_JSON).unwrap();
    std::fs::write(dir.join("objects.json"), catalog::OBJECTS_JSON).unwrap();
    catalog::initialize(Some(&dir)).unwrap();
    let mut m = MaterialAsset::from_definition(catalog::get().definition(6));
    for kind in [Kind::Sand, Kind::Gravel, Kind::Inclusions] {
        let t = CutTexture {
            seed: 771,
            relief: 1.7,
            edge_width: 23.0,
            ..CutTexture::preset(kind)
        };
        m.definition.cut_texture = t;
        m.definition.stone_structure = Some(Profile {
            enabled: false,
            fracture_enabled: true,
            ..Default::default()
        });
        m.save_live(root.path()).unwrap();
        let loaded = catalog::Catalog::load(&dir).unwrap();
        assert_eq!(loaded.definition(6).cut_texture, t);
        assert!(loaded.material(6).structured_stone);
        m.definition
            .stone_structure
            .as_mut()
            .unwrap()
            .fracture_enabled = false;
        m.save_live(root.path()).unwrap();
        let loaded = catalog::Catalog::load(&dir).unwrap();
        assert!(!loaded.material(6).structured_stone);
        assert_eq!(loaded.definition(6).cut_texture, t);
        m.definition.cut_texture.enabled = Some(false);
        m.save_live(root.path()).unwrap();
        assert!(
            !catalog::Catalog::load(&dir)
                .unwrap()
                .definition(6)
                .cut_texture
                .active()
        );
        assert_eq!(catalog::get().definition(6).cut_texture.kind, kind);
    }
    let old: CutTexture =
        serde_json::from_str(r#"{"contrast":0.42,"scale":0.125,"coverage":0.62}"#).unwrap();
    assert!(old.active());
    assert_eq!(old.kind, Kind::Inclusions);
    for value in [
        CutTexture {
            relief: f32::NAN,
            ..old
        },
        CutTexture {
            edge_width: 0.0,
            ..old
        },
        CutTexture { seed: 65536, ..old },
    ] {
        assert!(!value.valid());
    }
}
#[test]
fn appearance_height_and_chip_fitting_do_not_change_matter() {
    let base = [120, 130, 140];
    for kind in [Kind::Sand, Kind::Gravel, Kind::Inclusions] {
        let t = CutTexture::preset(kind);
        assert!(
            CutTexture { contrast: 0.0, ..t }.active(),
            "explicit on must retain relief at zero contrast"
        );
        let mut varied = std::collections::BTreeSet::new();
        for y in 0..80 {
            for x in 0..120 {
                let (c, h) = t.surface([x, y], 137, base, |_| 8.0, |_| true);
                assert!((0.0..=1.0).contains(&h));
                varied.insert(c);
                let (_, flat) =
                    CutTexture { relief: 0.0, ..t }.surface([x, y], 137, base, |_| 8.0, |_| true);
                assert_eq!(flat, 1.0);
                if kind == Kind::Inclusions {
                    // Denying every candidate yields the same quiet matrix everywhere.
                    let denied = t.surface([x, y], 137, base, |_| 8.0, |_| false);
                    let none = CutTexture { coverage: 0.0, ..t }.surface(
                        [x, y],
                        137,
                        base,
                        |_| 8.0,
                        |_| true,
                    );
                    assert_eq!(denied, none);
                }
            }
        }
        assert!(varied.len() > 3, "{kind:?} is flat");
    }
}
