mod common;
use strata_native::{
    editor::{Editor, MapTool, TerrainLayer},
    save::Snapshot,
    simulation::Simulation,
    terrain::AREA,
    world::World,
};
fn map() -> Simulation {
    let mut s = common::legacy_scene();
    s.world.chunks.clear();
    for cx in 0..2 {
        let mut c = s.world.terrain.generate(cx, 8);
        c.cells.fill(0);
        c.background.fill(0);
        c.anchors.fill(0);
        c.water.fill(0.0);
        s.world.chunks.insert((cx, 8), c);
    }
    s
}
fn read(s: &Simulation, p: [i32; 2]) -> (u8, u8, u8, f32) {
    let (k, i) = World::location(p[0], p[1]);
    let c = &s.world.chunks[&k];
    (c.cells[i], c.background[i], c.anchors[i], c.water[i])
}
fn rectangle(e: &mut Editor, s: &mut Simulation, a: [f32; 2], b: [f32; 2]) {
    e.tool = MapTool::Rectangle;
    e.begin(s, a);
    e.drag(s, b);
    e.end(s);
}
#[test]
fn paired_rectangle_crosses_chunks_and_undo_restores_both_layers() {
    let mut s = map();
    let mut e = Editor::default();
    e.material = 16;
    assert_eq!(e.terrain_layer(), TerrainLayer::GroundAndBackground);
    rectangle(&mut e, &mut s, [124.0, 1070.0], [132.0, 1074.0]);
    assert_eq!(read(&s, [127, 1072]), (16, 16, 16, 0.0));
    assert_eq!(read(&s, [128, 1072]), (16, 16, 16, 0.0));
    let revision = e.map_revision();
    e.mark_map_saved(revision);
    e.material = 0;
    rectangle(&mut e, &mut s, [126.0, 1071.0], [130.0, 1073.0]);
    assert_eq!(read(&s, [128, 1072]), (0, 0, 0, 0.0));
    assert_eq!(read(&s, [125, 1072]), (16, 16, 16, 0.0));
    e.undo(&mut s);
    assert_eq!(e.map_revision(), revision);
    assert!(!e.has_unsaved_changes());
    assert_eq!(read(&s, [128, 1072]), (16, 16, 16, 0.0));
    e.redo(&mut s);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(read(&restored, [128, 1072]), (0, 0, 0, 0.0));
}
#[test]
fn ground_only_carves_cave_and_keeps_background() {
    let mut s = map();
    let mut e = Editor::default();
    e.material = 2;
    rectangle(&mut e, &mut s, [120.0, 1070.0], [124.0, 1074.0]);
    e.set_terrain_layer(TerrainLayer::GroundOnly);
    e.tool = MapTool::Brush;
    e.material = 0;
    e.radius = 1;
    e.begin(&mut s, [122.0, 1072.0]);
    e.end(&mut s);
    assert_eq!(read(&s, [122, 1072]), (0, 2, 0, 0.0));
    e.undo(&mut s);
    assert_eq!(read(&s, [122, 1072]), (2, 2, 2, 0.0));
}
#[test]
fn background_only_does_not_change_solid_color_or_water() {
    let mut s = map();
    let mut e = Editor::default();
    e.material = 16;
    s.world.set_colored(122, 1072, 2, 0xaabbcc);
    let (k, i) = World::location(122, 1072);
    s.world.chunks.get_mut(&k).unwrap().water[i] = 0.5;
    e.set_terrain_layer(TerrainLayer::BackgroundOnly);
    e.radius = 1;
    e.begin(&mut s, [122.0, 1072.0]);
    e.end(&mut s);
    assert_eq!(read(&s, [122, 1072]), (2, 16, 2, 0.5));
    assert_eq!(s.world.color(122, 1072), 0xaabbcc);
    e.undo(&mut s);
    assert_eq!(read(&s, [122, 1072]), (2, 0, 0, 0.5));
}
#[test]
fn water_and_reactive_liquids_never_create_background() {
    for mat in [255, 18, 19] {
        let mut s = map();
        let mut e = Editor::default();
        e.material = mat;
        e.radius = 1;
        e.begin(&mut s, [122.0, 1072.0]);
        e.end(&mut s);
        let (ground, back, anchor, water) = read(&s, [122, 1072]);
        assert_eq!((back, anchor), (0, 0));
        if mat == 255 {
            assert_eq!((ground, water), (0, 1.0));
        } else {
            assert_eq!(ground, mat);
        }
        e.set_terrain_layer(TerrainLayer::BackgroundOnly);
        e.begin(&mut s, [130.0, 1072.0]);
        e.end(&mut s);
        assert_eq!(
            read(&s, [130, 1072]),
            if mat == 255 {
                (0, 0, 0, 1.0)
            } else {
                (mat, 0, 0, 0.0)
            }
        );
    }
}
#[test]
fn paired_erase_clears_existing_cave_wall_even_without_solid() {
    let mut s = map();
    let mut e = Editor::default();
    let c = s.world.chunks.get_mut(&(0, 8)).unwrap();
    c.background.fill(2);
    e.tool = MapTool::Brush;
    e.material = 0;
    e.radius = 1;
    e.begin(&mut s, [122.0, 1072.0]);
    e.end(&mut s);
    assert_eq!(read(&s, [122, 1072]), (0, 0, 0, 0.0));
    e.undo(&mut s);
    assert_eq!(read(&s, [122, 1072]), (0, 2, 0, 0.0));
    assert_eq!(s.world.chunks[&(0, 8)].cells.len(), AREA);
}

#[test]
fn sampler_respects_layer_and_visible_material_priority() {
    let mut s = map();
    let mut e = Editor::default();
    let (key, i) = World::location(122, 1072);
    s.world.set(122, 1072, 16);
    let c = s.world.chunks.get_mut(&key).unwrap();
    c.background[i] = 2;
    c.water[i] = 0.8;
    assert_eq!(e.sampled_material(&s, [122.8, 1072.9]), Some(16));
    e.set_terrain_layer(TerrainLayer::BackgroundOnly);
    assert_eq!(e.sampled_material(&s, [122.8, 1072.9]), Some(2));
    e.set_terrain_layer(TerrainLayer::GroundAndBackground);
    s.world.set(122, 1072, 0);
    assert_eq!(e.sampled_material(&s, [122.0, 1072.0]), Some(255));
    s.world.chunks.get_mut(&key).unwrap().water[i] = 0.0;
    assert_eq!(e.sampled_material(&s, [122.0, 1072.0]), Some(2));
    e.set_terrain_layer(TerrainLayer::GroundOnly);
    assert_eq!(e.sampled_material(&s, [122.0, 1072.0]), None);
}
#[test]
fn sample_click_selects_brush_without_painting_or_history() {
    let mut s = map();
    let mut e = Editor::default();
    s.world.set(128, 1072, 16);
    let before = s.world.chunks[&(1, 8)].cells.clone();
    let revision = e.map_revision();
    e.material = 3;
    e.tool = MapTool::Sample;
    e.begin(&mut s, [128.0, 1072.0]);
    assert_eq!(e.material, 16);
    assert_eq!(e.tool, MapTool::Brush);
    assert!(!e.dragging);
    e.drag(&mut s, [140.0, 1075.0]);
    e.end(&mut s);
    assert_eq!(s.world.chunks[&(1, 8)].cells, before);
    assert_eq!(e.map_revision(), revision);
    assert!(!e.has_unsaved_changes());
}
#[test]
fn empty_invalid_and_unloaded_samples_do_not_stream_or_change_selection() {
    let mut s = map();
    let mut e = Editor::default();
    let count = s.world.chunks.len();
    e.material = 16;
    e.tool = MapTool::Sample;
    for point in [
        [122.0, 1072.0],
        [-1.0, 1072.0],
        [1024.0, 1072.0],
        [f32::NAN, 1072.0],
    ] {
        e.begin(&mut s, point);
        assert_eq!(e.material, 16);
        assert_eq!(e.tool, MapTool::Sample);
        assert!(!e.dragging);
    }
    assert_eq!(s.world.chunks.len(), count);
    assert!(!e.has_unsaved_changes());
    s.world.set(122, 1072, 2);
    e.paused = false;
    assert_eq!(e.sampled_material(&s, [122.0, 1072.0]), None);
    e.paused = true;
    e.waiting = true;
    assert_eq!(e.sampled_material(&s, [122.0, 1072.0]), None);
}
#[test]
fn sampling_at_a_chunk_seam_reads_the_correct_cell() {
    let mut s = map();
    let e = Editor::default();
    s.world.set(127, 1072, 6);
    s.world.set(128, 1072, 16);
    assert_eq!(e.sampled_material(&s, [127.99, 1072.0]), Some(6));
    assert_eq!(e.sampled_material(&s, [128.0, 1072.0]), Some(16));
}

#[test]
fn liquids_replace_colored_ground_and_water_but_preserve_backing_atomically() {
    for layer in [
        TerrainLayer::GroundAndBackground,
        TerrainLayer::GroundOnly,
        TerrainLayer::BackgroundOnly,
    ] {
        for mat in [255, 18, 19] {
            let mut s = map();
            let (key, i) = World::location(122, 1072);
            s.world.set_colored(122, 1072, 2, 0xaabbcc);
            let c = s.world.chunks.get_mut(&key).unwrap();
            c.background[i] = 6;
            c.anchors[i] = 2;
            c.water[i] = 0.375;
            let mut e = Editor::default();
            e.set_terrain_layer(layer);
            e.material = mat;
            rectangle(&mut e, &mut s, [121.0, 1071.0], [123.0, 1073.0]);
            let expected = if mat == 255 {
                (0, 6, 0, 1.0)
            } else {
                (mat, 6, 0, 0.0)
            };
            assert_eq!(
                read(&s, [122, 1072]),
                expected,
                "liquid {mat}, layer {layer:?}"
            );
            assert_eq!(s.world.color(122, 1072), 0);
            e.undo(&mut s);
            assert_eq!(read(&s, [122, 1072]), (2, 6, 2, 0.375));
            assert_eq!(s.world.color(122, 1072), 0xaabbcc);
            assert!(!e.has_unsaved_changes());
            e.redo(&mut s);
            assert_eq!(read(&s, [122, 1072]), expected);
            let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
            assert_eq!(read(&restored, [122, 1072]), expected);
        }
    }
}
