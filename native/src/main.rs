mod actor_checks;
mod algae_checks;
mod app_editor;
mod app_storage;
mod app_studio;
mod appearance_checks;
mod audit_checks;
mod bloom;
mod body_checks;
mod bubble_checks;
mod canopy_checks;
mod capture;
mod cave_relief_checks;
mod chain_checks;
mod cloud_checks;
mod content_checks;
mod current_checks;
mod editor_checks;
mod editor_light_checks;
mod editor_ui;
#[path = "engine/ui_painter.rs"]
mod egui_painter;
mod environment;
mod environment_view;
mod fallen_checks;
mod far_checks;
mod far_layer;
mod field_bench;
mod flora_checks;
mod fracture_checks;
mod frame_bench;
mod gas;
mod gas_checks;
mod glow_checks;
mod gpu_boundary_checks;
mod gpu_cell_checks;
mod gpu_chain_checks;
mod gpu_cluster_checks;
mod gpu_exclusion_checks;
mod gpu_field_checks;
mod gpu_flow_checks;
mod gpu_grains_checks;
mod gpu_grains_gpu;
mod gpu_group_checks;
mod gpu_island_checks;
mod gpu_pair_checks;
mod gpu_path_checks;
mod gpu_physics_checks;
mod gpu_pinned_path_checks;
mod ice_body_checks;
mod insect_checks;
mod insect_force_checks;
mod island_checks;
mod kikimora_checks;
mod lake_checks;
mod landscape_checks;
mod layer_checks;
mod leaf_feedback;
mod leaf_water_checks;
mod library_material_checks;
mod light_pass_checks;
#[cfg(target_os = "macos")]
mod macos_quit;
mod material_gpu;
mod material_model_checks;
mod material_pattern_preview;
mod motion_checks;
mod outcrop_checks;
mod player_light_checks;
mod reactive_checks;
mod renderer;
mod skylight;
mod snow_checks;
mod snow_load_checks;
mod spark_checks;
mod stone_structure_checks;
mod studio_backdrop_checks;
mod studio_checks;
mod studio_environment;
mod studio_environment_checks;
mod studio_far;
mod studio_far_checks;
mod studio_gizmo;
mod studio_group;
mod studio_map;
mod studio_scene;
mod studio_ui;
mod surface;
mod surface_checks;
mod terrain_speck_checks;
mod thermal_gameplay_checks;
mod thermal_world_checks;
mod ui_font;
mod water;
mod water_checks;
mod water_column_checks;
mod water_contact_checks;
mod water_edge_checks;
mod water_equilibrium_checks;
mod water_flow_checks;
mod water_pass_checks;
mod water_refraction_checks;
mod water_region_checks;
mod water_snapshot_checks;
mod wave_checks;
mod weather_force_checks;
use anyhow::Result;
fn editor_application() -> bool {
    env!("CARGO_BIN_NAME") == "strata-editor"
}
fn application_title() -> String {
    let pack = strata_native::game_data::initial();
    if editor_application() {
        format!(
            "{} Editor · {}",
            pack.manifest.name,
            pack.root
                .as_deref()
                .map_or_else(|| "embedded".into(), |p| p.display().to_string())
        )
    } else {
        pack.manifest.name.clone()
    }
}
use app_storage::{MapAction, MapRequest, Storage};
use renderer::Renderer;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use strata_native::{
    physics::BodyKind,
    simulation::{Input, Simulation},
    weapons::Weapon,
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::{Fullscreen, Window, WindowId},
};

#[derive(Clone, Copy)]
enum Tool {
    Sand,
    Water,
    Crate,
    Rock,
    Beam,
    Lamp,
    Boulder,
    Cliff,
}
impl Tool {
    fn label(self) -> &'static str {
        match self {
            Self::Sand => "sand",
            Self::Water => "water",
            Self::Crate => "crate",
            Self::Rock => "rock",
            Self::Beam => "beam",
            Self::Lamp => "lamp",
            Self::Boulder => "boulder (Alt: rear / Shift: front)",
            Self::Cliff => "cliff (Alt: rear / Shift: front)",
        }
    }
    fn body(self) -> Option<BodyKind> {
        match self {
            Self::Crate => Some(BodyKind::Crate),
            Self::Rock => Some(BodyKind::Rock),
            Self::Beam => Some(BodyKind::Beam),
            _ => None,
        }
    }
}
struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    sim: Simulation,
    input: Input,
    cursor: PhysicalPosition<f64>,
    last: Instant,
    start: Instant,
    accumulator: f32,
    report: Instant,
    frames: u32,
    cpu_ms: f64,
    error: Option<String>,
    tool: Tool,
    right_down: bool,
    modifiers: ModifiersState,
    storage: Storage,
    map_request: Option<MapRequest>,
    map_path: Option<std::path::PathBuf>,
    project_root: Option<std::path::PathBuf>,
    status: String,
    editor: strata_native::editor::Editor,
    studio: Option<studio_ui::Studio>,
    ui_frame: Option<editor_ui::Frame>,
    ui_drag: Option<editor_ui::Action>,
    pan: Option<([f64; 2], [f32; 2])>,
    editor_saved_free: bool,
    seed_input: Option<String>,
    preview_pending: bool,
    preview_last: Instant,
    test_snapshot: Option<strata_native::save::Snapshot>,
    pending_test: bool,
    editor_region: Option<(i32, i32)>,
    occluded: bool,
    content_reload: strata_native::content_reload::Watcher,
}
impl App {
    fn new() -> Self {
        let mut sim = Simulation::new(strata_native::game_data::initial().world.default_seed);
        if std::env::args().any(|a| a == "--thermal-demo") {
            let _ = strata_native::thermal::visit_lake(&mut sim);
        }
        Self {
            window: None,
            renderer: None,
            sim,
            input: Input::default(),
            cursor: PhysicalPosition::new(400.0, 300.0),
            last: Instant::now(),
            start: Instant::now(),
            accumulator: 0.0,
            report: Instant::now(),
            frames: 0,
            cpu_ms: 0.0,
            error: None,
            tool: Tool::Water,
            right_down: false,
            modifiers: ModifiersState::empty(),
            storage: Storage::Idle,
            map_request: None,
            map_path: None,
            project_root: None,
            status: String::new(),
            editor: Default::default(),
            studio: None,
            ui_frame: None,
            ui_drag: None,
            pan: None,
            editor_saved_free: false,
            seed_input: None,
            preview_pending: false,
            preview_last: Instant::now(),
            test_snapshot: None,
            pending_test: false,
            editor_region: None,
            occluded: false,
            content_reload: strata_native::content_reload::Watcher::start(),
        }
    }
    fn poll_content(&mut self) {
        use strata_native::content_reload::Event;
        while let Some(event) = self.content_reload.poll() {
            match event {
                Event::Ready(data) => {
                    let old = strata_native::game_data::live();
                    if old.atlas != data.atlas {
                        if let Some(renderer) = self.renderer.as_ref() {
                            renderer.reload_actor_atlas(&data.atlas);
                        }
                    }
                    self.sim.effects.set_presets(data.effects);
                    strata_native::game_data::install_live(data);
                    self.status="Игровые ресурсы, оружие и эффекты обновлены".into();
                }
                Event::RestartRequired => self.status="Игровые данные проверены; для физики, геометрии или генерации нужен перезапуск".into(),
                Event::Failed(error) => self.status=format!("Ресурсы не обновлены: {error}"),
            }
        }
    }
    fn paint(&mut self) {
        self.input.brush = self.right_down && matches!(self.tool, Tool::Sand);
        self.input.lamp = self.right_down && matches!(self.tool, Tool::Lamp);
        self.input.water = self.right_down && matches!(self.tool, Tool::Water);
        self.input.spawn = if self.right_down {
            self.tool.body()
        } else {
            None
        };
    }
    fn aim(&self) -> [f32; 2] {
        self.layout().world(self.mouse_logical(), self.sim.camera)
    }
    fn advance_fixed_ticks(&mut self, dt: f32) -> Result<bool> {
        let mut synchronized = false;
        if !self.far_view_isolated() {
            self.sim
                .physics
                .stream_bodies_in_world(&self.sim.world, self.sim.camera);
            self.sim.world.stream(self.sim.camera);
        }
        if let Some(error) = self.sim.world.archive_error.take() {
            self.status = format!("Не удалось прочитать/выгрузить чанк: {error}");
        }
        self.prepare_edit_region();
        if let Some(warning) = self.renderer.as_mut().unwrap().environment.warning.take() {
            self.status = format!("Повторяем чтение воды: {warning}");
        }
        self.accumulator = (self.accumulator + dt).min(8.0 / 60.0);
        let aim = self.aim();
        while self.accumulator >= 1.0 / 60.0 {
            if !self.editor.enabled || !self.editor.paused {
                if !self
                    .renderer
                    .as_mut()
                    .unwrap()
                    .environment_ready(&mut self.sim)?
                {
                    break;
                }
                self.sim.step(&self.input, aim, 1.0 / 60.0);
                self.renderer
                    .as_mut()
                    .unwrap()
                    .advance_environment(&mut self.sim)?;
                synchronized = true;
            }
            self.accumulator -= 1.0 / 60.0;
        }
        Ok(synchronized)
    }
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_none() || self.occluded {
            return;
        }
        if self.editor.enabled
            && self.editor.paused
            && !self.editor.waiting
            && !self.storage_blocks_input()
            && self.studio.as_ref().is_some_and(|s| {
                s.overview || matches!(s.mode, studio_ui::Mode::Material | studio_ui::Mode::Drawing)
            })
        {
            self.editor_present();
            if let Err(e) = self.renderer.as_mut().unwrap().present() {
                self.error = Some(e.to_string());
                event_loop.exit();
            }
            self.last = Instant::now();
            return;
        }
        if self.editor.waiting && !self.storage_blocks_input() {
            let r = self.renderer.as_mut().unwrap();
            if let Err(error) = r.environment.collect(&r.device, &mut self.sim) {
                self.status = format!("Повторяем чтение воды: {error}");
                r.environment.water.retry_failed();
            }
            if r.environment.checkpoint_ready(&self.sim) {
                self.editor.waiting = false;
                self.start_pending_test();
            }
        }
        if self.editor.waiting || self.storage_blocks_input() {
            self.editor_present();
            if let Err(e) = self.renderer.as_mut().unwrap().present() {
                self.error = Some(e.to_string());
                event_loop.exit();
            }
            self.last = Instant::now();
            return;
        }
        self.poll_content();
        let begin = Instant::now();
        let dt = begin.duration_since(self.last).as_secs_f32().min(0.1);
        self.last = begin;
        self.editor_update(dt);
        let synchronized = match self.advance_fixed_ticks(dt) {
            Ok(synchronized) => synchronized,
            Err(error) => {
                self.error = Some(error.to_string());
                event_loop.exit();
                return;
            }
        };
        let aim = self.aim();
        self.editor_present();
        let renderer = self.renderer.as_mut().unwrap();
        if renderer.modern_ui_active && !renderer.editor_scene_visible {
            if let Err(e) = renderer.present() {
                self.error = Some(e.to_string());
                event_loop.exit();
            }
            return;
        }
        if let Err(e) = (if synchronized {
            Ok(())
        } else {
            renderer.synchronize_environment(&mut self.sim)
        })
        .and_then(|()| renderer.prepare(&self.sim, aim, self.start.elapsed().as_secs_f32()))
        {
            self.error = Some(e.to_string());
            event_loop.exit();
            return;
        }
        // CPU work timing excludes waiting for the swapchain/vsync.
        self.cpu_ms += begin.elapsed().as_secs_f64() * 1000.0;
        if let Err(e) = renderer.present() {
            self.error = Some(e.to_string());
            event_loop.exit();
            return;
        }
        self.frames += 1;
        if self.report.elapsed() >= Duration::from_secs(1) {
            let fps = self.frames as f64 / self.report.elapsed().as_secs_f64();
            let cpu = self.cpu_ms / self.frames.max(1) as f64;
            self.window.as_ref().unwrap().set_title(&format!("{} · {} · {fps:.0} FPS · CPU {cpu:.2} ms · {} · HP {:.0} · {} чанков · {} · G поднять/опустить · Z/X оружие · Q динамит · E дверь · B дом · 6 светильник · Ctrl/Cmd+S сохранить · Ctrl/Cmd+O загрузить · {}",application_title(),self.map_name(),self.sim.weapon.name(),self.sim.hp,self.sim.world.chunks.len(),self.tool.label(),self.status));
            self.report = Instant::now();
            self.frames = 0;
            self.cpu_ms = 0.0;
        }
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let result = (|| -> Result<_> {
            #[cfg(target_os = "macos")]
            macos_quit::install()?;
            let w = Arc::new(
                event_loop.create_window(
                    Window::default_attributes()
                        .with_title(application_title())
                        .with_inner_size(LogicalSize::new(1280.0, 860.0))
                        .with_min_inner_size(LogicalSize::new(1000.0, 800.0)),
                )?,
            );
            let mut renderer = pollster::block_on(Renderer::new(Some(w.clone())))?;
            renderer.reset_world(self.sim.tick);
            Ok((w, renderer))
        })();
        match result {
            Ok((w, r)) => {
                println!("Native renderer: {}", r.adapter_name);
                self.window = Some(w);
                self.renderer = Some(r);
                self.last = Instant::now();
                if editor_application() || std::env::args().any(|a| a == "--editor") {
                    self.toggle_editor();
                }
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                event_loop.exit();
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if self.studio_event(&event) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.request_map_action(MapAction::Close),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Occluded(hidden) => {
                self.occluded = hidden;
                self.last = Instant::now();
            }
            WindowEvent::Focused(false) => {
                if self.studio.as_ref().is_some_and(|s| s.far.active()) {
                    self.finish_studio_pointer(false);
                }
                self.input = Input::default();
                self.right_down = false;
                self.editor.end(&mut self.sim);
                if let Some(studio) = &mut self.studio {
                    studio.gizmo = None;
                    studio.marquee = None;
                }
                self.pan = None;
                self.ui_drag = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                self.editor_motion();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.editor_wheel(delta);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.editor_mouse(button, state) {
                    return;
                }
                match button {
                    MouseButton::Left => {
                        self.input.fire = state == ElementState::Pressed;
                        if self.input.fire && !self.sim.free_camera {
                            let aim = self.aim();
                            self.sim.facing.aim(aim[0] - self.sim.player.x);
                        }
                    }
                    MouseButton::Right => {
                        self.right_down = state == ElementState::Pressed;
                        if self.right_down && matches!(self.tool, Tool::Boulder | Tool::Cliff) {
                            use strata_native::outcrops::{RockForm, RockPlane, rock_raster};
                            let point = self.aim();
                            let cliff = matches!(self.tool, Tool::Cliff);
                            let plane = if self.modifiers.alt_key() {
                                RockPlane::Background
                            } else if self.modifiers.shift_key() {
                                RockPlane::Foreground
                            } else {
                                RockPlane::Actor
                            };
                            let seed = strata_native::noise::Noise(
                                self.sim.world.terrain.seed ^ self.sim.tick as u32,
                            )
                            .hash(point[0] as i32, point[1] as i32);
                            let (w, h, form) = if cliff {
                                (
                                    120 + (seed % 55) as usize,
                                    70 + ((seed >> 8) % 55) as usize,
                                    RockForm::Cliff,
                                )
                            } else {
                                (
                                    28 + (seed % 60) as usize,
                                    20 + ((seed >> 8) % 65) as usize,
                                    RockForm::Boulder,
                                )
                            };
                            let r =
                                rock_raster([point[0] as i32, point[1] as i32], w, h, seed, form);
                            self.sim.physics.make_outcrop(
                                r,
                                plane,
                                cliff || plane != RockPlane::Actor,
                            );
                        }
                        self.paint();
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    if self.editor_key(key, down, event.repeat, event.text.as_deref()) {
                        return;
                    }
                    if down
                        && !event.repeat
                        && (self.modifiers.control_key() || self.modifiers.super_key())
                    {
                        if key == KeyCode::KeyS {
                            let action = if self.modifiers.shift_key() {
                                editor_ui::Action::SaveAs
                            } else {
                                editor_ui::Action::Save
                            };
                            self.ui_action(action, None);
                            return;
                        }
                        if key == KeyCode::KeyO {
                            self.ui_action(editor_ui::Action::OpenFile, None);
                            return;
                        }
                    }
                    match key {
                        KeyCode::KeyA | KeyCode::ArrowLeft => self.input.left = down,
                        KeyCode::KeyD | KeyCode::ArrowRight => self.input.right = down,
                        KeyCode::KeyW | KeyCode::ArrowUp => {
                            self.input.up = down;
                            self.input.jump = down;
                        }
                        KeyCode::KeyS | KeyCode::ArrowDown => self.input.down = down,
                        KeyCode::Space => self.input.jump = down,
                        KeyCode::KeyG => self.input.grab = down,
                        KeyCode::KeyE => self.input.interact = down,
                        KeyCode::KeyB if down && !event.repeat => {
                            let x = strata_native::terrain::WIDTH as f32 * 0.5 - 70.0;
                            let y = self.sim.world.terrain.surface(x as i32) as f32 - 25.0;
                            self.sim.world.bootstrap(x as i32, y as i32);
                            self.sim.teleport(x, y);
                            self.sim.camera = [x - 180.0, y - 165.0];
                        }
                        KeyCode::KeyQ => self.input.detonate = down,
                        KeyCode::KeyZ if down && !event.repeat => {
                            self.sim.weapon = self.sim.weapon.cycle(-1)
                        }
                        KeyCode::KeyX if down && !event.repeat => {
                            self.sim.weapon = self.sim.weapon.cycle(1)
                        }
                        KeyCode::F1 if down => self.sim.weapon = Weapon::Launcher,
                        KeyCode::F2 if down => self.sim.weapon = Weapon::Grenade,
                        KeyCode::F3 if down => self.sim.weapon = Weapon::MachineGun,
                        KeyCode::F4 if down => self.sim.weapon = Weapon::Flamethrower,
                        KeyCode::F5 if down => self.sim.weapon = Weapon::Shovel,
                        KeyCode::F6 if down => self.sim.weapon = Weapon::Pickaxe,
                        KeyCode::F7 if down => self.sim.weapon = Weapon::Dynamite,
                        KeyCode::KeyT if down => self.sim.weapon = Weapon::GravityGun,
                        KeyCode::F8 if down => self.sim.weapon = Weapon::Freezer,
                        KeyCode::F9 if down && !event.repeat => {
                            self.status = match strata_native::thermal::visit_lake(&mut self.sim) {
                                Ok(_) => "Озеро: F8 — заморозка, F4 — огнемёт".into(),
                                Err(e) => e.to_string(),
                            };
                        }
                        KeyCode::KeyR if down => {
                            self.sim.hp = 100.0;
                            let y = self.sim.world.terrain.surface(43) as f32 - 20.0;
                            self.sim.teleport(43.0, y);
                        }
                        KeyCode::Digit1 if down => {
                            self.tool = Tool::Sand;
                            self.paint();
                        }
                        KeyCode::Digit2 if down => {
                            self.tool = Tool::Water;
                            self.paint();
                        }
                        KeyCode::Digit3 if down => {
                            self.tool = Tool::Crate;
                            self.paint();
                        }
                        KeyCode::Digit4 if down => {
                            self.tool = Tool::Rock;
                            self.paint();
                        }
                        KeyCode::Digit7 if down => {
                            self.tool = Tool::Boulder;
                            self.paint();
                        }
                        KeyCode::Digit8 if down => {
                            self.tool = Tool::Cliff;
                            self.paint();
                        }
                        KeyCode::Digit6 if down => {
                            self.tool = Tool::Lamp;
                            self.paint();
                        }
                        KeyCode::Digit5 if down => {
                            self.tool = Tool::Beam;
                            self.paint();
                        }
                        KeyCode::KeyH if down && !event.repeat => {
                            self.sim.free_camera = !self.sim.free_camera
                        }
                        KeyCode::KeyC if down => self.sim.free_camera = false,
                        KeyCode::KeyY if down && !event.repeat => {
                            self.sim.weather.enabled = !self.sim.weather.enabled
                        }
                        KeyCode::KeyN if down && !event.repeat => self.sim.night = !self.sim.night,
                        KeyCode::F10 if down && !event.repeat => self.content_reload.request(),
                        KeyCode::F11 if down && !event.repeat => {
                            if let Some(w) = &self.window {
                                w.set_fullscreen(if w.fullscreen().is_some() {
                                    None
                                } else {
                                    Some(Fullscreen::Borderless(None))
                                });
                            }
                        }
                        KeyCode::Escape if down && !event.repeat => {
                            if let Some(w) = &self.window {
                                if w.fullscreen().is_some() {
                                    w.set_fullscreen(None);
                                } else {
                                    self.request_map_action(MapAction::Close);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if macos_quit::take_request() {
            self.request_map_action(MapAction::Close);
        }
        self.poll_storage();
        if self.occluded
            && self.renderer.is_some()
            && !self.storage_blocks_input()
            && !self.editor.waiting
        {
            let now = Instant::now();
            let dt = now.duration_since(self.last).as_secs_f32().min(0.1);
            self.last = now;
            if let Err(error) = self.advance_fixed_ticks(dt) {
                self.error = Some(error.to_string());
                event_loop.exit();
                return;
            }
        }
        if self.map_request == Some(MapRequest::Exit) {
            event_loop.exit();
            return;
        }
        // A minimized window might not redraw while an asynchronous file operation finishes.
        event_loop.set_control_flow(if !self.occluded && matches!(self.storage, Storage::Idle) {
            ControlFlow::Wait
        } else {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16))
        });
        if !self.occluded
            && let Some(w) = &self.window
        {
            w.request_redraw();
        }
    }
}

fn grass_test() -> Result<()> {
    use strata_native::{physics::Physics, simulation::Player};
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 30..330 {
        s.world.set(x, 160, 12);
        s.world.set(x, 161, 1);
    }
    s.physics = Physics::new(370.0, 141.0);
    s.teleport(370.0, 141.0);
    s.camera = [0.0, 0.0];
    s.free_camera = true;
    s.wind = 0.0;
    s.weather.enabled = false;
    let before = capture::read_frame(&mut gpu, &mut s, [390.0, 140.0])?;
    let mut actor = Player {
        x: 80.0,
        y: 141.0,
        vx: 76.0,
        vy: 0.0,
        grounded: true,
    };
    for tick in 1..51 {
        actor.x += 76.0 / 60.0;
        s.grass.step(
            &s.world,
            &s.physics,
            Some(&actor),
            [0.0, 0.0],
            0.0,
            tick,
            1.0 / 60.0,
        );
    }
    let bent = capture::read_frame(&mut gpu, &mut s, [390.0, 140.0])?;
    let mut changed = 0;
    for y in 138..160 {
        for x in 70..160 {
            let i = (y * 2 * 800 + x * 2) * 3;
            if before[i..i + 3] != bent[i..i + 3] {
                changed += 1;
            }
        }
    }
    anyhow::ensure!(
        changed > 50,
        "passing actor did not visibly bend grass and flowers"
    );
    for tick in 51..411 {
        s.grass.step(
            &s.world,
            &s.physics,
            None,
            [0.0, 0.0],
            0.0,
            tick,
            1.0 / 60.0,
        );
    }
    let recovered = capture::read_frame(&mut gpu, &mut s, [390.0, 140.0])?;
    anyhow::ensure!(before == recovered, "grass did not recover its rest shape");
    capture::write_ppm("/tmp/strata-grass-rest.ppm", 800, 600, &before)?;
    capture::write_ppm("/tmp/strata-grass-bent.ppm", 800, 600, &bent)?;
    println!(
        "GPU GRASS PASS: tall stems · actor bends {} pixels · exact spring recovery",
        changed
    );
    Ok(())
}

fn branch_test() -> Result<()> {
    fallen_checks::run()?;
    use strata_native::{
        physics::Physics,
        vegetation::{Forest, Root, tree_raster},
    };
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    canopy_checks::run(&mut gpu)?;
    let mut sim = Simulation::new(137);
    sim.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            sim.world
                .chunks
                .insert((x, y), sim.world.terrain.generate(x, y));
        }
    }
    for x in 0..512 {
        sim.world.set(x, 270, 12);
        for y in 271..275 {
            sim.world.set(x, y, 1);
        }
        sim.world.set(x, 275, 2);
    }
    sim.physics = Physics::new(370.0, 250.0);
    sim.teleport(370.0, 250.0);
    sim.camera = [0.0, 0.0];
    sim.free_camera = true;
    sim.weather.enabled = false;
    sim.forest = Forest::new(137);
    sim.forest.sites.clear();
    for (x, seed) in [(90, 137), (250, 4)] {
        let r = tree_raster(x, 270, 190, seed);
        let local = [x as f32 - r.origin[0] as f32, 270.0 - r.origin[1] as f32];
        let id = sim.physics.make_tree(r, [x as f32, 270.0], false).unwrap();
        sim.forest.roots.push(Root {
            id,
            x: x as f32,
            y: 270.0,
            local,
            shake: 0.0,
            base_angle: 0.0,
            branch_angles: [0.0; 6],
            branch_velocity: [0.0; 6],
        });
    }
    let before = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    let id = sim.forest.roots[0].id;
    sim.forest.shake(id, 0.12);
    for tick in 0..25 {
        sim.forest.update(
            &sim.world,
            &mut sim.physics,
            [0.0, 0.0],
            tick,
            0.0,
            &mut Vec::new(),
        );
    }
    let after = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    let changed = before
        .as_chunks::<3>()
        .0
        .iter()
        .zip(after.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    anyhow::ensure!(
        changed > 100,
        "elastic branch uniforms did not change the rendered canopy"
    );
    capture::write_ppm("/tmp/strata-branches-rest.ppm", 800, 600, &before)?;
    capture::write_ppm("/tmp/strata-branches-spring.ppm", 800, 600, &after)?;
    sim.grains.push(strata_native::simulation::Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 1,
        x: 360.0,
        y: 50.0,
        vx: 0.0,
        vy: 0.0,
        mat: 14,
    });
    let leaf = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    let leaf_pixels = after
        .as_chunks::<3>()
        .0
        .iter()
        .zip(leaf.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    anyhow::ensure!(
        leaf_pixels == 16,
        "leaf must contain four crisp virtual pixels, got {} screen pixels",
        leaf_pixels
    );
    // Exercise the actual player/canopy contact path and the GPU inverse sampler.
    sim.grains.clear();
    for p in &mut sim.physics.props {
        p.flex = [0.0; 8];
    }
    let tree = &sim.physics.props[0];
    let r = tree.raster.as_ref().unwrap();
    let edge = r
        .cells
        .iter()
        .enumerate()
        .find(|(i, m)| **m == 14 && i % r.width + 1 < r.width && r.cells[i + 1] == 0)
        .unwrap()
        .0;
    let local = rapier2d::prelude::Vector::new(
        (edge % r.width) as f32 + 0.5 - r.width as f32 * 0.5,
        (edge / r.width) as f32 + 0.5 - r.height as f32 * 0.5,
    );
    let point = sim.physics.scene.bodies[tree.handle]
        .position()
        .transform_point(
            rapier2d::prelude::Vector::from(tree.bend([local.x, local.y]))
                / strata_native::physics::PX,
        )
        * strata_native::physics::PX;
    sim.player.x = point.x;
    sim.player.y = point.y - 9.5;
    sim.player.vx = 76.0;
    let canopy_rest = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    for tick in 1..23 {
        sim.forest
            .interact(&mut sim.physics, Some(&sim.player), [0.0, 0.0], tick);
    }
    let canopy_bent = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    let mut canopy_changes = 0;
    for (i, (a, b)) in canopy_rest
        .as_chunks::<3>()
        .0
        .iter()
        .zip(canopy_bent.as_chunks::<3>().0.iter())
        .enumerate()
    {
        if a != b {
            canopy_changes += 1;
            let q = [(i % 800) as f32 * 0.5, (i / 800) as f32 * 0.5];
            anyhow::ensure!(
                (q[0] - point.x).hypot(q[1] - point.y) < 44.0,
                "brushing must not deform the entire tree"
            );
        }
    }
    anyhow::ensure!(
        canopy_changes > 24,
        "player did not bend the rendered canopy"
    );
    capture::write_ppm("/tmp/strata-canopy-contact.ppm", 800, 600, &canopy_bent)?;
    for tick in 24..264 {
        sim.forest
            .interact(&mut sim.physics, None, [0.0, 0.0], tick);
    }
    let canopy_recovered = capture::read_frame(&mut gpu, &mut sim, [380.0, 200.0])?;
    anyhow::ensure!(
        canopy_rest == canopy_recovered,
        "canopy did not restore exact source texels"
    );
    println!(
        "GPU canopy PASS: {canopy_changes} locally bent pixels · exact recovery after contact"
    );
    println!("GPU leaf PASS: four-pixel leaf sprite · exact 2x pixel scaling");
    println!(
        "GPU branch PASS: {} changed pixels · lightning branch shapes · elastic inverse sampling",
        changed
    );
    Ok(())
}

fn smoke_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    for y in 7..12 {
        for x in 0..5 {
            sim.world
                .chunks
                .entry((x, y))
                .or_insert_with(|| sim.world.terrain.generate(x, y));
        }
    }
    for _ in 0..90 {
        sim.step(&Input::default(), [260.0, 1200.0], 1.0 / 60.0);
    }
    let render =
        |gpu: &mut Renderer, sim: &mut Simulation| capture::read_frame(gpu, sim, [260.0, 1200.0]);
    let day = render(&mut gpu, &mut sim)?;
    sim.night = true;
    let night = render(&mut gpu, &mut sim)?;
    anyhow::ensure!(day != night, "day/night produced identical images");
    anyhow::ensure!(
        day.iter().filter(|&&v| v > 25).count() > 100000,
        "empty or black frame"
    );
    for y in (0..600).step_by(2) {
        for x in (0..800).step_by(2) {
            let start = (y * 800 + x) * 3;
            let pixel = &day[start..start + 3];
            for offset in [3, 800 * 3, 800 * 3 + 3] {
                anyhow::ensure!(
                    pixel == &day[start + offset..start + offset + 3],
                    "presentation blurred a virtual pixel"
                );
            }
        }
    }
    let before = day.clone();
    sim.night = false;
    let sy = sim.world.terrain.surface(140);
    sim.blast(140.0, sy as f32 + 3.0, 19.0);
    let blast = render(&mut gpu, &mut sim)?;
    anyhow::ensure!(before != blast, "terrain edits did not reach GPU");
    let output = std::env::args()
        .skip_while(|a| a != "--smoke-test")
        .nth(1)
        .filter(|arg| !arg.starts_with("--"))
        .unwrap_or_else(|| "/tmp/strata-native.ppm".into());
    capture::write_ppm(&output, 800, 600, &day)?;
    println!(
        "GPU smoke PASS: {} · day/night · dirty chunk upload · instanced debris · {}",
        gpu.adapter_name, output
    );
    Ok(())
}
fn save_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.world.chunks.clear();
    for y in 0..3 {
        for x in 0..4 {
            sim.world
                .chunks
                .insert((x, y), sim.world.terrain.generate(x, y));
        }
    }
    sim.teleport(30.0, 80.0);
    sim.camera = [0.0, 0.0];
    sim.free_camera = true;
    sim.weather.enabled = false;
    for y in 60..160 {
        for x in [60, 140] {
            sim.world.set(x, y, 2);
        }
    }
    for x in 60..=140 {
        sim.world.set(x, 160, 2);
    }
    for y in 95..160 {
        for x in 61..100 {
            let (k, i) = strata_native::world::World::location(x, y);
            let c = sim.world.chunks.get_mut(&k).unwrap();
            c.water[i] = 1.0;
            c.modified = true;
        }
    }
    for tick in 1..=30 {
        sim.tick = tick;
        gpu.prepare_with_environment(&mut sim, [120.0, 140.0], tick as f32 / 60.0)?;
        let mut e = gpu.device.create_command_encoder(&Default::default());
        gpu.environment.water.encode(&mut e);
        gpu.environment.gas.encode(&mut e);
        gpu.submit(e.finish());
    }
    gpu.environment
        .water
        .begin_checkpoint(&gpu.device, &gpu.queue);
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(20)),
    })?;
    gpu.environment.water.collect(&gpu.device, &mut sim.world)?;
    anyhow::ensure!(
        gpu.environment.water.checkpoint_ready(),
        "asynchronous save checkpoint pending"
    );
    let volume = |s: &Simulation| {
        s.world
            .chunks
            .values()
            .flat_map(|c| c.water.iter())
            .map(|v| (*v * 4096.0).round() as u64)
            .sum::<u64>()
    };
    let before = volume(&sim);
    anyhow::ensure!(
        before == 39 * 65 * 4096,
        "unexpected water loss before saving"
    );
    let path = std::env::temp_dir().join("strata-gpu-save.strata");
    strata_native::save::Snapshot::capture(&sim)?.write(&path)?;
    let mut restored = strata_native::save::Snapshot::read(&path)?.restore()?;
    anyhow::ensure!(volume(&restored) == before, "saved GPU water changed");
    gpu.reset_world(restored.tick);
    restored.camera = [0.0, 0.0];
    restored.tick += 1;
    gpu.prepare_with_environment(&mut restored, [120.0, 140.0], 1.0)?;
    let mut e = gpu.device.create_command_encoder(&Default::default());
    gpu.environment.water.encode(&mut e);
    gpu.environment.gas.encode(&mut e);
    gpu.submit(e.finish());
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut restored.world)?;
    anyhow::ensure!(volume(&restored) == before, "reloaded GPU water changed");
    std::fs::remove_file(path)?;
    println!(
        "GPU SAVE PASS: asynchronous water checkpoint, disk round trip, renderer reset, exact volume {before}"
    );
    Ok(())
}
fn house_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    let centre = strata_native::terrain::WIDTH / 2;
    let ground = sim.world.terrain.surface(centre);
    sim.teleport((centre - 60) as f32, ground as f32 - 24.0);
    sim.camera = [centre as f32 - 200.0, ground as f32 - 190.0];
    sim.free_camera = true;
    sim.weather.enabled = false;
    for y in (ground - 220).div_euclid(128)..=(ground + 150).div_euclid(128) {
        for x in (centre - 320).div_euclid(128)..=(centre + 320).div_euclid(128) {
            sim.world
                .chunks
                .entry((x, y))
                .or_insert_with(|| sim.world.terrain.generate(x, y));
        }
    }
    sim.buildings
        .step(&mut sim.world, &mut sim.physics, &sim.player, sim.camera, 0);
    anyhow::ensure!(
        sim.buildings.houses.len() == 1,
        "central house not generated"
    );
    let h = &sim.buildings.houses[0];
    let [x, y] = [h.x as f32, h.y as f32];
    let floor = (h.y + h.plan.floor as i32) as f32;
    let outside = capture::read_frame(&mut gpu, &mut sim, [x + 30.0, y + 30.0])?;
    capture::write_ppm("/tmp/strata-house-outside.ppm", 800, 600, &outside)?;
    sim.teleport(x + 30.0, floor - 19.0);
    sim.buildings
        .step(&mut sim.world, &mut sim.physics, &sim.player, sim.camera, 1);
    let inside = capture::read_frame(&mut gpu, &mut sim, [x + 30.0, y + 30.0])?;
    anyhow::ensure!(
        outside != inside && sim.buildings.houses[0].entered,
        "facade did not hide on entry"
    );
    capture::write_ppm("/tmp/strata-house-inside.ppm", 800, 600, &inside)?;
    sim.blast(x + 5.0, y + 34.0, 17.0);
    for _ in 0..30 {
        sim.step(&Input::default(), [x + 5.0, y + 34.0], 1.0 / 60.0);
    }
    let ruined = capture::read_frame(&mut gpu, &mut sim, [x + 5.0, y + 34.0])?;
    capture::write_ppm("/tmp/strata-house-ruined.ppm", 800, 600, &ruined)?;
    anyhow::ensure!(
        ruined != outside && sim.buildings.houses[0].ruined,
        "house did not break"
    );
    println!(
        "GPU HOUSE PASS: generated central house, facade, occupancy, rectangular debris and material textures"
    );
    Ok(())
}
fn water_light_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.world.chunks.clear();
    sim.camera = [0.0, 1100.0];
    sim.free_camera = true;
    sim.night = true;
    sim.weather.enabled = false;
    sim.physics = strata_native::physics::Physics::new(370.0, 1290.0);
    sim.teleport(370.0, 1290.0);
    for cy in 8..12 {
        for cx in 0..4 {
            sim.world
                .chunks
                .insert((cx, cy), sim.world.terrain.generate(cx, cy));
        }
    }
    for y in 1080..1500 {
        for x in 0..512 {
            sim.world.set(x, y, 0);
        }
    }
    for y in 1280..1300 {
        for x in 0..512 {
            sim.world.set(x, y, 2);
        }
    }
    for y in 1250..1280 {
        for x in 70..180 {
            let (k, i) = strata_native::world::World::location(x, y);
            let c = sim.world.chunks.get_mut(&k).unwrap();
            c.water[i] = 1.0;
            c.dirty = true;
        }
    }
    let aim = [390.0, 1290.0];
    let unlit = capture::read_frame_at(&mut gpu, &mut sim, aim, 0.0)?;
    sim.scenery.add_lamp(&mut sim.physics, 120, 1228);
    let first = capture::read_frame_at(&mut gpu, &mut sim, aim, 0.0)?;
    let second = capture::read_frame_at(&mut gpu, &mut sim, aim, 1.5)?;
    let mut changed = 0;
    let mut dark = 0_u64;
    let mut bright = 0_u64;
    for y in 148..154 {
        for x in 100..140 {
            let i = (y * 2 * 800 + x * 2) * 3;
            dark += unlit[i..i + 3].iter().map(|v| *v as u64).sum::<u64>();
            bright += first[i..i + 3].iter().map(|v| *v as u64).sum::<u64>();
            if first[i..i + 3] != second[i..i + 3] {
                changed += 1;
            }
        }
    }
    anyhow::ensure!(bright > dark * 2, "point light did not reflect on water");
    anyhow::ensure!(changed > 5, "water highlights did not ripple over time");
    capture::write_ppm("/tmp/strata-water-reflection.ppm", 800, 600, &first)?;
    println!(
        "GPU WATER LIGHT PASS: illuminated surface · moving specular ripples · {} changed pixels",
        changed
    );
    Ok(())
}

fn atmosphere_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut sim = Simulation::new(137);
    sim.world.chunks.clear();
    for cy in 8..12 {
        for cx in 0..4 {
            sim.world
                .chunks
                .insert((cx, cy), sim.world.terrain.generate(cx, cy));
        }
    }
    for y in 1080..1500 {
        for x in 0..512 {
            sim.world.set(x, y, 0);
            let (key, i) = strata_native::world::World::location(x, y);
            sim.world.chunks.get_mut(&key).unwrap().background[i] = 2;
        }
    }
    for y in 1216..1236 {
        for x in 0..512 {
            sim.world.set(x, y, 2);
        }
    }
    for y in 1350..1370 {
        for x in 0..512 {
            sim.world.set(x, y, 2);
        }
    }
    sim.physics = strata_native::physics::Physics::new(370.0, 1320.0);
    sim.teleport(370.0, 1320.0);
    sim.camera = [0.0, 1100.0];
    sim.free_camera = true;
    sim.weather.enabled = false;
    let aim = [390.0, 1320.0];
    let closed = capture::read_frame(&mut gpu, &mut sim, aim)?;
    for y in 1216..1236 {
        for x in 170..210 {
            sim.world.set(x, y, 0);
        }
    }
    let opened = capture::read_frame(&mut gpu, &mut sim, aim)?;
    let energy = |image: &[u8]| -> u64 {
        let mut total = 0;
        for y in 165..185 {
            for x in 200..220 {
                let i = ((y * 2) * 800 + x * 2) * 3;
                total += image[i..i + 3].iter().map(|n| *n as u64).sum::<u64>();
            }
        }
        total
    };
    anyhow::ensure!(
        energy(&opened) > energy(&closed) * 2,
        "opening a roof did not admit daylight"
    );
    sim.night = true;
    let night = capture::read_frame(&mut gpu, &mut sim, aim)?;
    anyhow::ensure!(
        energy(&night) < energy(&opened) / 2,
        "moonlight is as bright as daylight"
    );
    sim.night = false;
    for y in 1216..1236 {
        for x in 170..210 {
            sim.world.set(x, y, 2);
        }
    }
    let sealed = capture::read_frame(&mut gpu, &mut sim, aim)?;
    anyhow::ensure!(
        energy(&sealed) == energy(&closed),
        "roof edit did not invalidate cached skylight"
    );
    capture::write_ppm("/tmp/strata-atmosphere-day.ppm", 800, 600, &opened)?;
    capture::write_ppm("/tmp/strata-atmosphere-night.ppm", 800, 600, &night)?;
    println!(
        "GPU ATMOSPHERE PASS: roof blocks light · opening admits rays · dim moonlight · edits invalidate cache"
    );
    Ok(())
}

fn light_test() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = strata_native::physics::Physics::new(30.0, 100.0);
    s.teleport(30.0, 100.0);
    s.camera = [0.0, 0.0];
    s.night = true;
    for y in 0..3 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    for y in 160..180 {
        for x in 0..400 {
            s.world.set(x, y, 2);
        }
    }
    let before = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    let id = s.scenery.add_lamp(&mut s.physics, 100, 145).unwrap();
    let lit = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    let energy = |image: &[u8], x: usize| {
        let mut sum = 0u32;
        for yy in 160..165 {
            for xx in x - 3..=x + 3 {
                let i = (yy * 2 * 800 + xx * 2) * 3;
                sum += image[i..i + 3].iter().map(|v| *v as u32).sum::<u32>();
            }
        }
        sum
    };
    anyhow::ensure!(
        energy(&lit, 100) > energy(&before, 100) * 2,
        "lamp did not light rock"
    );
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_translation(
        rapier2d::prelude::Vector::new(240.0 / 16.0, 145.0 / 16.0),
        true,
    );
    let moved = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    anyhow::ensure!(
        energy(&moved, 240) > energy(&moved, 100) * 2,
        "lamp did not follow physical body"
    );
    let source = s.scenery.light_data(&s.physics, s.camera)[0];
    s.water_pours
        .push([source[0] as i32, source[1] as i32, 3, 4096]);
    let wet = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    anyhow::ensure!(
        energy(&wet, 240) < energy(&moved, 240) / 2,
        "submerged lamp stayed lit"
    );
    s.effects.muzzle([110.0, 145.0]);
    let flash = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    anyhow::ensure!(
        energy(&flash, 110) > energy(&wet, 110) * 2,
        "muzzle flash did not light nearby rock"
    );
    s.effects.step(0.2);
    let faded = capture::read_frame(&mut gpu, &mut s, [350.0, 20.0])?;
    anyhow::ensure!(
        energy(&faded, 110) == energy(&wet, 110),
        "expired muzzle flash left residual light"
    );
    capture::write_ppm("/tmp/strata-flash.ppm", 800, 600, &flash)?;
    capture::write_ppm("/tmp/strata-lamps.ppm", 800, 600, &lit)?;
    println!(
        "GPU LIGHT PASS: point light reaches rock, follows body, water extinguishes source · muzzle illuminates rock and fades fully"
    );
    Ok(())
}
mod ember_checks;
mod object_checks;
fn main() -> Result<()> {
    let game_dir = strata_native::game_data::discover()?;
    let config_dir = strata_native::catalog::discover_for_project(game_dir.as_deref())?;
    anyhow::ensure!(
        !editor_application() || game_dir.is_some(),
        "editor requires an external game project; pass --project <directory containing game.json>"
    );
    strata_native::game_data::initialize(game_dir.as_deref(), config_dir.as_deref())?;
    strata_native::catalog::initialize(None)?;
    if std::env::args().any(|a| a == "--config-check" || a == "--game-check") {
        let catalog = strata_native::catalog::get();
        let game = strata_native::game_data::initial();
        println!(
            "HOST: {}",
            if editor_application() {
                "editor"
            } else {
                "game"
            }
        );
        println!(
            "PROJECT: {}",
            game.root
                .as_deref()
                .map_or_else(|| "embedded defaults".into(), |p| p.display().to_string())
        );
        println!(
            "GAME PASS: {} · {} · {} sprite atlases",
            game.manifest.id,
            game.manifest.name,
            game.actors.len()
        );
        println!(
            "CATALOG PASS: {} materials, {} object presets; {}",
            catalog.materials.len(),
            catalog.presets.len(),
            config_dir
                .as_deref()
                .or(game_dir.as_deref())
                .map_or_else(|| "embedded defaults".into(), |p| p.display().to_string())
        );
        println!("stone density: {:.3}", catalog.material(2).density);
        return Ok(());
    }
    if std::env::args().any(|a| a == "--appearance-check") {
        return appearance_checks::run();
    }
    if std::env::args().any(|a| a == "--content-test") {
        return content_checks::run();
    }
    if std::env::args().any(|a| a == "--catalog-bench") {
        return frame_bench::catalog_bench();
    }
    if std::env::args().any(|a| a == "--snow-load-bench") {
        return snow_load_checks::run();
    }
    if std::env::args().any(|a| a == "--field-bench") {
        return field_bench::run();
    }
    if std::env::args().any(|a| a == "--frame-bench") {
        return frame_bench::run();
    }
    if std::env::args().any(|a| a == "--ember-test") {
        return ember_checks::run();
    }
    if std::env::args()
        .any(|a| a == "--object-test" || a == "--perf-test" || a == "--rock-perf-test")
    {
        return object_checks::run();
    }
    let mut args = std::env::args_os();
    if std::env::args().any(|a| a == "--editor-light-test") {
        return editor_light_checks::run();
    }
    if let Some(i) = std::env::args().position(|a| a == "--generate-island") {
        let path = std::env::args()
            .nth(i + 1)
            .ok_or_else(|| anyhow::anyhow!("--generate-island requires a new map path"))?;
        return island_checks::run(Some(std::path::Path::new(&path)));
    }
    if std::env::args().any(|a| a == "--existing-material-test") {
        return library_material_checks::existing();
    }
    if std::env::args().any(|a| a == "--hot-material-test") {
        return library_material_checks::hot();
    }
    if std::env::args().any(|a| a == "--library-material-test") {
        return library_material_checks::run();
    }
    if std::env::args().any(|a| a == "--island-scenes") {
        return island_checks::scenes();
    }
    if std::env::args().any(|a| a == "--island-test") {
        return island_checks::run(None);
    }
    if std::env::args().any(|a| a == "--studio-test") {
        return studio_checks::run();
    }
    if args.any(|arg| arg == "--editor-test") {
        let legacy = args
            .next()
            .filter(|arg| !arg.to_string_lossy().starts_with("--"));
        return editor_checks::run(legacy.as_deref().map(std::path::Path::new));
    }
    if std::env::args().any(|a| a == "--rock-test") {
        return outcrop_checks::run();
    }
    if std::env::args().any(|a| a == "--cloud-test") {
        return cloud_checks::run();
    }
    if std::env::args().any(|a| a == "--far-test") {
        return far_checks::run();
    }
    if std::env::args().any(|a| a == "--layer-test") {
        return layer_checks::run();
    }
    if std::env::args().any(|a| a == "--audit-test") {
        return audit_checks::run();
    }
    if std::env::args().any(|a| a == "--state-bench") {
        return audit_checks::state_bench();
    }
    if std::env::args().any(|a| a == "--audit-bench") {
        return audit_checks::bench();
    }
    if std::env::args().any(|a| a == "--actor-test") {
        return actor_checks::run();
    }
    if std::env::args().any(|a| a == "--cave-relief-test") {
        return cave_relief_checks::run();
    }
    if std::env::args().any(|a| a == "--cave-relief-bench") {
        return cave_relief_checks::bench();
    }
    if std::env::args().any(|a| a == "--stone-structure-bench") {
        return stone_structure_checks::bench();
    }
    if std::env::args().any(|a| a == "--stone-structure-test") {
        return stone_structure_checks::run();
    }
    if std::env::args().any(|a| a == "--surface-test") {
        return surface_checks::run();
    }
    if std::env::args().any(|a| a == "--grass-test") {
        return grass_test();
    }
    if std::env::args().any(|a| a == "--settling-test") {
        let path = std::env::args()
            .skip_while(|a| a != "--settling-test")
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("--settling-test requires a fixture snapshot path"))?;
        return fallen_checks::settling(std::path::Path::new(&path));
    }
    if std::env::args().any(|a| a == "--snow-test") {
        return snow_checks::run();
    }
    if std::env::args().any(|a| a == "--wildlife-test") {
        return kikimora_checks::run_wildlife();
    }
    if std::env::args().any(|a| a == "--poludnitsa-test") {
        return kikimora_checks::run_poludnitsa();
    }
    if std::env::args().any(|a| a == "--fox-test") {
        return kikimora_checks::run_fox();
    }
    if std::env::args().any(|a| a == "--leshy-test") {
        return kikimora_checks::run_leshy();
    }
    if std::env::args().any(|a| a == "--kikimora-test") {
        return kikimora_checks::run();
    }
    if std::env::args().any(|a| a == "--insect-fire-test") {
        return insect_checks::combustion();
    }
    if std::env::args().any(|a| a == "--insect-force-bench") {
        return insect_force_checks::bench();
    }
    if std::env::args().any(|a| a == "--insect-test") {
        return insect_checks::run();
    }
    if std::env::args().any(|a| a == "--water-refraction-test") {
        return water_refraction_checks::run();
    }
    if std::env::args().any(|a| a == "--water-light-test") {
        return water_light_test();
    }
    if std::env::args().any(|a| a == "--atmosphere-test") {
        return atmosphere_test();
    }
    if std::env::args().any(|a| a == "--float-rest-test") {
        return water_contact_checks::floating_rest();
    }
    if std::env::args().any(|a| a == "--rain-light-test") {
        return water_contact_checks::rain_lighting();
    }
    if std::env::args().any(|a| a == "--weather-force-bench") {
        return weather_force_checks::bench();
    }
    if std::env::args().any(|a| a == "--rain-water-test") {
        return water_contact_checks::rain();
    }
    if std::env::args().any(|a| a == "--lava-bubble-test") {
        return water_contact_checks::lava_glow();
    }
    if std::env::args().any(|a| a == "--bubble-test") {
        return bubble_checks::run();
    }
    if std::env::args().any(|a| a == "--reactive-test") {
        return reactive_checks::run();
    }
    if std::env::args().any(|a| a == "--reactive-flow-test") {
        return reactive_checks::flow_test();
    }
    if std::env::args().any(|a| a == "--reactive-flow-bench") {
        return reactive_checks::flow_bench();
    }
    if std::env::args().any(|a| a == "--spark-test") {
        return spark_checks::run();
    }
    if std::env::args().any(|a| a == "--chain-rest-test") {
        return chain_checks::rest();
    }
    if std::env::args().any(|a| a == "--chain-force-test") {
        return chain_checks::run();
    }
    if std::env::args().any(|a| a == "--chain-force-bench") {
        return chain_checks::bench();
    }
    if std::env::args().any(|a| a == "--skeleton-field-test") {
        return flora_checks::local_field();
    }
    if std::env::args().any(|a| a == "--skeleton-field-bench") {
        return field_bench::skeletons();
    }
    if std::env::args().any(|a| a == "--skeleton-flow-test") {
        return flora_checks::local_flow();
    }
    if std::env::args().any(|a| a == "--gpu-field-bench") {
        return gpu_field_checks::bench();
    }
    if std::env::args().any(|a| a == "--algae-test") {
        return algae_checks::run();
    }
    if std::env::args().any(|a| a == "--landscape-test") {
        return landscape_checks::run();
    }
    if std::env::args().any(|a| a == "--lakes-test") {
        return lake_checks::run();
    }
    if std::env::args().any(|a| a == "--lake-generation-bench") {
        return lake_checks::bench();
    }
    if std::env::args().any(|a| a == "--gas-field-test") {
        return gpu_field_checks::run();
    }
    if std::env::args().any(|a| a == "--gas-flow-test") {
        return gpu_flow_checks::run();
    }
    if std::env::args().any(|a| a == "--motion-test") {
        return motion_checks::run();
    }
    if std::env::args().any(|a| a == "--glow-test") {
        return glow_checks::run();
    }
    if std::env::args().any(|a| a == "--player-light-test") {
        return player_light_checks::run();
    }
    if std::env::args().any(|a| a == "--light-pass-test") {
        return light_pass_checks::run();
    }
    if std::env::args().any(|a| a == "--light-test") {
        return light_test();
    }
    if std::env::args().any(|a| a == "--house-test") {
        return house_test();
    }
    if std::env::args().any(|a| a == "--save-test") {
        return save_test();
    }
    if std::env::args().any(|a| a == "--fire-test") {
        return gas_checks::run();
    }
    if std::env::args().any(|a| a == "--fracture-test") {
        return fracture_checks::run();
    }
    if std::env::args().any(|a| a == "--physics-test") {
        return body_checks::run();
    }
    if let Some(path) = std::env::args()
        .skip_while(|a| a != "--water-equilibrium-snapshot")
        .nth(1)
    {
        return water_equilibrium_checks::snapshot(std::path::Path::new(&path));
    }
    if std::env::args().any(|a| a == "--water-equilibrium-test") {
        return water_equilibrium_checks::run();
    }
    if std::env::args().any(|a| a == "--gpu-grains-test") {
        return gpu_grains_checks::run();
    }
    if std::env::args().any(|a| a == "--gpu-boundary-test") {
        let mut g = pollster::block_on(renderer::Renderer::new(None))?;
        return gpu_boundary_checks::run(&mut g);
    }
    if std::env::args().any(|a| a == "--gpu-boundary-bench") {
        return gpu_boundary_checks::benchmark();
    }
    if std::env::args().any(|a| a == "--gpu-grain-contact-bench") {
        return gpu_exclusion_checks::benchmark();
    }
    if std::env::args().any(|a| a == "--gpu-physics-test") {
        return gpu_physics_checks::run(None);
    }
    if std::env::args().any(|a| a == "--gpu-physics-report") {
        let path = std::env::args()
            .skip_while(|a| a != "--gpu-physics-report")
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("--gpu-physics-report requires an HTML path"))?;
        return gpu_physics_checks::run(Some(std::path::Path::new(&path)));
    }
    if std::env::args().any(|a| a == "--material-model-test") {
        return material_model_checks::run();
    }
    if std::env::args().any(|a| a == "--thermal-world-test") {
        return thermal_world_checks::run(None);
    }
    if std::env::args().any(|a| a == "--thermal-gameplay-test") {
        return thermal_gameplay_checks::run();
    }
    if std::env::args().any(|a| a == "--ice-bodies-test") {
        return ice_body_checks::run();
    }
    if std::env::args().any(|a| a == "--thermal-world-report") {
        let path = std::env::args()
            .skip_while(|a| a != "--thermal-world-report")
            .nth(1)
            .ok_or_else(|| {
                anyhow::anyhow!("--thermal-world-report requires an HTML output path")
            })?;
        return thermal_world_checks::run(Some(std::path::Path::new(&path)));
    }
    if std::env::args().any(|a| a == "--wave-test") {
        return wave_checks::run();
    }
    if std::env::args().any(|a| a == "--water-wave-reads-test") {
        water_column_checks::wave_reads()?;
        return water_snapshot_checks::wave_reads();
    }
    if std::env::args().any(|a| a == "--water-wave-reads-bench") {
        return water_column_checks::wave_reads_bench();
    }
    if std::env::args().any(|a| a == "--water-snapshot-test") {
        return water_snapshot_checks::run();
    }
    if std::env::args().any(|a| a == "--water-snapshot-bench") {
        return water_snapshot_checks::bench();
    }
    if std::env::args().any(|a| a == "--water-surface-search-test") {
        return water_column_checks::search();
    }
    if std::env::args().any(|a| a == "--water-surface-search-bench") {
        return water_column_checks::search_bench();
    }
    if std::env::args().any(|a| a == "--water-column-test") {
        return water_column_checks::run();
    }
    if std::env::args().any(|a| a == "--water-column-bench") {
        return water_column_checks::bench();
    }
    if std::env::args().any(|a| a == "--water-region-bench") {
        return water_region_checks::bench();
    }
    if std::env::args().any(|a| a == "--water-region-test") {
        return water_region_checks::run();
    }
    if std::env::args().any(|a| a == "--water-idle-test") {
        return water_pass_checks::empty();
    }
    if std::env::args().any(|a| a == "--water-pass-test") {
        return water_pass_checks::run();
    }
    if std::env::args().any(|a| a == "--water-edge-test") {
        return water_edge_checks::run();
    }
    if std::env::args().any(|a| a == "--snow-water-test") {
        return water_contact_checks::snow_navigation();
    }
    if std::env::args().any(|a| a == "--leaf-water-test") {
        return leaf_water_checks::run();
    }
    if std::env::args().any(|a| a == "--water-test") {
        return water_checks::run();
    }
    if std::env::args().any(|a| a == "--water-flow-test") {
        return water_flow_checks::run();
    }
    if std::env::args().any(|a| a == "--water-field-test") {
        return water_flow_checks::fields();
    }
    if std::env::args().any(|a| a == "--water-field-bench") {
        return water_flow_checks::field_bench();
    }
    if std::env::args().any(|a| a == "--current-test") {
        return current_checks::run();
    }
    if std::env::args().any(|a| a == "--actor-current-test") {
        return current_checks::actors();
    }
    if std::env::args().any(|a| a == "--terrain-speck-test") {
        return terrain_speck_checks::run();
    }
    if std::env::args().any(|a| a == "--flora-test") {
        return flora_checks::run();
    }
    if std::env::args().any(|a| a == "--branch-test") {
        return branch_test();
    }
    if std::env::args().any(|a| a == "--smoke-test") {
        return smoke_test();
    }
    let mut app = App::new();
    let legacy = strata_native::save::default_path();
    app.open_project(
        strata_native::game_data::initial().root.clone(),
        Some(&legacy),
    )?;
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.error {
        anyhow::bail!(e)
    }
    Ok(())
}
