//! Headless integration test of the actual egui shell, input, GPU paint and editor commands.
use crate::{
    App, capture,
    renderer::Renderer,
    studio_ui::{Mode, viewport_layout},
};
use anyhow::{Result, ensure};
use strata_native::{editor::MapTool, kikimora::Kind};
pub fn run() -> Result<()> {
    let mut app = App::new();
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(1600, 1000);
    app.renderer = Some(gpu);
    app.editor.enabled = true;
    app.editor.paused = true;
    app.sim.free_camera = true;
    app.enable_studio();
    for _ in 0..100 {
        app.sim.world.stream(app.sim.camera);
        app.prepare_edit_region();
        if app
            .sim
            .world
            .get(
                app.sim.camera[0] as i32 + 399,
                app.sim.camera[1] as i32 + 299,
            )
            .is_some()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    {
        use ab_glyph::Font;
        let font = ab_glyph::FontArc::try_from_slice(crate::ui_font::bytes())?;
        ensure!(font.glyph_id('Я').0 != 0, "editor font has no Cyrillic");
    }
    for dpi in [1.0, 2.0] {
        for zoom in [1.0 / 64.0, 1.0 / 32.0, 0.125, 0.5, 1.0, 2.0, 4.0, 8.0] {
            let area =
                egui::Rect::from_min_size(egui::pos2(240.0, 100.0), egui::vec2(700.0, 650.0));
            let l = viewport_layout(
                [(1280.0 * dpi) as u32, (900.0 * dpi) as u32],
                dpi,
                area,
                zoom,
            );
            let world = [143.25, 119.5];
            let p = l.point(world, [17.8, 31.9]);
            let back = l.world(p, [17.8, 31.9]);
            ensure!(
                (back[0] - world[0]).abs() < 0.001 && (back[1] - world[1]).abs() < 0.001,
                "zoom/DPI picking mismatch"
            );
        }
    }
    for (index, mode) in Mode::ALL.into_iter().enumerate() {
        let mut studio = app.studio.take().unwrap();
        studio.change_mode(mode, &mut app);
        app.studio = Some(studio);
        app.studio_present();
        app.studio_present();
        let pixels = capture::read_frame(
            app.renderer.as_mut().unwrap(),
            &mut app.sim,
            [150.0, 1100.0],
        )?;
        capture::write_ppm(
            &format!("/tmp/strata-studio-{index}.ppm"),
            1600,
            1000,
            &pixels,
        )?;
        ensure!(pixels.iter().any(|p| *p > 128), "empty UI frame");
    }
    let rect = app.studio.as_ref().unwrap().canvas_rect;
    let pos = rect.min + egui::vec2(24.0, 24.0);
    app.studio_present_input(Some(egui::RawInput {
        events: vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
        ..Default::default()
    }));
    app.studio_present_input(Some(egui::RawInput {
        events: vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
        ..Default::default()
    }));
    ensure!(
        app.studio
            .as_ref()
            .unwrap()
            .drawing
            .cells
            .iter()
            .any(|m| *m != 0),
        "egui drawing canvas ignored pointer input"
    );
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Scene, &mut app);
    studio.actor = Some(Kind::Leshy);
    app.studio = Some(studio);
    app.editor.tool = MapTool::Place;
    ensure!(
        app.studio_place([120.0, 1100.0]),
        "actor placement not routed"
    );
    let id = app.studio.as_ref().unwrap().selected_actor.unwrap();
    app.editor.undo(&mut app.sim);
    ensure!(
        !app.sim.enemies.entities.iter().any(|e| e.id == id),
        "actor undo failed"
    );
    app.editor.redo(&mut app.sim);
    ensure!(
        app.sim.enemies.entities.iter().any(|e| e.id == id),
        "actor redo failed"
    );
    app.studio_present();
    let p = app.studio.as_ref().unwrap().area.center();
    app.cursor = winit::dpi::PhysicalPosition::new(p.x as f64, p.y as f64);
    let before = app.layout().world([p.x, p.y], app.sim.camera);
    app.studio_zoom(winit::event::MouseScrollDelta::LineDelta(0.0, 3.0));
    let after = app.layout().world([p.x, p.y], app.sim.camera);
    ensure!(
        (before[0] - after[0]).abs() < 1.1 && (before[1] - after[1]).abs() < 1.1,
        "wheel zoom lost cursor anchor"
    );
    // A drawing draft must still be visible if the user left the editor before closing.
    app.editor.enabled = false;
    app.request_map_action(crate::app_storage::MapAction::Close);
    ensure!(
        app.editor.enabled && app.studio.as_ref().unwrap().pending_map.is_some(),
        "resource-close prompt is hidden in game mode"
    );
    {
        let s = app.studio.as_mut().unwrap();
        s.drawing_dirty = false;
        s.pending_map = None;
    }
    // Exercise the real storage controller with the modern shell still attached.
    let dir = tempfile::tempdir()?;
    let map = dir.path().join("studio.strata");
    ensure!(app.start_save(map.clone()), "studio save did not start");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !matches!(app.storage, crate::app_storage::Storage::Idle) {
        ensure!(
            std::time::Instant::now() < deadline,
            "studio save timed out"
        );
        app.poll_storage();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.request_map_action(crate::app_storage::MapAction::Load(map));
    while !matches!(app.storage, crate::app_storage::Storage::Idle) {
        ensure!(
            std::time::Instant::now() < deadline,
            "studio load timed out"
        );
        app.poll_storage();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    ensure!(
        app.editor.tool == MapTool::Place && app.studio.as_ref().unwrap().mode == Mode::Scene,
        "map load changed the scene tool into a terrain brush"
    );
    // A real high-DPI frame, in addition to the projection matrix checks above.
    app.renderer.as_mut().unwrap().resize(2560, 1720);
    app.studio
        .as_ref()
        .unwrap()
        .context
        .set_pixels_per_point(2.0);
    app.studio_present();
    app.studio_present();
    ensure!(
        (app.layout().dpi - 2.0).abs() < 0.01,
        "UI ignored Retina DPI"
    );
    let pixels = capture::read_frame(
        app.renderer.as_mut().unwrap(),
        &mut app.sim,
        [150.0, 1100.0],
    )?;
    capture::write_ppm("/tmp/strata-studio-retina.ppm", 2560, 1720, &pixels)?;
    // The overview owns an immutable CPU checkpoint and never streams its full extent.
    app.water_wait();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let r = app.renderer.as_mut().unwrap();
        r.environment.collect(&r.device, &mut app.sim)?;
        if r.environment.checkpoint_ready(&app.sim) {
            break;
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "overview checkpoint timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.editor.waiting = false;
    let chunks = app.sim.world.chunks.len();
    let bodies = app.sim.physics.props.len();
    let tick = app.sim.tick;
    let revision = app.editor.map_revision();
    app.studio.as_mut().unwrap().overview = true;
    app.studio.as_mut().unwrap().zoom = 1.0 / 32.0;
    app.sim.camera = [7992.0, 2410.0];
    let begin_map = std::time::Instant::now();
    loop {
        app.studio_present();
        if app
            .studio
            .as_ref()
            .unwrap()
            .map
            .as_ref()
            .is_some_and(|m| m.ready())
        {
            break;
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "overview generation timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    println!(
        "OVERVIEW: full world built in {:.2}s on worker",
        begin_map.elapsed().as_secs_f64()
    );
    ensure!(
        app.sim.world.chunks.len() == chunks
            && app.sim.physics.props.len() == bodies
            && app.sim.tick == tick,
        "overview activated simulation"
    );
    ensure!(
        !app.renderer.as_ref().unwrap().editor_scene_visible,
        "overview runs scene rendering"
    );
    let pixels = capture::read_frame(
        app.renderer.as_mut().unwrap(),
        &mut app.sim,
        [150.0, 1100.0],
    )?;
    capture::write_ppm("/tmp/strata-studio-overview.ppm", 2560, 1720, &pixels)?;
    let mut overview_times = Vec::with_capacity(120);
    for _ in 0..120 {
        let begin = std::time::Instant::now();
        app.studio_present();
        overview_times.push(begin.elapsed().as_secs_f64() * 1000.0);
    }
    overview_times.sort_by(f64::total_cmp);
    println!(
        "WARM OVERVIEW UI CPU: median {:.3} ms, p95 {:.3} ms (no GPU wait)",
        overview_times[60], overview_times[114]
    );
    // Real pointer input: a double click navigates without painting any terrain.
    let point = app.studio.as_ref().unwrap().area.center() + egui::vec2(20.0, 10.0);
    let target = app.layout().world([point.x, point.y], app.sim.camera);
    for pressed in [true, false, true, false] {
        app.studio_present_input(Some(egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
            ..Default::default()
        }));
    }
    ensure!(
        !app.studio.as_ref().unwrap().overview,
        "double click did not leave overview"
    );
    ensure!(
        (app.sim.camera[0] + 200.0 - target[0]).abs() < 1.1
            && (app.sim.camera[1] + 150.0 - target[1]).abs() < 1.1,
        "overview navigation coordinates mismatch"
    );
    ensure!(
        app.editor.map_revision() == revision && !app.editor.dragging,
        "overview navigation changed the map"
    );
    app.studio_present();
    let mut timings = Vec::new();
    for _ in 0..120 {
        let begin = std::time::Instant::now();
        app.studio_present();
        timings.push(begin.elapsed().as_secs_f64() * 1000.0);
    }
    timings.sort_by(f64::total_cmp);
    println!(
        "WARM UI CPU: median {:.3} ms, p95 {:.3} ms (egui + mesh upload, no GPU wait)",
        timings[60], timings[114]
    );
    println!(
        "GPU STUDIO PASS: 5 egui modes · native mesh painter · canvas input · actor undo/redo · DPI/zoom picking · cursor anchored zoom"
    );
    Ok(())
}
