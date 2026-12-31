use strata_native::{
    editor::{BrushShape, Editor, MapTool, TerrainLayer},
    engine::brush_noise::NoiseBrush,
    physics::Physics,
    save::Snapshot,
    simulation::Simulation,
    world::World,
};
fn fixture() -> Simulation {
    let mut s = Simulation::new(137);
    s.world = World::new(137);
    for cy in 0..3 {
        for cx in 0..3 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(6);
            c.anchors.fill(0);
            c.water.fill(0.0);
            for y in 0..128 {
                for x in 0..128 {
                    let i = (y * 128 + x) as usize;
                    if cx * 128 + x < 128 {
                        c.cells[i] = 2;
                        c.anchors[i] = 2;
                    }
                    if cy * 128 + y >= 160 {
                        c.background[i] = 2;
                    }
                }
            }
            s.world.chunks.insert((cx, cy), c);
        }
    }
    s.physics = Physics::new(180.0, 80.0);
    s.teleport(180.0, 80.0);
    s.camera = [0.0; 2];
    s
}
fn signature(s: &Simulation) -> Vec<(u8, u8, u8, u32, u32)> {
    (128..193)
        .flat_map(|y| {
            (96..161).map(move |x| {
                let (k, i) = World::location(x, y);
                let c = &s.world.chunks[&k];
                (
                    c.cells[i],
                    c.background[i],
                    c.anchors[i],
                    c.water[i].to_bits(),
                    s.world.color(x, y),
                )
            })
        })
        .collect()
}
fn brush(tool: MapTool, layer: TerrainLayer) -> Editor {
    let mut e = Editor::default();
    e.tool = tool;
    e.set_terrain_layer(layer);
    e.radius = 24;
    e.noise.scale = 6.0;
    e.noise.strength = 10.0;
    e
}
#[test]
fn coherent_displacement_is_bounded_deterministic_and_world_aligned() {
    let n = NoiseBrush::default();
    for y in -10..300 {
        for x in 120..137 {
            let d = n.offset([x, y], 1.0);
            assert_eq!(d, n.offset([x, y], 1.0));
            assert!(d.into_iter().all(|v| v.abs() <= 5));
            assert_eq!(n.offset([x, y], 0.0), [0, 0]);
        }
    }
}
#[test]
fn ripple_crosses_chunk_seam_without_feedback_and_undo_restores_the_whole_gesture() {
    let mut s = fixture();
    let initial = signature(&s);
    let mut e = brush(MapTool::Noise, TerrainLayer::GroundOnly);
    e.begin(&mut s, [128.0, 160.0]);
    let changed = signature(&s);
    assert_ne!(initial, changed, "boundary did not ripple");
    assert!(
        initial
            .iter()
            .zip(&changed)
            .any(|(a, b)| a.0 == 0 && b.0 == 2)
    );
    assert!(
        initial
            .iter()
            .zip(&changed)
            .any(|(a, b)| a.0 == 2 && b.0 == 0)
    );
    assert!(initial.iter().zip(&changed).all(|(a, b)| a.1 == b.1));
    for _ in 0..16 {
        e.drag(&mut s, [128.0, 160.0]);
    }
    assert_eq!(
        signature(&s),
        changed,
        "overlapping dabs fed back into themselves"
    );
    e.end(&mut s);
    e.undo(&mut s);
    assert_eq!(signature(&s), initial);
    assert!(!e.has_unsaved_changes());
    e.redo(&mut s);
    assert_eq!(signature(&s), changed);
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert_eq!(signature(&restored), changed);
}
#[test]
fn background_ripple_preserves_foreground_and_escape_keeps_previous_history() {
    let mut s = fixture();
    let initial = signature(&s);
    let mut e = brush(MapTool::Noise, TerrainLayer::BackgroundOnly);
    e.begin(&mut s, [128.0, 160.0]);
    let changed = signature(&s);
    assert!(initial.iter().zip(&changed).any(|(a, b)| a.1 != b.1));
    assert!(
        initial
            .iter()
            .zip(&changed)
            .all(|(a, b)| (a.0, a.3, a.4) == (b.0, b.3, b.4))
    );
    assert!(e.cancel_move(&mut s));
    assert_eq!(signature(&s), initial);
    assert!(!e.has_unsaved_changes());
    e.tool = MapTool::Brush;
    e.shape = BrushShape::Noise;
    e.material = 10;
    e.begin(&mut s, [128.0, 160.0]);
    e.end(&mut s);
    let painted = signature(&s);
    assert_ne!(painted, initial);
    e.tool = MapTool::Noise;
    e.begin(&mut s, [130.0, 160.0]);
    assert!(e.cancel_move(&mut s));
    assert_eq!(signature(&s), painted);
    e.undo(&mut s);
    assert_eq!(signature(&s), initial);
}
#[test]
fn noise_paint_has_clustered_gaps_and_liquids_carve_only_the_foreground() {
    let mut s = fixture();
    let initial = signature(&s);
    let mut e = brush(MapTool::Brush, TerrainLayer::GroundAndBackground);
    e.shape = BrushShape::Noise;
    e.material = 255;
    e.begin(&mut s, [128.0, 160.0]);
    e.end(&mut s);
    let changed = signature(&s);
    let count = changed.iter().filter(|p| f32::from_bits(p.3) > 0.0).count();
    assert!(
        count > 20 && count < 1500,
        "noise mask is empty or a solid disc: {count}"
    );
    assert!(initial.iter().zip(&changed).all(|(a, b)| a.1 == b.1));
    assert!(
        changed
            .iter()
            .filter(|p| f32::from_bits(p.3) > 0.0)
            .all(|p| p.0 == 0 && p.2 == 0)
    );
    e.undo(&mut s);
    assert_eq!(signature(&s), initial);
    e.redo(&mut s);
    assert_eq!(signature(&s), changed);
}
#[test]
fn homogeneous_regions_and_missing_chunks_do_not_create_edits_or_stream_work() {
    let mut s = fixture();
    let mut e = brush(MapTool::Noise, TerrainLayer::GroundOnly);
    let chunks = s.world.chunks.len();
    e.begin(&mut s, [50.0, 160.0]);
    e.end(&mut s);
    assert!(!e.has_unsaved_changes());
    e.begin(&mut s, [1000.0, 160.0]);
    e.end(&mut s);
    assert!(!e.has_unsaved_changes());
    assert_eq!(s.world.chunks.len(), chunks);
}

#[test]
fn cancelling_a_noise_stroke_with_an_unloaded_chunk_is_atomic_and_retryable() {
    let mut s = fixture();
    let initial = signature(&s);
    let mut e = brush(MapTool::Noise, TerrainLayer::GroundOnly);
    e.begin(&mut s, [128.0, 160.0]);
    let changed = signature(&s);
    assert_ne!(changed, initial);
    let missing = s.world.chunks.remove(&(0, 1)).unwrap();
    let right = s.world.chunks[&(1, 1)].cells.clone();
    assert!(!e.cancel_move(&mut s));
    assert!(e.dragging && e.has_unsaved_changes());
    assert_eq!(
        s.world.chunks[&(1, 1)].cells,
        right,
        "partial cancellation changed the loaded side"
    );
    s.world.chunks.insert((0, 1), missing);
    assert!(e.cancel_move(&mut s));
    assert_eq!(signature(&s), initial);
    assert!(!e.has_unsaved_changes());
}
