use strata_native::{
    editor::{Editor, MapTool},
    engine::environment::{classify, smooth},
    environment_regions::{self, Region},
    save::Snapshot,
    simulation::Simulation,
};
fn sky(w: usize, h: usize, solid: &[bool]) -> Vec<bool> {
    let mut out = vec![false; w * h];
    for x in 0..w {
        let mut open = true;
        for y in 0..h {
            open &= !solid[y * w + x];
            out[y * w + x] = open;
        }
    }
    out
}
#[test]
fn open_valley_and_wide_overhang_stay_outdoors_but_a_narrow_tunnel_does_not() {
    let (w, h) = (80, 40);
    let mut solid = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            solid[y * w + x] = (x < 8 || x > 72) && y > 6 || y >= 38;
        }
    }
    let a = classify(w, h, &solid, &sky(w, h, &solid));
    assert_eq!(a[35 * w + 40], 0, "deep open valley must retain sky");
    for y in 10..12 {
        for x in 20..51 {
            solid[y * w + x] = true;
        }
    }
    let a = classify(w, h, &solid, &sky(w, h, &solid));
    assert!(
        a[23 * w + 35] < 40,
        "wide overhang is still outdoors: {}",
        a[23 * w + 35]
    );
    let mut cave = vec![false; w * h];
    for y in 0..h {
        for x in 20..w {
            cave[y * w + x] = y < 14 || y >= 16;
        }
    }
    let a = classify(w, h, &cave, &sky(w, h, &cave));
    assert_eq!(
        a[14 * w + 55],
        255,
        "sky connectivity alone cannot flood a cave"
    );
}
#[test]
fn smoothing_is_bounded_constant_preserving_and_removes_a_hard_seam() {
    let mut c = vec![255; 48 * 48];
    smooth(48, 48, &mut c, 3);
    assert!(c.iter().all(|v| *v == 255));
    let mut c = vec![0; 48 * 48];
    for y in 0..48 {
        for x in 24..48 {
            c[y * 48 + x] = 255;
        }
    }
    smooth(48, 48, &mut c, 2);
    let row = &c[24 * 48..25 * 48];
    assert!(row.windows(2).all(|v| v[0] <= v[1]));
    assert!(row[23] > 0 && row[24] < 255);
    assert_eq!(row[10], 0);
    assert_eq!(row[38], 255);
}
#[test]
fn brush_is_one_undo_preserves_geometry_and_survives_save_restart() {
    let mut s = Simulation::new(137);
    let mut e = Editor::default();
    e.tool = MapTool::Environment;
    e.environment_region = Region::Outside;
    e.environment_radius = 32;
    let geometry: Vec<_> = s
        .world
        .chunks
        .iter()
        .map(|(&k, _)| (k, s.world.chunks.shared(&k).unwrap()))
        .collect();
    let props = s.physics.props.len();
    e.begin(&mut s, [120.0, 1100.0]);
    for x in (124..260).step_by(8) {
        e.drag(&mut s, [x as f32, 1100.0]);
    }
    assert!(e.has_unsaved_changes());
    e.end(&mut s);
    let after = s.map_metadata.environment.clone();
    assert!(after.cells.len() > 10);
    let key = environment_regions::key(128, 1104).unwrap();
    assert_eq!(after.get(key), Region::Outside);
    for (k, c) in &geometry {
        assert!(s.world.chunks.is_current(k, c));
    }
    assert_eq!(s.physics.props.len(), props);
    e.undo(&mut s);
    assert!(s.map_metadata.environment.cells.is_empty());
    assert!(!e.has_unsaved_changes());
    e.redo(&mut s);
    assert_eq!(s.map_metadata.environment.cells, after.cells);
    e.set_environment_feather(&mut s, 64);
    let revision = e.map_revision();
    e.mark_map_saved(revision);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(restored.map_metadata.environment.cells, after.cells);
    assert_eq!(restored.map_metadata.environment.feather, 64);
    e.environment_region = Region::Cave;
    e.begin(&mut s, [128.0, 1104.0]);
    assert!(e.cancel_move(&mut s));
    assert_eq!(s.map_metadata.environment.cells, after.cells);
    assert!(!e.has_unsaved_changes());
    e.environment_region = Region::Auto;
    e.begin(&mut s, [128.0, 1104.0]);
    e.end(&mut s);
    assert_eq!(s.map_metadata.environment.get(key), Region::Auto);
    e.undo(&mut s);
    assert_eq!(s.map_metadata.environment.get(key), Region::Outside);
}
#[test]
fn legacy_defaults_and_invalid_checkpoint_values() {
    let meta: strata_native::editor::MapMetadata =
        serde_json::from_str(r#"{"objects":{}}"#).unwrap();
    assert!(meta.environment.cells.is_empty());
    assert_eq!(meta.environment.feather, 32);
    let mut r = meta.environment;
    r.cells.insert(
        environment_regions::COLUMNS * environment_regions::ROWS,
        Region::Cave,
    );
    assert!(!r.valid(environment_regions::COLUMNS * environment_regions::ROWS));
}
