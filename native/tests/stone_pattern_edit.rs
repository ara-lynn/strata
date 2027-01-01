use strata_native::{
    catalog, editor_assets::MaterialAsset, engine::block_partition as cells,
    stone_structure::Profile,
};
#[test]
fn independent_pattern_settings_reload_disable_and_restore_without_touching_presets() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("catalog");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("materials.json"), catalog::MATERIALS_JSON).unwrap();
    std::fs::write(dir.join("objects.json"), catalog::OBJECTS_JSON).unwrap();
    catalog::initialize(Some(&dir)).unwrap();
    let original = catalog::get();
    let mut stone = MaterialAsset::from_definition(original.definition(2));
    let profile = Profile {
        size: Some(0.75),
        rotation: 37.0,
        width: 1.5,
        height: 0.5,
        rounding: 0.8,
        joint_width: 1.5,
        vein_depth: 1.4,
        vein_contrast: 0.65,
        seed: 19,
        ..Default::default()
    };
    stone.definition.stone_structure = Some(profile);
    stone.save_live(root.path()).unwrap();
    let first = catalog::get();
    assert_eq!(first.definition(2).stone_structure, Some(profile));
    let mut other = stone.duplicate(Some(root.path())).unwrap();
    other.id = "different_rock".into();
    other.definition.key = other.id.clone();
    let other_profile = Profile {
        size: Some(1.6),
        width: 0.8,
        height: 1.1,
        rotation: -62.0,
        rounding: 0.2,
        seed: 145,
        ..profile
    };
    other.definition.stone_structure = Some(other_profile);
    other.save_live(root.path()).unwrap();
    let latest = catalog::get();
    assert_eq!(latest.definition(2).stone_structure, Some(profile));
    assert_eq!(
        latest.definition(other.definition.id).stone_structure,
        Some(other_profile)
    );
    let samples = |p: Profile| {
        let p = p.compile();
        (0..32)
            .map(|x| p.sample([x, 115], 137, false).key)
            .collect::<Vec<_>>()
    };
    assert_ne!(samples(profile), samples(other_profile));
    stone.definition.stone_structure.as_mut().unwrap().enabled = false;
    stone.save_live(root.path()).unwrap();
    let disabled = catalog::get();
    assert!(disabled.material(2).structured_stone);
    assert!(disabled.stone_pattern(2).is_some());
    stone
        .definition
        .stone_structure
        .as_mut()
        .unwrap()
        .fracture_enabled = false;
    stone.save_live(root.path()).unwrap();
    assert!(!catalog::get().material(2).structured_stone);
    assert!(catalog::get().stone_pattern(2).is_none());
    stone.definition.stone_structure.as_mut().unwrap().enabled = true;
    stone.save_live(root.path()).unwrap();
    assert!(!catalog::get().material(2).structured_stone);
    assert!(catalog::get().stone_pattern(2).is_some());
    stone
        .definition
        .stone_structure
        .as_mut()
        .unwrap()
        .fracture_enabled = true;
    assert!(disabled.stone_pattern(other.definition.id).is_some());
    assert_eq!(
        disabled.definition(2).stone_structure.unwrap().rotation,
        37.0
    );
    stone.definition.stone_structure.as_mut().unwrap().enabled = true;
    stone.save_live(root.path()).unwrap();
    let reloaded = catalog::Catalog::load(&dir).unwrap();
    assert_eq!(reloaded.definition(2).stone_structure, Some(profile));
    assert_eq!(
        reloaded.definition(other.definition.id).stone_structure,
        Some(other_profile)
    );
    let path = root.path().join("library/materials/stone.json");
    let before = std::fs::read(&path).unwrap();
    for invalid in [
        Profile {
            rotation: f32::NAN,
            ..profile
        },
        Profile {
            size: Some(8.0),
            ..profile
        },
        Profile {
            rounding: 2.0,
            ..profile
        },
        Profile {
            vein_depth: -1.0,
            ..profile
        },
        Profile {
            width: 0.0,
            ..profile
        },
        Profile {
            height: 5.0,
            ..profile
        },
        Profile {
            size: Some(1.0),
            width: 3.0,
            ..profile
        },
    ] {
        stone.definition.stone_structure = Some(invalid);
        assert!(stone.save_live(root.path()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    assert_eq!(
        original.definition(2).stone_structure.unwrap().rotation,
        0.0,
        "old leases changed"
    );
    stone.definition.stone_structure = Some(Profile {
        size: Some(0.1),
        ..Default::default()
    });
    stone.save_live(root.path()).unwrap();
    tiny_blast_quantity();
}
#[test]
fn transformed_cells_remain_bounded_at_world_edges_and_share_local_ownership() {
    for size in [0.5, 0.75, 1.0, 1.4, 2.0] {
        for angle in [-180.0, -73.0, -30.0, 0.0, 37.0, 90.0, 135.0] {
            let p = Profile {
                size: Some(size),
                rotation: angle,
                ..Default::default()
            }
            .compile();
            for [ox, oy] in [[-100, -100], [120, 120], [16150, 4950]] {
                for y in oy..oy + 24 {
                    for x in ox..ox + 28 {
                        let c = p.sample([x, y], 137, true);
                        let b = c.bounds;
                        assert!(
                            x >= b[0] && x < b[2] && y >= b[1] && y < b[3],
                            "point outside transformed bounds {size} {angle}"
                        );
                        assert!((b[2] - b[0]) * (b[3] - b[1]) <= 24000);
                        let n = p.sample([x + 1, y], 137, false);
                        if n.key == c.key {
                            assert_eq!(n.bounds, b, "bounds depend on query point");
                        }
                    }
                }
            }
        }
    }
    for size in [1, 2] {
        let t = cells::Transform::new(size as f32, 0.0);
        for p in [[-33, -19], [0, 0], [16380, 5119]] {
            let h = cells::hash(p, 137 ^ 317);
            let expected = [
                (p[0] * 256 + 128 + (h & 127) as i32 - 64).div_euclid(size),
                (p[1] * 256 + 128 + ((h >> 8) & 127) as i32 - 64).div_euclid(size),
            ];
            assert_eq!(t.point(p, 137), expected);
        }
    }
}
#[test]
fn corner_rounding_and_veins_change_the_surface_without_reassigning_matter() {
    let base = [98, 115, 132];
    let plain = Profile::default().compile();
    let round = Profile {
        rounding: 1.0,
        ..Default::default()
    }
    .compile();
    let veins = Profile {
        joint_width: 3.0,
        vein_contrast: 0.4,
        ..Default::default()
    }
    .compile();
    let mut changed = 0;
    let mut wider = 0;
    for y in 0..60 {
        for x in 0..80 {
            assert_eq!(
                plain.sample([x, y], 137, false).key,
                round.sample([x, y], 137, false).key
            );
            changed +=
                usize::from(plain.color([x, y], 137, base) != round.color([x, y], 137, base));
            wider += usize::from(plain.color([x, y], 137, base) != veins.color([x, y], 137, base));
        }
    }
    assert!(changed > 100);
    assert!(wider > 1000);
    let old: Profile = serde_json::from_str(
        r#"{"scale":2,"edge_width":28,"joint_strength":0.7,"joint_width":1.0}"#,
    )
    .unwrap();
    assert!(old.enabled);
    assert_eq!(old.size(), 2.0);
    assert_eq!(old.rounding, 0.0);
}

#[test]
fn vein_depth_changes_relief_and_does_not_recolor_or_reassign_cells() {
    let a = Profile {
        vein_depth: 0.0,
        ..Default::default()
    }
    .compile();
    let b = Profile {
        vein_depth: 1.8,
        ..Default::default()
    }
    .compile();
    let mut changes = 0;
    for y in 0..40 {
        for x in 0..60 {
            let aa = a.surface([x, y], 137, [90, 100, 110]);
            let bb = b.surface([x, y], 137, [90, 100, 110]);
            assert_eq!(aa.0, bb.0);
            assert_eq!(aa.1, 1.0);
            changes += usize::from(bb.1 < 0.9);
        }
    }
    assert!(changes > 1000);
}

#[test]
fn tiny_and_flat_patterns_have_safe_bounds() {
    let tiny = Profile {
        size: Some(0.1),
        ..Default::default()
    };
    assert!(tiny.valid());
    let flat = Profile {
        size: Some(0.5),
        width: 4.0,
        height: 0.2,
        ..Default::default()
    };
    assert!(flat.valid());
    let c = flat.compile().sample([120, 120], 137, true);
    assert!((c.bounds[2] - c.bounds[0]) > 8 * (c.bounds[3] - c.bounds[1]));
    for (w, h) in [(0.01, 0.01), (0.01, 2.0), (2.0, 0.01), (0.1, 0.3)] {
        for angle in [-135.0, -47.0, 0.0, 62.0, 179.0] {
            let t = cells::Transform::stretched(w, h, angle);
            for p in [[-100, -100], [16_380, 5119], [100, 100]] {
                let c = cells::transformed(p, u32::MAX, t, true);
                assert!(
                    p[0] >= c.bounds[0]
                        && p[0] < c.bounds[2]
                        && p[1] >= c.bounds[1]
                        && p[1] < c.bounds[3]
                );
                assert!(c.edge.is_finite());
                assert!((c.bounds[2] - c.bounds[0]) * (c.bounds[3] - c.bounds[1]) <= 24000);
            }
        }
    }
}

fn tiny_blast_quantity() {
    use strata_native::{physics::Physics, simulation::Simulation};
    // Tiny pattern: bounded work/output without losing source matter.
    let mut s = Simulation::new(137);
    s.physics = Physics::new(10.0, 10.0);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..3 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(2);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    let count = s.chip_stones([160.0, 160.0], 64.0, false);
    assert!(count > 0);
    assert!(s.physics.props.len() <= 24 && count <= 24000);
    assert_eq!(
        s.world
            .chunks
            .values()
            .flat_map(|c| &c.cells)
            .filter(|m| **m == 2)
            .count()
            + s.physics.mineral_units()
            + s.grains.len(),
        9 * 16384
    );
}
