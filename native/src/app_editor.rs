use crate::{
    App,
    app_storage::{DraftChoice, MapRequest},
    editor_ui::{self, Action, Layout},
};
use std::time::Instant;
use strata_native::{
    editor::MapTool,
    terrain::{HEIGHT, WIDTH},
    weapons::Weapon,
};
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta},
    keyboard::KeyCode,
};
impl App {
    pub(super) fn layout(&self) -> Layout {
        if self.editor.enabled
            && let Some(layout) = self.studio.as_ref().and_then(|s| s.layout.clone())
        {
            return layout;
        }
        let r = self.renderer.as_ref().unwrap();
        Layout::new(
            [r.config.width, r.config.height],
            self.window
                .as_ref()
                .map_or(1.0, |w| w.scale_factor() as f32),
            self.editor.enabled,
        )
    }
    pub(super) fn mouse_logical(&self) -> [f32; 2] {
        let dpi = self.layout().dpi;
        [self.cursor.x as f32 / dpi, self.cursor.y as f32 / dpi]
    }
    pub(super) fn upload_water_edits(&mut self) {
        if !self.editor.water_edits.is_empty() {
            let r = self.renderer.as_mut().unwrap();
            r.environment
                .water
                .editor_upload(&r.queue, &self.sim.world, &self.editor.water_edits);
            self.editor.water_edits.clear();
        }
    }
    pub(super) fn water_wait(&mut self) {
        self.editor.waiting = true;
        self.upload_water_edits();
        let r = self.renderer.as_mut().unwrap();
        r.environment
            .begin_checkpoint(&r.device, &r.queue, &mut self.sim);
    }
    fn commit_seed(&mut self) {
        if let Some(text) = self.seed_input.take()
            && let Ok(seed) = text.parse::<u32>()
        {
            self.editor.spec.seed = seed;
            self.preview_pending = true;
            self.editor.object_dirty = true;
        }
    }
    pub(super) fn toggle_editor(&mut self) {
        if crate::editor_application() && self.editor.enabled {
            self.status = "Отдельный редактор: используйте Тест / Стоп для проверки карты".into();
            return;
        }
        self.editor.end(&mut self.sim);
        self.commit_seed();
        self.input = Default::default();
        self.right_down = false;
        self.ui_drag = None;
        self.pan = None;
        if self.editor.enabled {
            if !self.stop_test() {
                return;
            }
            self.pending_test = false;
            self.editor.enabled = false;
            self.sim.free_camera = self.editor_saved_free;
        } else {
            self.editor.clear_history();
            self.editor_saved_free = self.sim.free_camera;
            self.sim.free_camera = true;
            self.editor.enabled = true;
            self.editor.paused = true;
            self.water_wait();
            if self.window.is_some() {
                self.enable_studio();
            }
        }
        self.accumulator = 0.0;
    }
    pub(super) fn ui_action(&mut self, action: Action, point: Option<[f32; 2]>) {
        if let Action::Draft(choice) = action {
            self.confirm_map_action(choice);
            return;
        }
        if self.storage_blocks_input() {
            return;
        }
        if matches!(action, Action::Delete | Action::Duplicate)
            && self.studio.as_ref().is_some_and(|s| s.members.len() > 1)
        {
            self.status = "Для этой операции выберите один объект".into();
            return;
        }
        if action == Action::Run
            && self
                .studio
                .as_ref()
                .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            self.finish_studio_pointer(false);
        }
        if action != Action::Seed {
            self.commit_seed();
        }
        if self.editor.enabled
            && !self.editor.paused
            && matches!(
                action,
                Action::Apply
                    | Action::Delete
                    | Action::Duplicate
                    | Action::Undo
                    | Action::Redo
                    | Action::Save
                    | Action::SaveAs
            )
        {
            self.status = "Остановите тест, чтобы редактировать карту".into();
            return;
        }
        match action {
            Action::Toggle => self.toggle_editor(),
            Action::Run => {
                self.editor.end(&mut self.sim);
                if self.editor.paused {
                    self.pending_test = true;
                    self.water_wait();
                } else {
                    self.stop_test();
                }
                self.input = Default::default();
                self.accumulator = 0.0;
            }
            Action::Save if self.editor.enabled => {
                self.start_save(self.save_destination());
            }
            Action::Save | Action::SaveAs => {
                self.save_as();
            }
            Action::OpenFile => self.open_file(),
            Action::Undo if self.editor.paused => {
                self.editor.undo(&mut self.sim);
                self.sync_inspector();
            }
            Action::Redo if self.editor.paused => {
                self.editor.redo(&mut self.sim);
                self.sync_inspector();
            }
            Action::Tool(tool) => {
                self.editor.end(&mut self.sim);
                self.editor.tool = tool;
                if tool != MapTool::Place {
                    self.editor.tab = if tool == MapTool::Select { 1 } else { 0 };
                }
            }
            Action::Tab(tab) => {
                self.editor.tab = tab;
                if tab == 0 {
                    self.editor.tool = MapTool::Brush;
                } else if tab == 1 {
                    self.editor.tool = MapTool::Place;
                } else {
                    self.editor.tool = MapTool::Select;
                }
            }
            Action::Material(mat) => {
                self.editor.end(&mut self.sim);
                self.editor.material = mat;
                if mat == 255
                    || strata_native::catalog::get().material_profile(mat).phase
                        == strata_native::engine::material::Phase::Liquid
                {
                    self.editor.background = false;
                }
                if matches!(
                    self.editor.tool,
                    MapTool::Select
                        | MapTool::Place
                        | MapTool::Sample
                        | MapTool::Environment
                        | MapTool::Noise
                ) {
                    self.editor.tool = MapTool::Brush;
                }
            }
            Action::BrushShape(shape) => {
                self.editor.end(&mut self.sim);
                self.editor.shape = shape;
                if shape == strata_native::editor::BrushShape::Noise {
                    self.editor.tool = MapTool::Brush;
                }
            }
            Action::Background(back) => self.editor.background = back,
            Action::Grid => self.editor.grid = !self.editor.grid,
            Action::Snap => self.editor.snap = !self.editor.snap,
            Action::Preset(index) => {
                if let Some(preset) = strata_native::catalog::get().presets.get(index as usize) {
                    self.editor.selected = None;
                    self.editor.choose_preset(preset);
                }
            }
            Action::LibraryPage(direction) => {
                let last = (strata_native::catalog::get().presets.len() - 1) / 8;
                self.editor.library_page = self
                    .editor
                    .library_page
                    .saturating_add_signed(direction as isize)
                    .min(last);
            }
            Action::Radius | Action::Width | Action::Height => {
                if let Some(point) = point
                    && let Some(hit) = self
                        .ui_frame
                        .as_ref()
                        .and_then(|f| f.hits.iter().find(|h| h.action == action))
                {
                    let t = ((point[0] - hit.rect.x) / hit.rect.w).clamp(0.0, 1.0);
                    if action == Action::Radius {
                        self.editor.radius = (1.0 + t * 47.0).round() as u32;
                    } else {
                        let [min, max] = if action == Action::Width {
                            self.editor.spec.width_range()
                        } else {
                            self.editor.spec.height_range()
                        };
                        let value = (min + t * (max - min)).round() as u32;
                        if action == Action::Width {
                            self.editor.spec.width = value;
                        } else {
                            self.editor.spec.height = value;
                        }
                        self.preview_pending = true;
                        self.editor.object_dirty = true;
                    }
                }
            }
            Action::GlowPanel => self.editor.glow_panel = !self.editor.glow_panel,
            Action::ApplyGlow => self.editor.apply_glow(&mut self.sim),
            Action::GlowIntensity | Action::GlowRadius | Action::GlowColor(_) => {
                if let Some(point) = point
                    && let Some(hit) = self
                        .ui_frame
                        .as_ref()
                        .and_then(|f| f.hits.iter().find(|h| h.action == action))
                {
                    let t = ((point[0] - hit.rect.x) / hit.rect.w).clamp(0.0, 1.0);
                    match action {
                        Action::GlowIntensity => self.editor.spec.glow.intensity = t * 8.0,
                        Action::GlowRadius => self.editor.spec.glow.radius = 1.0 + t * 15.0,
                        Action::GlowColor(i) => {
                            self.editor.spec.glow.color[i as usize] = (t * 255.0).round() as u8
                        }
                        _ => {}
                    }
                    self.editor.glow_dirty = true;
                }
            }
            Action::Seed => self.seed_input = Some(self.editor.spec.seed.to_string()),
            Action::SeedPrev => {
                self.editor.spec.seed = self.editor.spec.seed.wrapping_sub(1);
                self.preview_pending = true;
            }
            Action::SeedNext => {
                self.editor.spec.seed = self.editor.spec.seed.wrapping_add(1);
                self.preview_pending = true;
            }
            Action::Shuffle => {
                self.editor.spec.seed = self
                    .editor
                    .spec
                    .seed
                    .wrapping_mul(1664525)
                    .wrapping_add(1013904223);
                self.preview_pending = true;
            }
            Action::Plane(plane) => {
                self.editor.spec.plane = plane;
                self.editor.object_dirty = true;
            }
            Action::Shape(shape) => {
                self.editor.spec.shape = shape;
                self.preview_pending = true;
            }
            Action::Physics => {
                self.editor.spec.physics_enabled = !self.editor.spec.physics_enabled;
                self.editor.object_dirty = true;
            }
            Action::Destructible => {
                self.editor.spec.destructible = !self.editor.spec.destructible;
                self.editor.object_dirty = true;
            }
            Action::Bare => {
                self.editor.spec.bare = !self.editor.spec.bare;
                self.preview_pending = true;
            }
            Action::Moss => {
                self.editor.spec.moss = !self.editor.spec.moss;
                self.preview_pending = true;
            }
            Action::Apply => {
                if self.preview_pending {
                    self.editor.refresh();
                    self.preview_pending = false;
                }
                self.editor.apply_object(&mut self.sim);
                self.sync_inspector();
            }
            Action::Delete => {
                self.editor.end(&mut self.sim);
                if let Some(id) = self.studio.as_mut().and_then(|s| s.selected_actor.take()) {
                    self.editor.edit_actor(&mut self.sim, id, None);
                } else {
                    self.editor.delete_selected(&mut self.sim);
                }
            }
            Action::Duplicate => {
                self.editor.end(&mut self.sim);
                if let Some(id) = self.studio.as_ref().and_then(|s| s.selected_actor) {
                    let next = self.editor.duplicate_actor(&mut self.sim, id);
                    if let Some(next) = next {
                        self.studio.as_mut().unwrap().selected_actor = Some(next);
                    }
                } else {
                    self.editor.duplicate_selected(&mut self.sim);
                }
                self.sync_inspector();
            }
            Action::ToPlayer => {
                self.sim.camera = [self.sim.player.x - 200.0, self.sim.player.y - 140.0]
            }
            Action::Navigate => {
                if let Some(point) = point
                    && let Some(hit) = self
                        .ui_frame
                        .as_ref()
                        .and_then(|f| f.hits.iter().find(|h| h.action == action))
                {
                    self.sim.camera = [
                        (point[0] - hit.rect.x) / hit.rect.w * WIDTH as f32 - 200.0,
                        (point[1] - hit.rect.y) / hit.rect.h * HEIGHT as f32 - 150.0,
                    ];
                    self.clamp_editor_camera();
                }
            }
            Action::FogZone(caves) => self.editor.fog_caves = caves,
            Action::FogColor(_)
            | Action::FogDensity(_)
            | Action::FogPreset(_)
            | Action::FogReset
                if self.editor.paused && !self.editor.waiting =>
            {
                let mut settings = self.sim.map_metadata.fog.clone();
                let profile = if self.editor.fog_caves {
                    &mut settings.caves
                } else {
                    &mut settings.forest
                };
                match action {
                    Action::FogPreset(c) => {
                        profile.color = [(c >> 16) as u8, (c >> 8) as u8, c as u8]
                    }
                    Action::FogReset => {
                        *profile = if self.editor.fog_caves {
                            strata_native::fog::FogSettings::default().caves
                        } else {
                            strata_native::fog::FogSettings::default().forest
                        }
                    }
                    _ => {
                        if let Some(point) = point
                            && let Some(hit) = self
                                .ui_frame
                                .as_ref()
                                .and_then(|f| f.hits.iter().find(|h| h.action == action))
                        {
                            let t = ((point[0] - hit.rect.x) / hit.rect.w).clamp(0.0, 1.0);
                            match action {
                                Action::FogColor(c) => {
                                    profile.color[c as usize] = (t * 255.0).round() as u8
                                }
                                Action::FogDensity(front) => {
                                    if front {
                                        profile.front = t * 0.95;
                                    } else {
                                        profile.rear = t * 0.95;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                self.editor.set_fog(&mut self.sim, settings);
            }
            Action::Day => self.sim.night = !self.sim.night,
            Action::Weather => self.sim.weather.enabled = !self.sim.weather.enabled,
            Action::Weapon(index) => {
                self.sim.weapon = Weapon::ALL[index.min(Weapon::ALL.len() - 1)]
            }
            _ => {}
        }
        if self.preview_pending {
            self.editor.object_dirty = true;
        }
    }
    pub(super) fn sync_inspector(&mut self) {
        if let Some(id) = self.editor.selected
            && let Some(p) = self.sim.physics.props.iter().find(|p| p.id == id)
        {
            if let Some(spec) = self.sim.map_metadata.objects.get(&id) {
                self.editor.spec = spec.clone();
            }
            self.editor.preview = strata_native::editor::normalized_preview(p);
            self.editor.revision += 1;
            self.editor.object_dirty = false;
            self.preview_pending = false;
        }
    }
    pub(super) fn editor_mouse(&mut self, button: MouseButton, state: ElementState) -> bool {
        let pressed = state == ElementState::Pressed;
        if self
            .studio
            .as_ref()
            .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            if button == MouseButton::Left && !pressed {
                self.finish_studio_pointer(false);
            }
            return true;
        }
        let mouse = self.mouse_logical();
        if self.storage_blocks_input() {
            if button == MouseButton::Left
                && pressed
                && let Some(Action::Draft(choice)) = self
                    .ui_frame
                    .as_ref()
                    .and_then(|f| f.hit(mouse))
                    .map(|hit| hit.action)
            {
                self.confirm_map_action(choice);
            }
            return true;
        }
        let layout = self.layout();
        if button == MouseButton::Left {
            if !pressed {
                let consumed = self.ui_drag.take().is_some() || self.editor.enabled;
                if self.editor.dragging {
                    self.editor.end(&mut self.sim);
                }
                if self.preview_pending {
                    self.editor.refresh();
                    self.preview_pending = false;
                }
                return consumed;
            }
            if let Some(action) = self
                .ui_frame
                .as_ref()
                .and_then(|f| f.hit(mouse))
                .map(|h| h.action)
            {
                self.ui_action(action, Some(mouse));
                if matches!(
                    action,
                    Action::Radius
                        | Action::Width
                        | Action::Height
                        | Action::FogColor(_)
                        | Action::FogDensity(_)
                        | Action::GlowIntensity
                        | Action::GlowRadius
                        | Action::GlowColor(_)
                ) {
                    self.ui_drag = Some(action);
                }
                return true;
            }
            if !layout.viewport.contains(mouse) || !layout.area.contains(mouse) {
                return true;
            }
            if self.editor.enabled {
                self.commit_seed();
                if layout.viewport.contains(mouse) && self.editor.paused && !self.editor.waiting {
                    let point = layout.world(mouse, self.sim.camera);
                    if self.studio_place(point) {
                        return true;
                    }
                    if self.editor.tab != 2 {
                        let sampling = self.editor.tool == MapTool::Sample;
                        self.editor.begin(&mut self.sim, point);
                        if sampling {
                            self.status = self.editor.message.clone();
                        }
                    }
                }
                return true;
            }
        }
        if self.editor.enabled {
            if matches!(button, MouseButton::Right | MouseButton::Middle) {
                if pressed && layout.area.contains(mouse) {
                    self.pan = Some(([self.cursor.x, self.cursor.y], self.sim.camera));
                } else if !pressed {
                    self.pan = None;
                }
            }
            return true;
        }
        !layout.viewport.contains(mouse)
    }
    pub(super) fn editor_motion(&mut self) {
        if self.storage_blocks_input() {
            return;
        }
        let mouse = self.mouse_logical();
        if !self.editor.enabled && !self.layout().viewport.contains(mouse) {
            self.input.fire = false;
            self.input.spawn = None;
            self.input.water = false;
            self.input.brush = false;
            self.input.lamp = false;
            self.right_down = false;
        }
        if self
            .studio
            .as_ref()
            .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            let mut studio = self.studio.take().unwrap();
            let handled = if studio.mode == crate::studio_ui::Mode::Far && studio.far.active() {
                let q = studio.layout.as_ref().unwrap().world(
                    mouse,
                    strata_native::far_plan::camera_origin(self.sim.camera),
                );
                studio.far.motion(self, q);
                true
            } else if studio.marquee.is_some() {
                crate::studio_group::motion(&mut studio, self, mouse)
            } else {
                crate::studio_gizmo::motion(&mut studio, self, mouse)
            };
            self.studio = Some(studio);
            if handled {
                return;
            }
        }
        if let Some(action) = self.ui_drag {
            self.ui_action(action, Some(mouse));
        }
        if let Some((start, camera)) = self.pan {
            let scale = self.layout().scale * self.layout().dpi;
            self.sim.camera = [
                camera[0] - (self.cursor.x - start[0]) as f32 / scale,
                camera[1] - (self.cursor.y - start[1]) as f32 / scale,
            ];
            self.clamp_editor_camera();
        } else if self.editor.enabled
            && self.editor.dragging
            && !self.editor.waiting
            && self.layout().viewport.contains(mouse)
            && self.layout().area.contains(mouse)
        {
            let point = self.layout().world(mouse, self.sim.camera);
            self.editor.drag(&mut self.sim, point);
        }
    }
    pub(super) fn editor_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        if self.editor.enabled && self.studio.is_some() {
            self.studio_zoom(delta);
            return true;
        }
        if self.storage_blocks_input() {
            return true;
        }
        if !self.editor.enabled {
            return false;
        }
        let amount = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(p) => (p.y / 20.0) as f32,
        };
        self.editor.radius =
            (self.editor.radius as i32 + amount.round() as i32).clamp(1, 48) as u32;
        true
    }
    pub(super) fn editor_key(
        &mut self,
        key: KeyCode,
        down: bool,
        repeat: bool,
        text: Option<&str>,
    ) -> bool {
        if self.storage_blocks_input() {
            if down && !repeat && key == KeyCode::Escape {
                self.confirm_map_action(DraftChoice::Cancel);
            }
            return true;
        }
        if key == KeyCode::Escape
            && down
            && !repeat
            && self
                .studio
                .as_ref()
                .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            self.finish_studio_pointer(true);
            return true;
        }
        if key == KeyCode::Escape
            && down
            && self.editor.dragging
            && (matches!(self.editor.tool, MapTool::Environment | MapTool::Noise)
                || self.editor.noisy_brush())
        {
            self.editor.cancel_move(&mut self.sim);
            return true;
        }
        if key == KeyCode::Tab {
            if down && !repeat {
                self.toggle_editor();
            }
            return true;
        }
        if !self.editor.enabled {
            return false;
        }
        if self.seed_input.is_some() {
            if down {
                match key {
                    KeyCode::Enter | KeyCode::NumpadEnter => self.commit_seed(),
                    KeyCode::Escape => {
                        self.seed_input = None;
                    }
                    KeyCode::Backspace => {
                        self.seed_input.as_mut().unwrap().pop();
                    }
                    _ => {
                        if let Some(text) = text {
                            let input = self.seed_input.as_mut().unwrap();
                            for ch in text.chars().filter(char::is_ascii_digit) {
                                if input.len() < 10 {
                                    input.push(ch);
                                }
                            }
                        }
                    }
                }
            }
            return true;
        }
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        if command && key == KeyCode::KeyS && !self.editor.paused {
            self.status = "Остановите тест перед сохранением карты".into();
            return true;
        }
        if command {
            if down && !repeat && key == KeyCode::KeyZ {
                self.ui_action(
                    if self.modifiers.shift_key() {
                        Action::Redo
                    } else {
                        Action::Undo
                    },
                    None,
                );
                return true;
            }
            if down && !repeat && key == KeyCode::KeyY {
                self.ui_action(Action::Redo, None);
                return true;
            }
            return !matches!(key, KeyCode::KeyS | KeyCode::KeyO);
        }
        if self.editor.paused
            && self
                .studio
                .as_ref()
                .is_some_and(|s| s.mode == crate::studio_ui::Mode::Far)
            && down
            && !repeat
        {
            let mut studio = self.studio.take().unwrap();
            let handled = match key {
                KeyCode::KeyP => {
                    studio.far.choose_objects();
                    true
                }
                KeyCode::KeyV => {
                    studio.far.choose_select();
                    true
                }
                KeyCode::KeyB => {
                    studio.far.choose_ground();
                    true
                }
                KeyCode::Escape => {
                    studio.far.clear_selection();
                    true
                }
                KeyCode::Delete | KeyCode::Backspace => {
                    studio.far.delete(self);
                    true
                }
                KeyCode::KeyF => {
                    studio.far.focus(self);
                    true
                }
                _ => false,
            };
            self.studio = Some(studio);
            if handled {
                return true;
            }
        }
        let terrain_tools = self.editor.paused
            && self
                .studio
                .as_ref()
                .is_none_or(|s| s.mode == crate::studio_ui::Mode::Terrain && !s.overview);
        let object_tools = self.editor.paused
            && self.studio.as_ref().is_none_or(|s| {
                matches!(
                    s.mode,
                    crate::studio_ui::Mode::Scene | crate::studio_ui::Mode::Decoration
                ) && !s.overview
            });
        let arrow = match key {
            KeyCode::ArrowLeft => Some([-1.0, 0.0]),
            KeyCode::ArrowRight => Some([1.0, 0.0]),
            KeyCode::ArrowUp => Some([0.0, -1.0]),
            KeyCode::ArrowDown => Some([0.0, 1.0]),
            _ => None,
        };
        if object_tools
            && let Some(delta) = arrow
            && let Some(studio) = self.studio.take()
        {
            let selected = crate::studio_scene::selected(&studio, self)
                .is_some_and(|t| crate::studio_scene::selectable(&studio, self, t));
            if selected && down && !repeat {
                let step = if self.editor.snap || self.modifiers.shift_key() {
                    8.0
                } else {
                    1.0
                };
                crate::studio_scene::nudge(&studio, self, delta.map(|v| v * step));
            }
            self.studio = Some(studio);
            if selected {
                match key {
                    KeyCode::ArrowLeft => self.input.left = false,
                    KeyCode::ArrowRight => self.input.right = false,
                    KeyCode::ArrowUp => self.input.up = false,
                    KeyCode::ArrowDown => self.input.down = false,
                    _ => {}
                }
                return true;
            }
        }
        match key {
            KeyCode::KeyA | KeyCode::ArrowLeft => self.input.left = down,
            KeyCode::KeyD | KeyCode::ArrowRight => self.input.right = down,
            KeyCode::KeyW | KeyCode::ArrowUp => self.input.up = down,
            KeyCode::KeyS | KeyCode::ArrowDown => self.input.down = down,
            KeyCode::KeyB if down && !repeat && terrain_tools => {
                self.ui_action(Action::Tool(MapTool::Brush), None)
            }
            KeyCode::KeyE if down && !repeat && terrain_tools => {
                self.ui_action(Action::Material(0), None)
            }
            KeyCode::KeyN if down && !repeat && terrain_tools => {
                if self.modifiers.shift_key() {
                    self.ui_action(
                        Action::BrushShape(strata_native::editor::BrushShape::Noise),
                        None,
                    );
                } else {
                    self.ui_action(Action::Tool(MapTool::Noise), None);
                }
            }
            KeyCode::KeyR if down && !repeat && terrain_tools => {
                self.ui_action(Action::Tool(MapTool::Rectangle), None)
            }
            KeyCode::KeyO if down && !repeat && terrain_tools => {
                self.ui_action(Action::Tool(MapTool::Environment), None)
            }
            KeyCode::KeyI if down && !repeat && terrain_tools => {
                self.ui_action(Action::Tool(MapTool::Sample), None)
            }
            KeyCode::KeyV if down && !repeat && object_tools => {
                self.ui_action(Action::Tool(MapTool::Select), None)
            }
            KeyCode::Delete | KeyCode::Backspace if down && !repeat && object_tools => {
                self.ui_action(Action::Delete, None)
            }
            KeyCode::Space if down && !repeat => self.ui_action(Action::Run, None),
            KeyCode::KeyN if down && !repeat => self.sim.night = !self.sim.night,
            KeyCode::F11 => return false,
            KeyCode::Escape if down && !repeat => {
                if self
                    .window
                    .as_ref()
                    .is_some_and(|w| w.fullscreen().is_some())
                {
                    return false;
                }
                self.editor.end(&mut self.sim);
                self.editor.selected = None;
                self.editor.tool = if self
                    .studio
                    .as_ref()
                    .is_some_and(|s| s.mode == crate::studio_ui::Mode::Terrain)
                {
                    MapTool::Brush
                } else {
                    MapTool::Select
                };
                if let Some(studio) = &mut self.studio {
                    studio.selected_actor = None;
                    studio.members.clear();
                    studio.marquee = None;
                    studio.transform = None;
                    studio.actor = None;
                    studio.custom = None;
                }
            }
            _ => {}
        }
        true
    }
    pub(super) fn clamp_editor_camera(&mut self) {
        self.sim.camera[0] = self.sim.camera[0].clamp(0.0, (WIDTH - 400) as f32);
        self.sim.camera[1] = self.sim.camera[1].clamp(0.0, (HEIGHT - 300) as f32);
    }
    pub(super) fn editor_update(&mut self, dt: f32) {
        if self.preview_pending && self.preview_last.elapsed().as_millis() >= 100 {
            self.editor.refresh();
            self.preview_pending = false;
            self.preview_last = Instant::now();
        }
        if self.editor.enabled
            && self.editor.paused
            && !self
                .studio
                .as_ref()
                .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            let speed = if self.modifiers.shift_key() {
                900.0
            } else {
                300.0
            };
            self.sim.camera[0] +=
                (self.input.right as i32 - self.input.left as i32) as f32 * speed * dt;
            self.sim.camera[1] +=
                (self.input.down as i32 - self.input.up as i32) as f32 * speed * dt;
            self.clamp_editor_camera();
        }
    }
    pub(super) fn start_pending_test(&mut self) {
        if !self.pending_test {
            return;
        }
        self.pending_test = false;
        match strata_native::save::Snapshot::capture(&self.sim) {
            Ok(snapshot) => {
                self.test_snapshot = Some(snapshot);
                self.editor.paused = false;
                self.status = "Тест симуляции. Стоп вернёт карту к редактированию".into();
            }
            Err(e) => self.status = format!("Не удалось начать тест: {e}"),
        }
    }
    pub(super) fn stop_test(&mut self) -> bool {
        if let Some(snapshot) = self.test_snapshot.take() {
            match snapshot.restore() {
                Ok(sim) => {
                    self.sim = sim;
                    self.sim.free_camera = true;
                    self.renderer.as_mut().unwrap().reset_world(self.sim.tick);
                    self.status = "Возврат к редактированию. Результаты теста отменены".into();
                }
                Err(e) => {
                    self.status = format!("Ошибка возврата к карте: {e}");
                    return false;
                }
            }
        } else if !self.editor.paused {
            return false;
        }
        self.editor.paused = true;
        self.accumulator = 0.0;
        true
    }
    pub(super) fn far_view_isolated(&self) -> bool {
        self.editor.enabled
            && self.editor.paused
            && self
                .studio
                .as_ref()
                .is_some_and(|s| s.mode == crate::studio_ui::Mode::Far && !s.far.in_scene)
    }
    pub(super) fn prepare_edit_region(&mut self) {
        if !self.editor.enabled
            || !self.editor.paused
            || self.editor.waiting
            || self.far_view_isolated()
        {
            return;
        }
        let key = (
            (self.sim.camera[0] as i32).div_euclid(128),
            (self.sim.camera[1] as i32).div_euclid(128),
        );
        if self.editor_region == Some(key) {
            return;
        }
        let ready = (key.1..=(self.sim.camera[1] as i32 + 300).div_euclid(128)).all(|y| {
            (key.0..=(self.sim.camera[0] as i32 + 400).div_euclid(128))
                .all(|x| self.sim.world.chunks.contains_key(&(x, y)))
        });
        if !ready {
            return;
        }
        for _ in 0..12 {
            self.sim
                .forest
                .populate(&self.sim.world, &mut self.sim.physics, self.sim.camera);
            self.sim
                .scenery
                .populate(&mut self.sim.world, &mut self.sim.physics, self.sim.camera);
        }
        self.sim.grass.step(
            &self.sim.world,
            &self.sim.physics,
            None,
            self.sim.camera,
            0.0,
            self.sim.tick,
            0.0,
        );
        if self.sim.buildings.houses.is_empty() {
            self.sim.buildings.step(
                &mut self.sim.world,
                &mut self.sim.physics,
                &self.sim.player,
                self.sim.camera,
                self.sim.tick,
            );
        }
        self.editor_region = Some(key);
    }
    pub(super) fn editor_present(&mut self) {
        if self.editor.enabled && self.studio.is_some() {
            self.studio_present();
            return;
        }
        if let Some(r) = &mut self.renderer {
            r.modern_ui_active = false;
            r.editor_scene_visible = true;
        }
        let layout = self.layout();
        let mouse = self.mouse_logical();
        let map_name = self.map_name();
        let build_frame = || match &self.map_request {
            Some(MapRequest::Confirm(action)) => {
                editor_ui::draft_prompt(&layout, mouse, action, self.editor.enabled)
            }
            _ => editor_ui::build(
                &self.editor,
                &self.sim,
                &layout,
                mouse,
                &map_name,
                &self.status,
                self.seed_input.as_deref(),
            ),
        };
        let mut frame = build_frame();
        let r = self.renderer.as_mut().unwrap();
        r.ui_visible = true;
        r.editor_light = self.editor.unlit_view();
        r.editor_far = false;
        r.editor_far_editing = false;
        r.set_viewport([
            layout.area.x * layout.dpi,
            layout.area.y * layout.dpi,
            layout.area.w * layout.dpi,
            layout.area.h * layout.dpi,
        ]);
        r.ui.prepare(
            &r.queue,
            &mut frame,
            [r.config.width, r.config.height],
            self.editor.preview.as_ref(),
            self.editor.revision,
        );
        self.upload_water_edits();
        self.ui_frame = Some(frame);
    }
}
