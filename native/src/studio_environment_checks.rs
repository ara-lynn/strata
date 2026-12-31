//! End-to-end environment authoring: deep open valley, cave portal and manual overrides.
use crate::{App, capture, studio_ui::Mode};
use anyhow::{Result, ensure};
use strata_native::{
    editor::MapTool,
    environment_regions::Region,
    far_plan::{FarGround, FarPlan},
    physics::Physics,
    simulation::Simulation,
};
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton},
    keyboard::KeyCode,
};
fn flush(app: &mut App) -> Result<()> {
    let r = app.renderer.as_mut().unwrap();
    r.environment
        .water
        .flush(&r.device, &r.queue, &mut app.sim.world)
}
fn warm(app: &mut App) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let r = app.renderer.as_mut().unwrap();
        r.prepare_with_environment(&mut app.sim, [0.0; 2], 0.0)?;
        if r.surface_relief.environment.settled
            && r.far_layer
                .visible_ready(app.sim.camera, app.sim.map_metadata.far_plan.revision)
        {
            return Ok(());
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "environment bake timeout"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
fn frame(app: &mut App) -> Result<Vec<u8>> {
    app.studio_present();
    warm(app)?;
    app.studio_present();
    capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [0.0; 2])
}
fn rgb(app: &App, pixels: &[u8], point: [f32; 2]) -> [u8; 3] {
    let l = app.layout();
    let p = l.point(point.map(|v| v + 0.5), app.sim.camera);
    let i = ((p[1] * l.dpi) as usize * 1600 + (p[0] * l.dpi) as usize) * 3;
    pixels[i..i + 3].try_into().unwrap()
}
fn press(app: &mut App, point: [f32; 2]) {
    let l = app.layout();
    let p = l.point(point, app.sim.camera);
    app.cursor = PhysicalPosition::new((p[0] * l.dpi) as f64, (p[1] * l.dpi) as f64);
    app.editor_mouse(MouseButton::Left, ElementState::Pressed);
}
fn release(app: &mut App) {
    app.editor_mouse(MouseButton::Left, ElementState::Released);
}
pub fn run(app: &mut App) -> Result<()> {
    app.replace_map(Simulation::new(137));
    app.sim.world.chunks.clear();
    app.sim.world.colors.clear();
    for y in 6..17 {
        for x in 0..6 {
            let mut c = app.sim.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            c.modified = true;
            app.sim.world.chunks.insert((x, y), c);
        }
    }
    // Open pit far below the old sea-level switch, with a narrow roofed tunnel on the right.
    for y in 1600..1920 {
        for x in 0..640 {
            if y >= 1888 || (320..640).contains(&x) && !(1744..1776).contains(&y) {
                app.sim.world.set(x, y, 2);
            }
        }
    }
    app.sim.physics = Physics::new(160.0, 1860.0);
    app.sim.teleport(160.0, 1860.0);
    app.sim.camera = [64.0, 1600.0];
    app.sim.free_camera = true;
    app.sim.night = false;
    app.sim.weather.enabled = false;
    app.sim.forest.roots.clear();
    app.sim.enemies.clear_runtime();
    app.sim.enemies.entities.clear();
    app.sim.scenery.lamps.clear();
    app.sim.map_metadata.far_plan = FarPlan {
        generated: true,
        revision: 240000,
        objects: Vec::new(),
        ground: Some(FarGround {
            points: vec![[0, 5120], [16384, 5120]],
        }),
    };
    app.sim.map_metadata.fog.forest.color = [45, 130, 190];
    app.sim.map_metadata.fog.caves.color = [200, 75, 35];
    app.editor.enabled = true;
    app.editor.paused = true;
    app.editor.clear_history();
    app.editor.tool = MapTool::Brush;
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Terrain, app);
    app.studio = Some(studio);
    app.renderer.as_mut().unwrap().reset_world(app.sim.tick);
    let point = [200.0, 1744.0];
    let outside = frame(app)?;
    let auto = app
        .renderer
        .as_ref()
        .unwrap()
        .surface_relief
        .environment
        .sample(point)
        .unwrap();
    ensure!(auto < 0.08, "deep open valley classified as cave: {auto}");
    let tunnel = app
        .renderer
        .as_ref()
        .unwrap()
        .surface_relief
        .environment
        .sample([480.0, 1760.0])
        .unwrap();
    ensure!(
        tunnel > 0.75,
        "narrow covered passage classified as outside: {tunnel}"
    );
    let blue = rgb(app, &outside, point);
    ensure!(
        blue[2] > blue[0],
        "valley did not retain outside backdrop: {blue:?}"
    );
    let mask = app
        .renderer
        .as_ref()
        .unwrap()
        .surface_relief
        .environment
        .values;
    app.sim.night = true;
    frame(app)?;
    ensure!(
        app.renderer
            .as_ref()
            .unwrap()
            .surface_relief
            .environment
            .values
            == mask,
        "night changed environment classification"
    );
    app.sim.night = false;
    app.sim.camera[0] = 128.0;
    frame(app)?;
    ensure!(
        app.renderer
            .as_ref()
            .unwrap()
            .surface_relief
            .environment
            .sample(point)
            .unwrap()
            < 0.08,
        "camera scroll changed open valley classification"
    );
    app.sim.camera = [64.0, 1600.0];
    frame(app)?;
    app.editor_key(KeyCode::KeyO, true, false, None);
    ensure!(
        app.editor.tool == MapTool::Environment,
        "environment shortcut failed"
    );
    app.editor.environment_region = Region::Cave;
    app.editor.environment_radius = 96;
    app.editor.environment_overlay = false;
    app.studio_present();
    let geometry = app.sim.world.chunks.shared(&(1, 13)).unwrap();
    let count = app.sim.physics.props.len();
    press(app, point);
    ensure!(
        app.editor.dragging,
        "viewport did not begin environment stroke"
    );
    release(app);
    ensure!(app.editor.has_unsaved_changes(), "region stroke not dirty");
    ensure!(
        app.sim.world.chunks.is_current(&(1, 13), &geometry)
            && app.sim.physics.props.len() == count,
        "environment brush mutated game geometry or physics"
    );
    let cave = frame(app)?;
    let red = rgb(app, &cave, point);
    ensure!(
        red[0] > red[2] * 2 && red != blue,
        "manual cave failed to replace sky: {blue:?} -> {red:?}"
    );
    app.editor.undo(&mut app.sim);
    let undone = frame(app)?;
    ensure!(
        rgb(app, &undone, point) == blue,
        "Undo did not restore automatic outdoors"
    );
    app.editor.redo(&mut app.sim);
    let redone = frame(app)?;
    ensure!(
        rgb(app, &redone, point) == red,
        "Redo did not restore cave region"
    );
    let path = std::path::Path::new("/tmp/strata-editor-environment-check.strata");
    flush(app)?;
    strata_native::save::Snapshot::capture(&app.sim)?.write(path)?;
    app.replace_map(strata_native::save::Snapshot::read(path)?.restore()?);
    app.sim.camera = [64.0, 1600.0];
    app.editor.tool = MapTool::Environment;
    app.editor.environment_overlay = false;
    let restored = frame(app)?;
    ensure!(
        rgb(app, &restored, point) == red,
        "saved region disappeared after map restart"
    );
    flush(app)?;
    app.editor.waiting = false;
    app.pending_test = true;
    app.start_pending_test();
    ensure!(!app.editor.paused, "test mode failed");
    let tested = frame(app)?;
    ensure!(
        rgb(app, &tested, point) == red,
        "test mode ignored environment region"
    );
    ensure!(app.stop_test(), "stop failed");
    app.sim.camera = [64.0, 1600.0];
    app.editor.tool = MapTool::Environment;
    app.editor.environment_region = Region::Auto;
    app.editor.environment_radius = 96;
    app.editor.environment_overlay = false;
    press(app, point);
    release(app);
    let reset = frame(app)?;
    ensure!(
        rgb(app, &reset, point) == blue,
        "Auto brush did not remove manual region"
    );
    app.editor.environment_region = Region::Cave;
    press(app, point);
    app.editor_key(KeyCode::Escape, true, false, None);
    ensure!(
        !app.editor.dragging && app.sim.map_metadata.environment.cells.is_empty(),
        "Esc left a partial region stroke"
    );
    let tunnel_point = [448.0, 1760.0];
    let before_tunnel = frame(app)?;
    let tunnel_rgb = rgb(app, &before_tunnel, tunnel_point);
    app.editor.environment_region = Region::Outside;
    app.editor.environment_radius = 80;
    press(app, tunnel_point);
    release(app);
    let forced_outside = frame(app)?;
    let forced = rgb(app, &forced_outside, tunnel_point);
    ensure!(
        forced[2] > forced[0] && forced != tunnel_rgb,
        "manual Outside did not override cave region: {tunnel_rgb:?} -> {forced:?}"
    );
    app.editor.environment_region = Region::Auto;
    press(app, tunnel_point);
    release(app);
    let automatic = frame(app)?;
    ensure!(
        rgb(app, &automatic, tunnel_point) == tunnel_rgb,
        "Auto did not restore cave classification"
    );
    app.editor.environment_overlay = true;
    let overlay = frame(app)?;
    capture::write_ppm(
        "/tmp/strata-editor-environment-overlay.ppm",
        1600,
        1000,
        &overlay,
    )?;
    app.editor.environment_overlay = false;
    app.editor.tool = MapTool::Select;
    capture::write_ppm(
        "/tmp/strata-editor-environment-valley.ppm",
        1600,
        1000,
        &reset,
    )?;
    println!(
        "ENVIRONMENT BAKE: latest {:.3} ms on worker (not frame time)",
        app.renderer
            .as_ref()
            .unwrap()
            .surface_relief
            .environment
            .last_bake_ms
    );
    println!(
        "ENVIRONMENT EDITOR PASS: deep open valley retains sky · narrow tunnel becomes cave · native brush/shortcut · Undo/Redo · checkpoint restart · Test/Stop · manual Outside · Auto/Esc · night/camera stability · no geometry/physics changes"
    );
    Ok(())
}
