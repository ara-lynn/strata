use strata_native::{
    reactive_liquids::LAVA,
    save::Snapshot,
    simulation::Simulation,
    terrain::{CHUNK, GENERATOR_VERSION, HEIGHT, Terrain},
};
fn cell(t: &Terrain, x: i32, y: i32) -> (u8, f32) {
    let c = t.generate(x.div_euclid(CHUNK), y.div_euclid(CHUNK));
    let i = (y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize;
    (c.cells[i], c.water[i])
}
#[test]
fn surface_lake_is_flat_sealed_and_away_from_spawn() {
    for seed in [137, 4, 42] {
        let t = Terrain::with_version(seed, 6).unwrap();
        assert!(t.hydrology.surface_line(43).is_none());
        let level = t
            .hydrology
            .surface_line(340)
            .expect("demo lake near first view");
        let floor = t.surface(340);
        assert!(floor - level >= 24);
        assert_eq!(cell(&t, 340, level), (0, 1.0));
        assert_eq!(cell(&t, 340, level - 1), (0, 0.0));
        for x in (240..440).step_by(7) {
            if let Some(l) = t.hydrology.surface_line(x) {
                assert_eq!(l, level);
                let y = t.surface(x);
                assert!(y > l);
                assert_eq!(cell(&t, x, l), (0, 1.0));
                assert_eq!(cell(&t, x, y - 1), (0, 1.0));
                for d in [0, 1, 5, 12, 18] {
                    let (m, water) = cell(&t, x, y + d);
                    assert!(m != 0 && m != LAVA);
                    assert_eq!(water, 0.0);
                }
            }
        }
        for x in 190..490 {
            assert!(
                (t.surface(x + 1) - t.surface(x)).abs() <= 4,
                "stepped shore at {x}"
            );
        }
    }
}
#[test]
fn underground_lakes_have_air_above_and_solid_beds_and_lava_is_deep() {
    for seed in [137, 4, 42] {
        let t = Terrain::with_version(seed, 6).unwrap();
        let basins = &t.hydrology.basins;
        assert!(basins.len() > 80);
        assert!(basins.iter().any(|b| b.lava));
        assert!(basins.iter().any(|b| !b.lava));
        for b in basins.iter().step_by(17) {
            let x = b.center[0];
            let top = b.waterline;
            let c = b.column(x, strata_native::noise::Noise(seed)).unwrap();
            assert_eq!(cell(&t, x, top - 4), (0, 0.0));
            let (m, w) = cell(&t, x, top);
            if b.lava {
                assert_eq!(m, LAVA);
                assert_eq!(w, 0.0);
                assert!(top >= HEIGHT - 1200);
            } else {
                assert_eq!((m, w), (0, 1.0));
            }
            let mut bottom = top;
            while matches!(
                c.cell(bottom),
                strata_native::water_bodies::Cell::Water | strata_native::water_bodies::Cell::Lava
            ) {
                bottom += 1;
            }
            for d in [0, 1, 5] {
                let (mat, water) = cell(&t, x, bottom + d);
                assert!(mat == 2 || (d == 0 && mat == 12));
                assert_eq!(water, 0.0);
            }
            assert!(bottom < HEIGHT - 24);
            let chunk = t.generate(x / CHUNK, top / CHUNK);
            if b.lava {
                assert!(chunk.may_have_lava);
                assert!(!chunk.anchors.contains(&LAVA));
            }
        }
    }
}
#[test]
fn new_recipe_roundtrips_and_version_four_remains_available_for_migration() {
    let mut s = Simulation::new(137);
    let t = Terrain::with_version(137, 4).unwrap();
    assert_eq!(GENERATOR_VERSION, 7);
    assert_ne!(t.surface(340), s.world.terrain.surface(340));
    let y = s.world.terrain.surface(340);
    let key = (340 / CHUNK, y / CHUNK);
    s.world
        .chunks
        .insert(key, s.world.terrain.generate(key.0, key.1));
    s.world.set(340, y, 8);
    let mut restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    restored.world.bootstrap(340, y);
    assert_eq!(restored.world.terrain.surface(340), y);
    assert_eq!(
        restored.world.chunks[&key].water,
        s.world.chunks[&key].water
    );
    let mut json = serde_json::to_value(Snapshot::capture(&s).unwrap()).unwrap();
    json["lake_profile"]["lava_start"] = 1.into();
    let bad: Snapshot = serde_json::from_value(json).unwrap();
    assert!(bad.restore().is_err());
    assert_eq!(s.world.terrain.surface(-1), s.world.terrain.surface(0));
}
