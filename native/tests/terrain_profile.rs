mod common;
use strata_native::{
    editor::{Editor, MapTool, TerrainLayer},
    simulation::Simulation,
    terrain_profile::height,
};
fn fixture() -> Simulation {
    let mut s = common::legacy_scene();
    s.world.chunks.clear();
    for y in 5..16 {
        for x in 0..3 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            c.modified = true;
            s.world.chunks.insert((x, y), c);
        }
    }
    s
}
fn rect(e: &mut Editor, s: &mut Simulation, a: [f32; 2], b: [f32; 2]) {
    e.tool = MapTool::Rectangle;
    e.begin(s, a);
    e.drag(s, b);
    e.end(s);
}
#[test]
fn painted_erased_and_undone_surface_uses_cells_and_backing() {
    let mut s = fixture();
    let mut e = Editor::default();
    e.material = 2;
    let original = s.world.terrain.surface(127);
    let top = original - 120;
    let bottom = original + 200;
    assert_eq!(height(&s.world, 127, top - 40, bottom), bottom);
    rect(
        &mut e,
        &mut s,
        [120.0, top as f32],
        [135.0, (top + 90) as f32],
    );
    assert_eq!(height(&s.world, 127, top - 40, bottom), top);
    e.set_terrain_layer(TerrainLayer::GroundOnly);
    e.erase_rectangle = true;
    rect(
        &mut e,
        &mut s,
        [120.0, top as f32],
        [135.0, (top + 90) as f32],
    );
    assert_eq!(
        height(&s.world, 127, top - 40, bottom),
        top,
        "backing still encloses the cave"
    );
    e.set_terrain_layer(TerrainLayer::GroundAndBackground);
    rect(
        &mut e,
        &mut s,
        [120.0, top as f32],
        [135.0, (top + 90) as f32],
    );
    assert_eq!(
        height(&s.world, 127, top - 40, bottom),
        bottom,
        "old generated surface must not remain"
    );
    e.undo(&mut s);
    assert_eq!(height(&s.world, 127, top - 40, bottom), top);
    e.redo(&mut s);
    assert_eq!(height(&s.world, 127, top - 40, bottom), bottom);
    let restored = strata_native::save::Snapshot::capture(&s)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(height(&restored.world, 127, top - 40, bottom), bottom);
}
#[test]
fn unloaded_overhead_is_not_misinterpreted_as_an_open_sky() {
    let s = Simulation::new(137);
    let original = s.world.terrain.surface(9000);
    assert_eq!(
        height(&s.world, 9000, original + 300, original + 812),
        original
    );
}
