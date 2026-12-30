//! Offscreen regression: editor-painted matter must obey scene lighting.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    editor::{Editor, MapTool},
    physics::Physics,
    simulation::Simulation,
};
fn patch(editor: &mut Editor, sim: &mut Simulation, material: u8, a: [f32; 2], b: [f32; 2]) {
    editor.material = material;
    editor.tool = MapTool::Rectangle;
    editor.begin(sim, a);
    editor.drag(sim, b);
    editor.end(sim);
}
fn luma(frame: &[u8], x: usize, y: usize) -> f32 {
    let mut total = 0.0;
    for dy in 0..5 {
        for dx in 0..5 {
            let i = ((y + dy) * 400 + x + dx) * 3;
            total += (frame[i] as f32 + frame[i + 1] as f32 + frame[i + 2] as f32) / 3.0;
        }
    }
    total / 25.0
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(400, 300);
    let mut sim = Simulation::new(137);
    sim.night = true;
    sim.camera = [0.0, 1290.0];
    sim.physics = Physics::new(30.0, 1000.0);
    sim.teleport(30.0, 1000.0);
    for cy in 7..13 {
        for cx in 0..5 {
            let mut chunk = sim.world.terrain.generate(cx, cy);
            chunk.cells.fill(0);
            chunk.background.fill(0);
            chunk.anchors.fill(0);
            chunk.water.fill(0.0);
            sim.world.chunks.insert((cx, cy), chunk);
        }
    }
    let mut editor = Editor::default();
    editor.enabled = true;
    ensure!(editor.unlit_view(), "paused editing must be unlit");
    editor.paused = false;
    ensure!(!editor.unlit_view(), "test must use scene lighting");
    editor.paused = true;
    patch(&mut editor, &mut sim, 2, [20.0, 1300.0], [380.0, 1310.0]);
    patch(&mut editor, &mut sim, 2, [90.0, 1350.0], [180.0, 1450.0]);
    patch(&mut editor, &mut sim, 5, [230.0, 1350.0], [320.0, 1450.0]);
    gpu.editor_light = false;
    let dark = capture::read_frame(&mut gpu, &mut sim, [100.0, 1400.0])?;
    gpu.editor_light = true;
    let work = capture::read_frame(&mut gpu, &mut sim, [100.0, 1400.0])?;
    println!(
        "PAINTED LIGHT: normal stone {:.1}, soil {:.1}; work stone {:.1}, soil {:.1}",
        luma(&dark, 130, 100),
        luma(&dark, 260, 100),
        luma(&work, 130, 100),
        luma(&work, 260, 100)
    );
    ensure!(
        luma(&work, 260, 100) > luma(&dark, 260, 100) * 4.0,
        "editing still hides soil in darkness"
    );
    ensure!(
        luma(&work, 130, 100) > luma(&dark, 130, 100) * 4.0,
        "editing still hides deep stone"
    );
    sim.night = false;
    let daylight = capture::read_frame(&mut gpu, &mut sim, [100.0, 1400.0])?;
    ensure!(
        (luma(&daylight, 260, 100) - luma(&work, 260, 100)).abs() < 1.0,
        "night affects unlit editing material"
    );
    sim.night = true;
    capture::write_ppm("/tmp/strata-painted-normal.ppm", 400, 300, &dark)?;
    capture::write_ppm("/tmp/strata-painted-work.ppm", 400, 300, &work)?;
    // Surface lighting of newly painted soil, without changing camera/chunk slots.
    sim.scenery.add_lamp(&mut sim.physics, 260, 1335);
    gpu.editor_light = false;
    let lit = capture::read_frame(&mut gpu, &mut sim, [100.0, 1400.0])?;
    let edge = luma(&lit, 258, 61);
    let core = luma(&lit, 258, 106);
    println!("PAINTED SHADOW: lit edge {edge:.1}, occluded core {core:.1}");
    ensure!(
        edge > core * 1.3,
        "painted soil does not attenuate nearby light"
    );
    capture::write_ppm("/tmp/strata-painted-lamp.ppm", 400, 300, &lit)?;
    gpu.editor_light = true;
    let assisted = capture::read_frame(&mut gpu, &mut sim, [100.0, 1400.0])?;
    ensure!(
        (luma(&assisted, 258, 106) - luma(&work, 258, 106)).abs() < 1.0,
        "lamp casts shadows or highlights in editing mode"
    );
    println!(
        "GPU EDITOR LIGHT PASS: unlit editing, night independence, lit test/game, lamp occlusion"
    );
    Ok(())
}
