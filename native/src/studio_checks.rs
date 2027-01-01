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
    // Real test/stop controller must switch rendering without changing the map.
    app.studio_present();
    ensure!(
        app.renderer.as_ref().unwrap().editor_light,
        "editing is not unlit"
    );
    app.ui_action(crate::editor_ui::Action::Run, None);
    {
        let r = app.renderer.as_mut().unwrap();
        r.environment
            .water
            .flush(&r.device, &r.queue, &mut app.sim.world)?;
    }
    app.editor.waiting = false;
    app.start_pending_test();
    ensure!(
        !app.editor.paused,
        "lighting test did not start simulation preview"
    );
    app.studio_present();
    ensure!(
        !app.renderer.as_ref().unwrap().editor_light,
        "test retained unlit rendering"
    );
    app.ui_action(crate::editor_ui::Action::Run, None);
    app.studio_present();
    ensure!(
        app.editor.paused && app.renderer.as_ref().unwrap().editor_light,
        "stop did not restore unlit editing"
    );
    // Physical-key tool routing is limited to the active editor mode.
    {
        use winit::keyboard::KeyCode;
        let mut studio = app.studio.take().unwrap();
        studio.change_mode(Mode::Scene, &mut app);
        app.studio = Some(studio);
        for key in [
            KeyCode::KeyB,
            KeyCode::KeyE,
            KeyCode::KeyR,
            KeyCode::KeyI,
            KeyCode::KeyN,
        ] {
            app.editor_key(key, true, false, None);
            ensure!(
                app.editor.tool == MapTool::Place,
                "terrain shortcut escaped into scene mode"
            );
        }
        app.editor_key(KeyCode::KeyV, true, false, None);
        ensure!(
            app.editor.tool == MapTool::Select,
            "object selection shortcut failed"
        );
        let mut studio = app.studio.take().unwrap();
        studio.change_mode(Mode::Terrain, &mut app);
        app.studio = Some(studio);
        app.editor_key(KeyCode::KeyN, true, false, None);
        ensure!(
            app.editor.tool == MapTool::Noise,
            "noise boundary shortcut failed"
        );
        app.studio_present();
        let frame = capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [0.0; 2])?;
        capture::write_ppm("/tmp/strata-noise-brush-ui.ppm", 1600, 1000, &frame)?;
        app.modifiers = winit::keyboard::ModifiersState::SHIFT;
        app.editor_key(KeyCode::KeyN, true, false, None);
        app.modifiers = winit::keyboard::ModifiersState::empty();
        ensure!(app.editor.noisy_brush(), "noise paint shortcut failed");
        app.studio_present();
        let frame = capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [0.0; 2])?;
        capture::write_ppm("/tmp/strata-noise-paint-ui.ppm", 1600, 1000, &frame)?;
        app.editor_key(KeyCode::KeyE, true, false, None);
        ensure!(
            app.editor.noisy_brush() && app.editor.material == 0,
            "void must retain noise brush shape"
        );
        app.editor_key(KeyCode::KeyB, true, false, None);
        app.ui_action(
            crate::editor_ui::Action::BrushShape(strata_native::editor::BrushShape::Circle),
            None,
        );
        app.sim.camera = [0.0, 1000.0];
        app.sim.world.bootstrap(132, 1140);
        app.editor.material = 16;

        app.editor_key(KeyCode::KeyR, true, false, None);
        let revision = app.editor.map_revision();
        app.editor.begin(&mut app.sim, [124.0, 1134.0]);
        app.editor.drag(&mut app.sim, [140.0, 1146.0]);
        app.editor_key(KeyCode::KeyI, true, true, None);
        ensure!(
            app.editor.dragging && app.editor.tool == MapTool::Rectangle,
            "key repeat interrupted gesture"
        );
        app.editor_key(KeyCode::KeyI, true, false, None);
        ensure!(
            !app.editor.dragging && app.editor.tool == MapTool::Sample,
            "picker did not finish rectangle"
        );
        app.editor.undo(&mut app.sim);
        ensure!(
            app.editor.map_revision() == revision,
            "tool change split undo transaction"
        );
        app.editor.redo(&mut app.sim);
        app.ui_action(crate::editor_ui::Action::Material(3), None);
        app.editor_key(KeyCode::KeyI, true, false, None);
        app.editor_key(KeyCode::KeyV, true, false, None);
        ensure!(
            app.editor.tool == MapTool::Sample,
            "selection shortcut escaped into terrain mode"
        );
        app.studio_present();
        let screen = app.layout().point([132.0, 1140.0], app.sim.camera);
        app.cursor = winit::dpi::PhysicalPosition::new(screen[0] as f64, screen[1] as f64);
        let revision = app.editor.map_revision();
        app.editor_mouse(
            winit::event::MouseButton::Left,
            winit::event::ElementState::Pressed,
        );
        app.editor_mouse(
            winit::event::MouseButton::Left,
            winit::event::ElementState::Released,
        );
        ensure!(
            app.editor.material == 16 && app.editor.tool == MapTool::Brush,
            "viewport eyedropper did not sample material"
        );
        ensure!(
            app.editor.map_revision() == revision && !app.editor.dragging,
            "eyedropper painted map"
        );
        app.editor_key(KeyCode::KeyI, true, false, None);
        app.editor_key(KeyCode::Escape, true, false, None);
        ensure!(
            app.editor.tool == MapTool::Brush,
            "Escape did not cancel eyedropper"
        );
        app.studio.as_mut().unwrap().overview = true;
        app.editor_key(KeyCode::KeyI, true, false, None);
        ensure!(
            app.editor.tool == MapTool::Brush,
            "overview activated paint tool"
        );
        app.studio.as_mut().unwrap().overview = false;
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
        if mode == Mode::Material {
            for _ in 0..80 {
                if app.studio.as_ref().unwrap().material_preview_ready() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
                app.studio_present();
            }
            ensure!(
                app.studio.as_ref().unwrap().material_preview_ready(),
                "material preview worker did not finish"
            );
        }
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
    // Exercise the same viewport route used by native mouse input.
    app.editor.tool = MapTool::Select;
    let revision = app.editor.map_revision();
    ensure!(app.studio_place([120.0, 1100.0]), "actor picking failed");
    ensure!(app.editor.dragging, "actor pick did not start drag");
    app.editor.drag(&mut app.sim, [152.0, 1108.0]);
    app.editor.end(&mut app.sim);
    ensure!(
        app.sim
            .enemies
            .entities
            .iter()
            .any(|e| e.id == id && e.position == [152.0, 1108.0]),
        "actor did not follow pointer"
    );
    app.editor.undo(&mut app.sim);
    ensure!(
        app.editor.map_revision() == revision,
        "actor gesture was more than one undo step"
    );
    app.editor.redo(&mut app.sim);
    app.ui_action(crate::editor_ui::Action::Duplicate, None);
    let copy = app.studio.as_ref().unwrap().selected_actor.unwrap();
    ensure!(
        copy != id && app.sim.enemies.entities.iter().any(|e| e.id == copy),
        "actor duplicate routing failed"
    );
    app.ui_action(crate::editor_ui::Action::Delete, None);
    ensure!(
        !app.sim.enemies.entities.iter().any(|e| e.id == copy),
        "actor delete routing failed"
    );
    app.editor.undo(&mut app.sim);
    ensure!(
        app.sim.enemies.entities.iter().any(|e| e.id == copy),
        "actor delete undo failed"
    );
    let mut studio = app.studio.take().unwrap();
    crate::studio_scene::choose(
        &mut studio,
        &mut app,
        crate::studio_scene::Target::Actor(id),
    );
    crate::studio_scene::focus(&studio, &mut app);
    app.studio = Some(studio);
    ensure!(
        (app.sim.camera[1] + 150.0 - 1120.0).abs() < 1.0,
        "scene focus mismatch"
    );
    app.studio_present();
    let pixels = capture::read_frame(
        app.renderer.as_mut().unwrap(),
        &mut app.sim,
        [150.0, 1100.0],
    )?;
    capture::write_ppm("/tmp/strata-studio-scene.ppm", 1600, 1000, &pixels)?;
    // Typing in the scene filter must not duplicate the selected actor.
    let search = egui::Id::unique("scene_search");
    app.studio
        .as_ref()
        .unwrap()
        .context
        .memory_mut(|m| m.request_focus(search));
    app.studio_present();
    let population = app.sim.enemies.entities.len();
    let command = egui::Modifiers {
        command: true,
        mac_cmd: true,
        ..Default::default()
    };
    app.studio_present_input(Some(egui::RawInput {
        events: vec![
            egui::Event::ModifiersChanged(command),
            egui::Event::Key {
                key: egui::Key::D,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: command,
            },
        ],
        ..Default::default()
    }));
    ensure!(
        app.sim.enemies.entities.len() == population,
        "Cmd+D duplicated actor while typing"
    );
    app.studio
        .as_ref()
        .unwrap()
        .context
        .memory_mut(|m| m.surrender_focus(search));
    app.studio_present_input(Some(egui::RawInput {
        events: vec![
            egui::Event::ModifiersChanged(command),
            egui::Event::Key {
                key: egui::Key::D,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: command,
            },
        ],
        ..Default::default()
    }));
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
    // A background-only cavity is visible, then erased together with its wall.
    {
        use strata_native::editor::TerrainLayer;
        let mut studio = app.studio.take().unwrap();
        studio.change_mode(Mode::Terrain, &mut app);
        app.studio = Some(studio);
        app.sim.camera = [0.0, 1000.0];
        app.sim.world.bootstrap(132, 1140);
        app.editor
            .set_terrain_layer(TerrainLayer::GroundAndBackground);
        app.editor.material = 2;
        app.editor.tool = MapTool::Rectangle;

        app.editor.begin(&mut app.sim, [120.0, 1130.0]);
        app.editor.drag(&mut app.sim, [145.0, 1150.0]);
        app.editor.end(&mut app.sim);
        app.editor.set_terrain_layer(TerrainLayer::GroundOnly);
        app.editor.material = 0;
        app.editor.begin(&mut app.sim, [124.0, 1134.0]);
        app.editor.drag(&mut app.sim, [141.0, 1146.0]);
        app.editor.end(&mut app.sim);
        app.studio_present();
        let before = capture::read_frame(
            app.renderer.as_mut().unwrap(),
            &mut app.sim,
            [150.0, 1100.0],
        )?;
        capture::write_ppm("/tmp/strata-studio-cave-wall.ppm", 1600, 1000, &before)?;
        app.editor
            .set_terrain_layer(TerrainLayer::GroundAndBackground);
        app.editor.begin(&mut app.sim, [124.0, 1134.0]);
        app.editor.drag(&mut app.sim, [141.0, 1146.0]);
        app.editor.end(&mut app.sim);
        app.studio_present();
        let after = capture::read_frame(
            app.renderer.as_mut().unwrap(),
            &mut app.sim,
            [150.0, 1100.0],
        )?;
        capture::write_ppm("/tmp/strata-studio-erased-wall.ppm", 1600, 1000, &after)?;
        let screen = app.layout().point([132.0, 1140.0], app.sim.camera);
        let i = (screen[1] as usize * 1600 + screen[0] as usize) * 3;
        ensure!(
            &before[i..i + 3] != &after[i..i + 3],
            "background erasure was not uploaded to GPU"
        );
        let (k, i) = strata_native::world::World::location(132, 1140);
        ensure!(
            app.sim.world.chunks[&k].background[i] == 0,
            "paired erasure kept the cave wall"
        );
        app.editor.undo(&mut app.sim);
        ensure!(
            app.sim.world.chunks[&k].background[i] == 2,
            "paired background undo failed"
        );
    }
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
    scene_layers(&mut app)?;
    transforms(&mut app)?;
    gizmos(&mut app)?;
    groups(&mut app)?;
    crate::studio_far_checks::run(&mut app)?;
    crate::studio_backdrop_checks::run(&mut app)?;
    crate::studio_environment_checks::run(&mut app)?;
    println!(
        "GPU STUDIO PASS: 6 egui modes · native mesh painter · canvas input · actor undo/redo · DPI/zoom picking · cursor anchored zoom"
    );
    Ok(())
}

fn scene_layers(app: &mut App) -> Result<()> {
    use crate::studio_scene::{self as scene, Target};
    use strata_native::{fracture::Raster, outcrops::RockPlane, physics::Physics};
    app.editor.end(&mut app.sim);
    app.sim.enemies.clear_runtime();
    app.sim.enemies.entities.clear();
    app.sim.physics = Physics::new(600.0, 1420.0);
    app.sim.forest.roots.clear();
    app.sim.scenery.lamps.clear();
    app.sim.map_metadata.objects.clear();
    app.sim.camera = [400.0, 1250.0];
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Scene, app);
    studio.pick_planes = [true; 3];
    app.editor.tool = MapTool::Select;
    let raster = Raster {
        width: 16,
        height: 16,
        origin: [592, 1392],
        cells: vec![2; 256],
        colors: vec![0x8899aa; 256],
        trunk: Vec::new(),
    };
    let rear = app
        .sim
        .physics
        .make_outcrop(raster.clone(), RockPlane::Background, true)
        .unwrap();
    let mid = app
        .sim
        .physics
        .make_outcrop(raster.clone(), RockPlane::Actor, true)
        .unwrap();
    let front = app
        .sim
        .physics
        .make_outcrop(raster, RockPlane::Foreground, true)
        .unwrap();
    let actor = app
        .sim
        .enemies
        .spawn_kind(Kind::Leshy, [600.0, 1400.0])
        .unwrap();
    let point = [600.0, 1400.0];
    let revision = app.editor.map_revision();
    let chunks = app.sim.world.chunks.len();
    let poses = |app: &App| {
        app.sim
            .physics
            .props
            .iter()
            .map(|p| {
                let b = &app.sim.physics.scene.bodies[p.handle];
                (p.id, b.translation(), b.is_sleeping(), b.is_fixed())
            })
            .collect::<Vec<_>>()
    };
    let before = poses(app);
    ensure!(
        scene::pick(&studio, app, point, false) == Some(Target::Prop(front)),
        "foreground did not precede actor"
    );
    for (current, next) in [
        (Target::Prop(front), Target::Actor(actor)),
        (Target::Actor(actor), Target::Prop(mid)),
        (Target::Prop(mid), Target::Prop(rear)),
        (Target::Prop(rear), Target::Prop(front)),
    ] {
        scene::choose(&mut studio, app, current);
        ensure!(
            scene::pick(&studio, app, point, true) == Some(next),
            "overlap cycle order mismatch"
        );
    }
    ensure!(
        poses(app) == before
            && app.editor.map_revision() == revision
            && app.sim.world.chunks.len() == chunks,
        "selection changed physics or map"
    );
    studio.pick_planes = [true, true, false];
    ensure!(
        scene::pick(&studio, app, point, false) == Some(Target::Actor(actor)),
        "locked foreground still picked"
    );
    studio.pick_planes = [true, false, false];
    ensure!(
        scene::pick(&studio, app, point, false) == Some(Target::Prop(rear)),
        "background-only filter failed"
    );
    studio.pick_planes = [false; 3];
    ensure!(
        scene::pick(&studio, app, point, true).is_none(),
        "all-locked picking did not return empty"
    );
    app.studio = Some(studio);
    app.studio_present();
    ensure!(
        scene::selected(app.studio.as_ref().unwrap(), app).is_none(),
        "locked selection stayed in inspector"
    );
    app.studio.as_mut().unwrap().pick_planes = [true; 3];
    app.modifiers = winit::keyboard::ModifiersState::ALT;
    app.studio_place(point);
    ensure!(
        app.editor.selected == Some(front) && !app.editor.dragging,
        "Alt click started a drag"
    );
    app.studio_place(point);
    ensure!(
        app.studio.as_ref().unwrap().selected_actor == Some(actor) && !app.editor.dragging,
        "Alt click did not cycle to actor"
    );
    app.modifiers = winit::keyboard::ModifiersState::empty();
    app.studio.as_mut().unwrap().pick_planes = [true, false, false];
    app.studio_place(point);
    ensure!(
        app.editor.selected == Some(rear) && app.editor.dragging,
        "exact background drag failed"
    );
    app.editor.drag(&mut app.sim, [616.0, 1400.0]);
    app.editor.end(&mut app.sim);
    let p = app.sim.physics.props.iter().find(|p| p.id == rear).unwrap();
    ensure!(
        (app.sim.physics.scene.bodies[p.handle].translation().x * 16.0 - 616.0).abs() < 0.1,
        "wrong overlap moved"
    );
    app.editor.undo(&mut app.sim);
    let p = app.sim.physics.props.iter().find(|p| p.id == rear).unwrap();
    ensure!(
        (app.sim.physics.scene.bodies[p.handle].translation().x * 16.0 - 600.0).abs() < 0.1,
        "layer drag undo failed"
    );
    ensure!(
        app.editor.map_revision() == revision,
        "layer gesture was not one transaction"
    );
    app.studio.as_mut().unwrap().pick_planes = [true; 3];
    app.studio_present();
    println!(
        "SCENE LAYERS PASS: draw-order picking · Alt cycle · plane locks · exact-ID drag · no wake on selection"
    );
    Ok(())
}

fn transforms(app: &mut App) -> Result<()> {
    use crate::studio_scene::{self as scene, Target};
    use strata_native::editor::{Asset, Editor};
    use winit::keyboard::{KeyCode, ModifiersState};
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Scene, app);
    app.editor.choose_asset(Asset::Crate);
    app.editor.place(&mut app.sim, [620, 1400]);
    let id = app.editor.selected.unwrap();
    scene::choose(&mut studio, app, Target::Prop(id));
    app.studio = Some(studio);
    let old = Editor::object_pose(&app.sim, id).unwrap();
    let revision = app.editor.map_revision();
    app.editor.snap = false;
    app.editor_key(KeyCode::ArrowRight, true, false, None);
    let next = Editor::object_pose(&app.sim, id).unwrap();
    ensure!(
        (next.0[0] - old.0[0] - 1.0).abs() < 0.001,
        "arrow did not nudge selection"
    );
    ensure!(!app.input.right, "nudge also moved camera");
    app.editor_key(KeyCode::ArrowRight, true, true, None);
    ensure!(
        app.editor.map_revision() == revision + 1,
        "held arrow created more transactions"
    );
    app.editor_key(KeyCode::ArrowRight, false, false, None);
    app.editor.undo(&mut app.sim);
    ensure!(
        app.editor.map_revision() == revision,
        "nudge undo was not atomic"
    );
    app.modifiers = ModifiersState::SHIFT;
    app.editor_key(KeyCode::ArrowDown, true, false, None);
    ensure!(
        (Editor::object_pose(&app.sim, id).unwrap().0[1] - old.0[1] - 8.0).abs() < 0.001,
        "Shift nudge not 8px"
    );
    app.editor_key(KeyCode::ArrowDown, false, false, None);
    app.modifiers = ModifiersState::empty();
    app.editor.snap = true;
    app.editor_key(KeyCode::ArrowLeft, true, false, None);
    ensure!(
        (Editor::object_pose(&app.sim, id).unwrap().0[0] - old.0[0] + 8.0).abs() < 0.001,
        "grid nudge not 8px"
    );
    app.editor_key(KeyCode::ArrowLeft, false, false, None);
    app.editor.snap = false;
    app.studio_present(); // real numeric inspector builds and paints
    app.editor_key(KeyCode::KeyA, true, false, None);
    ensure!(app.input.left, "selection blocked WASD camera");
    app.editor_key(KeyCode::KeyA, false, false, None);
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Terrain, app);
    app.studio = Some(studio);
    let rev = app.editor.map_revision();
    app.editor_key(KeyCode::ArrowRight, true, false, None);
    ensure!(
        app.input.right && app.editor.map_revision() == rev,
        "terrain arrows edited props"
    );
    app.editor_key(KeyCode::ArrowRight, false, false, None);
    println!(
        "TRANSFORMS PASS: real inspector · arrow nudge · Shift/grid step · no held repeat · atomic undo · camera ownership"
    );
    Ok(())
}

fn gizmos(app: &mut App) -> Result<()> {
    use crate::studio_scene::{self as scene, Target};
    use strata_native::editor::{Asset, Editor};
    use winit::{
        dpi::PhysicalPosition,
        event::{ElementState, MouseButton},
        keyboard::{KeyCode, ModifiersState},
    };
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Scene, app);
    app.editor.choose_asset(Asset::Crate);
    app.editor.place(&mut app.sim, [600, 1400]);
    let id = app.editor.selected.unwrap();
    scene::choose(&mut studio, app, Target::Prop(id));
    app.studio = Some(studio);
    app.sim.camera = [400.25, 1250.75];
    let old = Editor::object_pose(&app.sim, id).unwrap();
    for (dpi, zoom) in [(1.0, 0.5), (1.0, 2.0), (2.0, 1.0)] {
        app.renderer
            .as_mut()
            .unwrap()
            .resize((1600.0 * dpi) as u32, (1000.0 * dpi) as u32);
        app.studio
            .as_ref()
            .unwrap()
            .context
            .set_pixels_per_point(dpi);
        app.studio.as_mut().unwrap().zoom = zoom;
        app.studio_present();
        app.studio_present();
        let layout = app.layout();
        let center = layout.point(old.0, app.sim.camera);
        let start = [center[0] + 35.0, center[1]];
        let rev = app.editor.map_revision();
        app.studio_place(layout.world(start, app.sim.camera));
        ensure!(
            app.studio.as_ref().unwrap().gizmo.is_some(),
            "X handle missed at DPI {dpi}, zoom {zoom}"
        );
        for step in 1..=10 {
            let mouse = [
                start[0] + step as f32 * layout.scale,
                start[1] + 20.0 * layout.scale,
            ];
            app.cursor = PhysicalPosition::new((mouse[0] * dpi) as f64, (mouse[1] * dpi) as f64);
            app.editor_motion();
        }
        let moved = Editor::object_pose(&app.sim, id).unwrap();
        ensure!(
            (moved.0[0] - old.0[0] - 10.0).abs() < 0.001 && moved.0[1] == old.0[1],
            "axis drag did not constrain Y"
        );
        ensure!(
            app.editor.map_revision() == rev && app.editor.has_unsaved_changes(),
            "preview created history or lost dirty state"
        );
        app.editor_mouse(MouseButton::Left, ElementState::Released);
        ensure!(
            app.studio.as_ref().unwrap().gizmo.is_none(),
            "release retained gizmo gesture"
        );
        app.editor.undo(&mut app.sim);
        ensure!(
            app.editor.map_revision() == rev && Editor::object_pose(&app.sim, id).unwrap() == old,
            "axis Undo not atomic"
        );
        // Cross atan2's -PI/PI seam; Shift rounds 20 degrees to 15 degrees.
        app.modifiers = ModifiersState::SHIFT;
        app.studio_place(layout.world([center[0] - 42.0, center[1]], app.sim.camera));
        ensure!(
            app.studio.as_ref().unwrap().gizmo.is_some(),
            "rotation ring missed"
        );
        let turn = 20.0_f32.to_radians();
        let mouse = [center[0] - 42.0 * turn.cos(), center[1] - 42.0 * turn.sin()];
        app.cursor = PhysicalPosition::new((mouse[0] * dpi) as f64, (mouse[1] * dpi) as f64);
        app.editor_motion();
        let rotated = Editor::object_pose(&app.sim, id).unwrap();
        ensure!(
            (rotated.1 - old.1 - 15.0_f32.to_radians()).abs() < 0.001 && rotated.0 == old.0,
            "rotation snap/pivot failed"
        );
        app.editor_mouse(MouseButton::Left, ElementState::Released);
        app.editor.undo(&mut app.sim);
        app.modifiers = ModifiersState::empty();
        // Free move cancellation consumes no previous history and keeps selection.
        app.studio_place(layout.world(center, app.sim.camera));
        let mouse = [
            center[0] + 24.0 * layout.scale,
            center[1] + 16.0 * layout.scale,
        ];
        app.cursor = PhysicalPosition::new((mouse[0] * dpi) as f64, (mouse[1] * dpi) as f64);
        app.editor_motion();
        app.editor_key(KeyCode::Escape, true, false, None);
        ensure!(
            app.editor.selected == Some(id)
                && !app.editor.dragging
                && app.studio.as_ref().unwrap().gizmo.is_none(),
            "Esc did not cancel and retain selection"
        );
        ensure!(
            app.editor.map_revision() == rev && Editor::object_pose(&app.sim, id).unwrap() == old,
            "Esc changed history or kept preview pose"
        );
    }
    app.renderer.as_mut().unwrap().resize(1600, 1000);
    app.studio
        .as_ref()
        .unwrap()
        .context
        .set_pixels_per_point(1.0);
    app.studio.as_mut().unwrap().zoom = 1.0;
    app.studio_present();
    app.studio_present();
    let pixels = capture::read_frame(
        app.renderer.as_mut().unwrap(),
        &mut app.sim,
        [600.0, 1400.0],
    )?;
    capture::write_ppm("/tmp/strata-studio-gizmo.ppm", 1600, 1000, &pixels)?;
    println!(
        "GIZMO PASS: DPI 1/2 · zoom 0.5/1/2 · axis lock · rotation seam + 15deg snap · free drag Esc · one Undo per gesture"
    );
    Ok(())
}

fn groups(app: &mut App) -> Result<()> {
    use crate::{
        studio_group,
        studio_scene::{self as scene, Target},
    };
    use strata_native::{
        editor::Editor,
        physics::{BodyKind, Physics},
    };
    use winit::{
        dpi::PhysicalPosition,
        event::{ElementState, MouseButton},
        keyboard::{KeyCode, ModifiersState},
    };
    app.editor.end(&mut app.sim);
    app.sim.physics = Physics::new(600.0, 1420.0);
    app.sim.enemies.clear_runtime();
    app.sim.enemies.entities.clear();
    app.sim.forest.roots.clear();
    app.sim.scenery.lamps.clear();
    app.sim.map_metadata.objects.clear();
    app.editor.clear_history();
    app.editor.mark_map_saved(app.editor.map_revision());
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Scene, app);
    scene::clear(&mut studio, app);
    studio.pick_planes = [true; 3];
    studio.zoom = 1.0;
    app.studio = Some(studio);
    app.sim.camera = [400.25, 1250.75];
    let a = app
        .sim
        .physics
        .spawn_custom(BodyKind::Crate, 540.0, 1400.0, [16.0; 2])
        .unwrap();
    let b = app
        .sim
        .physics
        .spawn_custom(BodyKind::Crate, 600.0, 1400.0, [16.0; 2])
        .unwrap();
    let c = app
        .sim
        .enemies
        .spawn_kind(Kind::Hare, [650.0, 1400.0])
        .unwrap();
    app.studio_present();
    app.studio_present();
    let rev = app.editor.map_revision();
    let chunks = app.sim.world.chunks.len();
    app.studio_place([540.0, 1400.0]);
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    app.modifiers = ModifiersState::SHIFT;
    app.studio_place([600.0, 1400.0]);
    let actor = app.sim.enemies.entities.iter().find(|e| e.id == c).unwrap();
    let bounds = scene::actor_bounds(actor);
    app.studio_place([(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5]);
    app.modifiers = ModifiersState::empty();
    ensure!(
        app.studio.as_ref().unwrap().members.len() == 3,
        "Shift picking failed to mix prop/actor ID namespaces"
    );
    ensure!(
        app.editor.map_revision() == rev && !app.editor.has_unsaved_changes(),
        "selection changed the map"
    );
    let mut studio = app.studio.take().unwrap();
    studio_group::toggle(&mut studio, app, Target::Prop(b));
    ensure!(
        studio.members.len() == 2,
        "Shift toggle did not remove member"
    );
    studio_group::toggle(&mut studio, app, Target::Prop(b));
    app.studio = Some(studio);
    let group = studio_group::bounds(app.studio.as_ref().unwrap(), app).unwrap();
    let pivot = [(group[0] + group[2]) * 0.5, (group[1] + group[3]) * 0.5];
    app.studio_place(pivot);
    ensure!(
        app.studio.as_ref().unwrap().gizmo.is_some(),
        "group center did not start gesture"
    );
    let layout = app.layout();
    let p = layout.point([pivot[0] + 16.0, pivot[1] - 8.0], app.sim.camera);
    app.cursor = PhysicalPosition::new((p[0] * layout.dpi) as f64, (p[1] * layout.dpi) as f64);
    app.editor_motion();
    ensure!(
        (Editor::object_pose(&app.sim, a).unwrap().0[0] - 556.0).abs() < 0.001,
        "group did not move first prop"
    );
    ensure!(
        (Editor::object_pose(&app.sim, b).unwrap().0[0] - 616.0).abs() < 0.001,
        "group did not move second prop"
    );
    ensure!(
        app.editor.map_revision() == rev,
        "group preview created history"
    );
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    app.editor.undo(&mut app.sim);
    ensure!(
        app.editor.map_revision() == rev
            && Editor::object_pose(&app.sim, a).unwrap().0 == [540.0, 1400.0],
        "group Undo did not restore whole scene"
    );
    // Arrow nudge moves the entire selection; cancelling body drag retains it.
    app.editor_key(KeyCode::ArrowRight, true, false, None);
    app.editor_key(KeyCode::ArrowRight, false, false, None);
    ensure!(
        (Editor::object_pose(&app.sim, a).unwrap().0[0] - 541.0).abs() < 0.001
            && (Editor::object_pose(&app.sim, b).unwrap().0[0] - 601.0).abs() < 0.001,
        "group arrow moved only primary"
    );
    app.editor.undo(&mut app.sim);
    app.studio_place([540.0, 1400.0]);
    ensure!(
        app.studio.as_ref().unwrap().gizmo.is_some(),
        "selected member did not drag group"
    );
    let p = app.layout().point([560.0, 1410.0], app.sim.camera);
    let dpi = app.layout().dpi;
    app.cursor = PhysicalPosition::new((p[0] * dpi) as f64, (p[1] * dpi) as f64);
    app.editor_motion();
    app.editor_key(KeyCode::Escape, true, false, None);
    ensure!(
        app.studio.as_ref().unwrap().members.len() == 3
            && app.editor.map_revision() == rev
            && Editor::object_pose(&app.sim, a).unwrap().0 == [540.0, 1400.0],
        "group body Esc lost members/history"
    );
    // A blank-area drag selects intersecting objects; it never starts terrain painting.
    app.studio_place([520.0, 1370.0]);
    ensure!(
        app.studio.as_ref().unwrap().marquee.is_some(),
        "blank drag did not start marquee"
    );
    let p = app.layout().point([615.0, 1420.0], app.sim.camera);
    let dpi = app.layout().dpi;
    app.cursor = PhysicalPosition::new((p[0] * dpi) as f64, (p[1] * dpi) as f64);
    app.editor_motion();
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    ensure!(
        app.studio.as_ref().unwrap().members.len() == 2
            && app
                .studio
                .as_ref()
                .unwrap()
                .members
                .contains(&Target::Prop(a))
            && app
                .studio
                .as_ref()
                .unwrap()
                .members
                .contains(&Target::Prop(b)),
        "marquee did not select two intersecting crates"
    );
    app.modifiers = ModifiersState::SHIFT;
    app.studio_place([625.0, 1360.0]);
    let p = app.layout().point([675.0, 1420.0], app.sim.camera);
    app.cursor = PhysicalPosition::new((p[0] * dpi) as f64, (p[1] * dpi) as f64);
    app.editor_motion();
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    app.modifiers = ModifiersState::empty();
    ensure!(
        app.studio.as_ref().unwrap().members.len() == 3,
        "additive marquee dropped previous selection"
    );
    app.studio_place([510.0, 1360.0]);
    app.editor_key(KeyCode::Escape, true, false, None);
    ensure!(
        app.studio.as_ref().unwrap().members.len() == 3
            && app.studio.as_ref().unwrap().marquee.is_none(),
        "Esc did not preserve selection after marquee"
    );
    let before = Editor::object_pose(&app.sim, a).unwrap();
    app.ui_action(crate::editor_ui::Action::Delete, None);
    ensure!(
        Editor::object_pose(&app.sim, a).unwrap() == before && app.sim.physics.props.len() == 2,
        "group Delete silently removed one member"
    );
    app.studio_present();
    let pixels = capture::read_frame(
        app.renderer.as_mut().unwrap(),
        &mut app.sim,
        [600.0, 1400.0],
    )?;
    capture::write_ppm("/tmp/strata-studio-groups.ppm", 1600, 1000, &pixels)?;
    app.studio.as_mut().unwrap().pick_planes = [true, false, true];
    app.studio_present();
    ensure!(
        app.studio.as_ref().unwrap().members.is_empty(),
        "locked plane kept group members"
    );
    ensure!(
        app.editor.map_revision() == rev && app.sim.world.chunks.len() == chunks,
        "selection streamed/edited the world"
    );
    app.studio.as_mut().unwrap().pick_planes = [true; 3];
    app.editor.choose_asset(strata_native::editor::Asset::Crate);
    app.studio_present();
    ensure!(
        app.editor.tool == MapTool::Place && app.studio.as_ref().unwrap().members.is_empty(),
        "selection overrode placement template"
    );
    println!(
        "GROUP SELECTION PASS: Shift toggle · mixed identities · one Undo · marquee/additive/Esc · plane filters · no scene edits or streaming"
    );
    Ok(())
}
