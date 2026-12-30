//! Offscreen validation of the native UI and editor coordinate routing.
use crate::{
    App,
    app_storage::{DraftChoice, MapAction, MapRequest, Storage},
    capture,
    editor_ui::{self, Action, Layout},
    renderer::Renderer,
};
use anyhow::{Result, ensure};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use strata_native::{
    editor::{Asset, Editor, MapTool},
    save::Snapshot,
    simulation::Simulation,
};
pub fn run(legacy_map: Option<&Path>) -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    gpu.resize(1600, 1000);
    ensure!(gpu.ui.has_cyrillic(), "UI font lacks Cyrillic");
    let mut sim = Simulation::new(137);
    sim.camera = [70.0, 1010.0];
    sim.free_camera = true;
    sim.night = false;
    for cy in 7..12 {
        for cx in 0..7 {
            sim.world
                .chunks
                .insert((cx, cy), sim.world.terrain.generate(cx, cy));
        }
    }
    for _ in 0..12 {
        sim.forest.update(
            &sim.world,
            &mut sim.physics,
            sim.camera,
            sim.tick,
            0.0,
            &mut sim.sparks,
        );
    }
    sim.scenery
        .step(&mut sim.world, &mut sim.physics, sim.camera);
    let mut editor = Editor::default();
    editor.enabled = true;
    editor.radius = 14;
    let layout = Layout::new([1600, 1000], 1.0, true);
    check_catalog_pages(&mut gpu, &sim, &layout)?;
    check_glow_panel(&mut gpu, &mut sim)?;
    let mouse = [layout.viewport.x + 480.0, layout.viewport.y + 390.0];
    for dpi in [1.0, 2.0] {
        let l = Layout::new([(1280.0 * dpi) as u32, (860.0 * dpi) as u32], dpi, true);
        let world = [sim.camera[0] + 137.25, sim.camera[1] + 149.5];
        let back = l.world(l.point(world, sim.camera), sim.camera);
        ensure!(
            (back[0] - world[0]).abs() < 0.001 && (back[1] - world[1]).abs() < 0.001,
            "DPI mapping changed world coordinates"
        );
        ensure!((l.scale * dpi).fract() == 0.0, "scene scale is fractional");
        let camera = [100.9, 200.8];
        let picked = l.world(
            [
                l.viewport.x + 10.75 * l.scale,
                l.viewport.y + 20.75 * l.scale,
            ],
            camera,
        );
        ensure!(
            picked.map(f32::floor) == [110.0, 220.0],
            "fractional camera picking disagrees with rendered cell: {picked:?}"
        );
    }
    let mut frame = editor_ui::build(&editor, &sim, &layout, mouse, "Тестовый мир", "", None);
    for dpi in [1.0, 2.0] {
        let layout = Layout::new([(1000.0 * dpi) as u32, (800.0 * dpi) as u32], dpi, true);
        let toolbar = editor_ui::build(&editor, &sim, &layout, mouse, "Тестовый мир", "", None);
        for action in [Action::OpenFile, Action::Save, Action::SaveAs] {
            let hit = toolbar.hits.iter().find(|h| h.action == action);
            ensure!(
                hit.is_some_and(|h| toolbar
                    .hit([h.rect.x + h.rect.w * 0.5, h.rect.y + 16.0])
                    .is_some_and(|h| h.action == action)),
                "file command has no accessible hit target: {action:?}"
            );
        }
    }
    ensure!(
        frame
            .hit([50.0, 280.0])
            .is_some_and(|h| matches!(h.action, Action::Material(_))),
        "material palette has no hit target"
    );
    gpu.ui_visible = true;
    gpu.editor_light = true;
    gpu.set_viewport([layout.area.x, layout.area.y, layout.area.w, layout.area.h]);
    gpu.ui.prepare(
        &gpu.queue,
        &mut frame,
        [1600, 1000],
        editor.preview.as_ref(),
        editor.revision,
    );
    let aim = layout.world(mouse, sim.camera);
    let pixels = capture::read_frame(&mut gpu, &mut sim, aim)?;
    capture::write_ppm("/tmp/strata-editor.ppm", 1600, 1000, &pixels)?;
    // Native UI strokes must retain intermediate one-screen-pixel text edges,
    // independent of the larger integer grid of the game viewport.
    let mut distinct = std::collections::HashSet::new();
    for y in 15..44 {
        for x in 18..114 {
            let at = (y * 1600 + x) * 3;
            distinct.insert([pixels[at], pixels[at + 1], pixels[at + 2]]);
        }
    }
    ensure!(
        distinct.len() > 30,
        "UI text is not antialiased at window resolution"
    );
    editor.choose_asset(Asset::Tree);
    let mut frame = editor_ui::build(&editor, &sim, &layout, mouse, "Тестовый мир", "", None);
    gpu.ui.prepare(
        &gpu.queue,
        &mut frame,
        [1600, 1000],
        editor.preview.as_ref(),
        editor.revision,
    );
    let aim = layout.world(mouse, sim.camera);
    let pixels = capture::read_frame(&mut gpu, &mut sim, aim)?;
    capture::write_ppm("/tmp/strata-editor-objects.ppm", 1600, 1000, &pixels)?;
    editor.tab = 2;
    let mut frame = editor_ui::build(&editor, &sim, &layout, mouse, "Тестовый мир", "", None);
    for action in [
        Action::FogZone(true),
        Action::FogColor(0),
        Action::FogDensity(false),
        Action::FogDensity(true),
    ] {
        ensure!(
            frame.hits.iter().any(|h| h.action == action),
            "fog control has no hit target: {action:?}"
        );
    }
    gpu.ui.prepare(
        &gpu.queue,
        &mut frame,
        [1600, 1000],
        editor.preview.as_ref(),
        editor.revision,
    );
    let pixels = capture::read_frame(&mut gpu, &mut sim, aim)?;
    capture::write_ppm("/tmp/strata-editor-fog.ppm", 1600, 1000, &pixels)?;
    editor.tab = 0;
    let mut app = App::new();
    app.sim = sim;
    app.renderer = Some(gpu);
    app.editor = editor;
    app.editor.tool = MapTool::Brush;
    app.editor_present();
    let atmosphere = app.sim.map_metadata.fog.clone();
    app.ui_action(Action::Tab(2), None);
    app.ui_action(Action::FogZone(true), None);
    app.ui_action(Action::FogPreset(0x123456), None);
    ensure!(
        app.sim.map_metadata.fog.caves.color == [0x12, 0x34, 0x56],
        "fog preset did not reach cave profile"
    );
    ensure!(
        app.sim.map_metadata.fog.forest == atmosphere.forest,
        "cave edit changed surface fog"
    );
    app.ui_action(Action::Undo, None);
    ensure!(
        app.sim.map_metadata.fog == atmosphere,
        "fog undo failed through UI"
    );
    app.ui_action(Action::Tab(0), None);
    app.editor_present();
    let before = app
        .sim
        .world
        .chunks
        .values()
        .map(|c| c.cells.clone())
        .collect::<Vec<_>>();
    app.cursor = winit::dpi::PhysicalPosition::new(50.0, 280.0);
    app.editor_mouse(
        winit::event::MouseButton::Left,
        winit::event::ElementState::Pressed,
    );
    app.editor_mouse(
        winit::event::MouseButton::Left,
        winit::event::ElementState::Released,
    );
    let after = app
        .sim
        .world
        .chunks
        .values()
        .map(|c| c.cells.clone())
        .collect::<Vec<_>>();
    ensure!(before == after, "clicking UI painted the map");
    app.editor.tool = MapTool::Brush;
    app.editor.material = 2;
    app.editor.radius = 1;
    app.editor.tab = 0;
    app.editor_present();
    let viewport = app.layout().viewport;
    app.cursor =
        winit::dpi::PhysicalPosition::new((viewport.x + 120.0) as f64, (viewport.y + 120.0) as f64);
    app.editor_mouse(
        winit::event::MouseButton::Left,
        winit::event::ElementState::Pressed,
    );
    let painted = app
        .sim
        .world
        .chunks
        .values()
        .flat_map(|c| &c.cells)
        .filter(|&&m| m == 2)
        .count();
    app.cursor = winit::dpi::PhysicalPosition::new(15.0, 150.0);
    app.editor_motion();
    ensure!(
        app.sim
            .world
            .chunks
            .values()
            .flat_map(|c| &c.cells)
            .filter(|&&m| m == 2)
            .count()
            == painted,
        "dragging onto a panel painted behind the UI"
    );
    app.editor_mouse(
        winit::event::MouseButton::Left,
        winit::event::ElementState::Released,
    );
    let original = app.sim.world.get(100, 1100);
    app.ui_action(Action::Run, None);
    {
        let r = app.renderer.as_mut().unwrap();
        r.environment
            .water
            .flush(&r.device, &r.queue, &mut app.sim.world)?;
    }
    app.editor.waiting = false;
    app.start_pending_test();
    ensure!(!app.editor.paused, "test mode did not start");
    app.sim.world.set(100, 1100, 2);
    app.ui_action(Action::Run, None);
    ensure!(
        app.editor.paused && app.sim.world.get(100, 1100) == original,
        "test mode overwrote the edited map"
    );
    app.editor.material = 255;
    app.editor.tool = MapTool::Brush;
    app.editor.radius = 2;
    app.editor.begin(&mut app.sim, [370.0, 1100.0]);
    app.editor.end(&mut app.sim);
    app.editor_present();
    {
        let r = app.renderer.as_mut().unwrap();
        capture::read_frame(r, &mut app.sim, [370.0, 1100.0])?;
        r.environment
            .water
            .flush(&r.device, &r.queue, &mut app.sim.world)?;
    }
    let (key, i) = strata_native::world::World::location(370, 1100);
    ensure!(
        app.sim.world.chunks[&key].water[i] == 1.0,
        "water brush did not reach GPU"
    );
    app.editor.undo(&mut app.sim);
    app.editor_present();
    {
        let r = app.renderer.as_mut().unwrap();
        capture::read_frame(r, &mut app.sim, [370.0, 1100.0])?;
        r.environment
            .water
            .flush(&r.device, &r.queue, &mut app.sim.world)?;
    }
    ensure!(
        app.sim.world.chunks[&key].water[i] == 0.0,
        "undo left water on GPU"
    );
    let dir = tempfile::tempdir()?;
    check_draft_storage(&mut app, dir.path())?;
    check_file_selection(&mut app, dir.path(), legacy_map)?;
    check_project_restart(&mut app, dir.path())?;
    println!(
        "GPU EDITOR PASS: native UI · DPI mapping · object preview · water undo · test restore · unsaved draft prompts · save failure and retry · selected file round trip · project restart"
    );
    Ok(())
}

fn check_project_restart(app: &mut App, directory: &Path) -> Result<()> {
    let root = directory.join("Общий проект");
    std::fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    app.project_root = Some(root.clone());
    app.map_path = None;
    app.map_request = None;
    app.editor.enabled = true;
    app.editor.paused = true;
    let mut fog = app.sim.map_metadata.fog.clone();
    fog.caves.color = [87, 39, 121];
    app.editor.set_fog(&mut app.sim, fog.clone());
    app.sim.world.set(100, 1100, 3);
    app.ui_action(Action::Save, None);
    wait_for_storage(app)?;
    let first = root.join("maps/world.strata").canonicalize()?;
    ensure!(
        app.map_path.as_ref() == Some(&first) && !app.editor.has_unsaved_changes(),
        "project save did not finish cleanly"
    );
    // Fresh application instances use the same startup path as both real hosts.
    let mut restarted = App::new();
    restarted.open_project(Some(root.clone()), None)?;
    ensure!(
        restarted.map_path.as_ref() == Some(&first)
            && restarted.sim.world.get(100, 1100) == Some(3)
            && restarted.sim.map_metadata.fog == fog,
        "fresh application lost the saved project edits"
    );

    let selected = root.join("maps/Другая карта.strata");
    fog.caves.color = [44, 99, 123];
    app.editor.set_fog(&mut app.sim, fog.clone());
    ensure!(
        app.start_save(selected.clone()),
        "project Save As did not start"
    );
    wait_for_storage(app)?;
    restarted.open_project(Some(root.clone()), None)?;
    ensure!(
        restarted.map_path == Some(selected.canonicalize()?)
            && restarted.sim.map_metadata.fog == fog,
        "restart ignored the file chosen by Save As"
    );

    app.request_map_action(MapAction::Load(first.clone()));
    wait_for_storage(app)?;
    restarted.open_project(Some(root), None)?;
    ensure!(
        restarted.map_path == Some(first)
            && restarted.sim.map_metadata.fog.caves.color == [87, 39, 121],
        "restart ignored the explicitly opened file"
    );
    app.project_root = None;
    Ok(())
}

fn wait_for_storage(app: &mut App) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !matches!(app.storage, Storage::Idle) {
        ensure!(Instant::now() < deadline, "file operation timed out");
        app.poll_storage();
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

fn check_draft_storage(app: &mut App, dir: &Path) -> Result<()> {
    app.map_path = Some(dir.join("world.strata"));
    app.request_map_action(MapAction::Load(app.save_destination()));
    ensure!(
        app.map_request == Some(MapRequest::Confirm(MapAction::Load(app.save_destination()))),
        "load skipped the draft prompt"
    );
    app.editor_present();
    let hits = &app.ui_frame.as_ref().unwrap().hits;
    ensure!(
        hits.len() == 3 && hits.iter().all(|h| matches!(h.action, Action::Draft(_))),
        "modal exposes map controls"
    );
    let cancel = hits
        .iter()
        .find(|h| h.action == Action::Draft(DraftChoice::Cancel))
        .unwrap()
        .rect;
    app.cursor =
        winit::dpi::PhysicalPosition::new((cancel.x + 5.0) as f64, (cancel.y + 5.0) as f64);
    app.editor_mouse(
        winit::event::MouseButton::Left,
        winit::event::ElementState::Pressed,
    );
    ensure!(
        app.map_request.is_none()
            && matches!(app.storage, Storage::Idle)
            && app.editor.has_unsaved_changes(),
        "cancel replaced or marked the draft saved"
    );

    app.request_map_action(MapAction::Load(app.save_destination()));
    app.ui_action(Action::Draft(DraftChoice::Discard), None);
    wait_for_storage(app)?;
    ensure!(
        app.status.contains("Ошибка загрузки") && app.editor.has_unsaved_changes(),
        "failed load discarded the draft"
    );

    // Close with an active water rectangle so the save must flush its last edits to the GPU.
    {
        let r = app.renderer.as_mut().unwrap();
        capture::read_frame(r, &mut app.sim, [370.0, 1100.0])?;
    }
    app.editor.tool = MapTool::Rectangle;
    app.editor.material = 255;
    app.editor.begin(&mut app.sim, [370.0, 1100.0]);
    let blocker = dir.join("file-instead-of-directory");
    std::fs::write(&blocker, b"test")?;
    app.map_path = Some(blocker.join("world.strata"));
    app.request_map_action(MapAction::Close);
    app.confirm_map_action(DraftChoice::Save);
    wait_for_storage(app)?;
    ensure!(
        app.map_request.is_none()
            && app.status.contains("Ошибка сохранения")
            && app.editor.has_unsaved_changes(),
        "write error closed the app or cleared the draft"
    );

    app.map_path = Some(dir.join("world.strata"));
    app.request_map_action(MapAction::Close);
    app.confirm_map_action(DraftChoice::Save);
    ensure!(
        app.map_request == Some(MapRequest::AfterStorage(MapAction::Close)),
        "close did not wait for retry"
    );
    wait_for_storage(app)?;
    ensure!(
        app.map_request == Some(MapRequest::Exit) && !app.editor.has_unsaved_changes(),
        "successful retry did not close the saved draft"
    );
    let restored = Snapshot::read(&app.save_destination())?.restore()?;
    let (key, i) = strata_native::world::World::location(370, 1100);
    ensure!(
        restored.world.chunks[&key].water[i] == 1.0,
        "save lost the final water rectangle"
    );

    app.map_request = None;
    let mut fog = app.sim.map_metadata.fog.clone();
    fog.caves.color = [9, 8, 7];
    app.editor.set_fog(&mut app.sim, fog.clone());
    app.request_map_action(MapAction::Load(app.save_destination()));
    app.confirm_map_action(DraftChoice::Save);
    wait_for_storage(app)?;
    ensure!(
        app.status == "Мир загружен"
            && !app.editor.has_unsaved_changes()
            && app.sim.map_metadata.fog == fog,
        "save and load did not restore the new draft"
    );
    Ok(())
}

fn check_file_selection(app: &mut App, dir: &Path, legacy_map: Option<&Path>) -> Result<()> {
    let original = app.save_destination();
    let original_bytes = std::fs::read(&original)?;
    let selected = dir.join("Копия карты.strata");
    let mut fog = app.sim.map_metadata.fog.clone();
    fog.caves.color = [31, 42, 53];
    app.editor.set_fog(&mut app.sim, fog.clone());
    ensure!(app.start_save(selected.clone()), "Save As did not start");
    ensure!(
        app.map_path.as_ref() == Some(&original) && app.map_name() == "world",
        "Save As changed the path before writing"
    );
    wait_for_storage(app)?;
    ensure!(
        app.map_path.as_ref() == Some(&selected)
            && app.map_name() == "Копия карты"
            && !app.editor.has_unsaved_changes()
            && std::fs::read(&original)? == original_bytes
            && Snapshot::read(&selected)?.restore()?.map_metadata.fog == fog,
        "Save As failed to save a separate copy or switch the active file"
    );

    fog.caves.color = [61, 72, 83];
    app.editor.set_fog(&mut app.sim, fog.clone());
    let missing = dir.join("missing.strata");
    app.request_map_action(MapAction::Load(missing));
    app.confirm_map_action(DraftChoice::Discard);
    wait_for_storage(app)?;
    ensure!(
        app.map_path.as_ref() == Some(&selected)
            && app.map_name() == "Копия карты"
            && app.editor.has_unsaved_changes()
            && app.sim.map_metadata.fog == fog
            && app.status.contains("Ошибка загрузки"),
        "failed open replaced the active file or discarded the draft"
    );

    let target = legacy_map.unwrap_or(&original);
    let expected = Snapshot::read(target)?.restore()?;
    app.request_map_action(MapAction::Load(target.to_path_buf()));
    app.confirm_map_action(DraftChoice::Save);
    wait_for_storage(app)?;
    ensure!(
        app.map_path.as_deref() == Some(target)
            && app.map_name() == target.file_stem().unwrap().to_string_lossy()
            && !app.editor.has_unsaved_changes()
            && app.sim.world.terrain.seed == expected.world.terrain.seed
            && app.sim.world.chunks.len() == expected.world.chunks.len()
            && app.sim.map_metadata.fog == expected.map_metadata.fog
            && Snapshot::read(&selected)?.restore()?.map_metadata.fog == fog,
        "opening the selected map failed or saved the draft to the wrong file"
    );
    if let Some(path) = legacy_map {
        println!("Legacy map opened: {}", path.display());
    }
    Ok(())
}

fn check_glow_panel(gpu: &mut Renderer, sim: &mut Simulation) -> Result<()> {
    let mut editor = Editor::default();
    editor.enabled = true;
    editor.tab = 1;
    editor.glow_panel = true;
    for dpi in [1.0, 2.0] {
        let size = [(1000.0 * dpi) as u32, (800.0 * dpi) as u32];
        let layout = Layout::new(size, dpi, true);
        let mut frame = editor_ui::build(&editor, sim, &layout, [0.0; 2], "Свечение", "", None);
        for action in [
            Action::GlowPanel,
            Action::GlowIntensity,
            Action::GlowRadius,
            Action::GlowColor(0),
            Action::GlowColor(1),
            Action::GlowColor(2),
        ] {
            let h = frame
                .hits
                .iter()
                .find(|h| h.action == action)
                .expect("glow control missing");
            ensure!(
                frame
                    .hit([h.rect.x + h.rect.w * 0.5, h.rect.y + h.rect.h * 0.5])
                    .is_some_and(|h| h.action == action),
                "glow control is obscured: {action:?}"
            );
        }
        if dpi == 1.0 {
            gpu.resize(size[0], size[1]);
            gpu.ui_visible = true;
            gpu.editor_light = true;
            gpu.set_viewport([layout.area.x, layout.area.y, layout.area.w, layout.area.h]);
            gpu.ui.prepare(&gpu.queue, &mut frame, size, None, 0);
            let pixels = capture::read_frame(gpu, sim, [0.0; 2])?;
            capture::write_ppm("/tmp/strata-editor-glow.ppm", size[0], size[1], &pixels)?;
        }
    }
    gpu.resize(1600, 1000);
    println!("PASS glow inspector: all sliders accessible at DPI 1 and 2");
    Ok(())
}
fn check_catalog_pages(gpu: &mut Renderer, sim: &Simulation, layout: &Layout) -> Result<()> {
    let catalog = strata_native::catalog::get();
    let mut editor = Editor::default();
    editor.enabled = true;
    editor.tab = 1;
    let mut seen = std::collections::BTreeSet::new();
    for page in 0..catalog.presets.len().div_ceil(8) {
        editor.library_page = page;
        let mut frame = editor_ui::build(&editor, sim, layout, [0.0, 0.0], "Catalog", "", None);
        for hit in &frame.hits {
            if let Action::Preset(index) = hit.action {
                let index = index as usize;
                ensure!(
                    index / 8 == page && index < catalog.presets.len(),
                    "wrong catalog page binding"
                );
                ensure!(
                    frame.has_text(&catalog.presets[index].name),
                    "missing configured preset label"
                );
                seen.insert(index);
            }
        }
        gpu.ui
            .prepare(&gpu.queue, &mut frame, [1600, 1000], None, 0);
    }
    ensure!(
        seen.len() == catalog.presets.len(),
        "catalog entries are unreachable in the editor"
    );
    println!(
        "PASS catalog UI: {} presets, all page bindings and configured labels",
        seen.len()
    );
    Ok(())
}
