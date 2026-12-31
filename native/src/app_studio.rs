use crate::{
    App, egui_painter,
    studio_ui::{Mode, Studio, viewport_layout},
};
use strata_native::editor::MapTool;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
impl App {
    pub(super) fn enable_studio(&mut self) {
        if self.studio.is_none() {
            self.studio = Some(Studio::new(
                self.window.as_deref(),
                self.project_root.clone(),
            ));
        }
        if let Some(r) = &mut self.renderer {
            if r.editor_gui.is_none() {
                r.editor_gui = Some(egui_painter::Painter::new(&r.device, r.config.format));
            }
        }
    }
    pub(super) fn studio_present(&mut self) {
        self.studio_present_input(None);
    }
    pub(super) fn studio_present_input(&mut self, raw: Option<egui::RawInput>) {
        let mut studio = self.studio.take().unwrap();
        let mut raw = if let Some(raw) = raw {
            raw
        } else if let (Some(input), Some(window)) = (&mut studio.input, self.window.as_deref()) {
            input.take_egui_input(window)
        } else {
            egui::RawInput {
                time: Some(self.start.elapsed().as_secs_f64()),
                ..Default::default()
            }
        };
        if !self.editor.dragging {
            studio.gizmo = None;
        }
        raw.time = Some(self.start.elapsed().as_secs_f64());
        let (actions, map_action) = studio.frame(self, raw);
        self.clamp_editor_camera();
        let r = self.renderer.as_mut().unwrap();
        r.ui_visible = true;
        r.modern_ui_active = true;
        r.editor_light = self.editor.unlit_view();
        r.editor_far = self.editor.paused && studio.mode == Mode::Far && !studio.far.in_scene;
        r.editor_far_editing =
            self.editor.paused && studio.mode == Mode::Far && studio.far.active();
        r.editor_scene_visible = !studio.overview
            && matches!(
                studio.mode,
                Mode::Scene | Mode::Terrain | Mode::Decoration | Mode::Far
            );
        if let Some(l) = &studio.layout {
            let dpi = l.dpi;
            r.set_editor_viewport(
                [
                    l.viewport.x * dpi,
                    l.viewport.y * dpi,
                    l.viewport.w * dpi,
                    l.viewport.h * dpi,
                ],
                l.scale * dpi,
            );
        }
        self.ui_frame = None;
        self.studio = Some(studio);
        self.upload_water_edits();
        for action in actions {
            self.ui_action(action, None);
        }
        if let Some(action) = map_action {
            self.request_map_action(action);
        }
    }
    pub(super) fn finish_studio_pointer(&mut self, cancel: bool) {
        let mut studio = self.studio.take().unwrap();
        if studio.far.active() {
            studio.far.finish(self, cancel);
        } else if studio.marquee.is_some() {
            crate::studio_group::finish(&mut studio, self, cancel);
        } else {
            crate::studio_gizmo::finish(&mut studio, self, cancel);
        }
        self.studio = Some(studio);
    }
    pub(super) fn studio_place(&mut self, point: [f32; 2]) -> bool {
        if self.studio.as_ref().is_some_and(|s| s.mode == Mode::Far) {
            let q = strata_native::far_plan::map_to_plane(point, self.sim.camera);
            let mut studio = self.studio.take().unwrap();
            studio.far.begin(self, q);
            self.studio = Some(studio);
            return true;
        }
        if self.editor.tool == MapTool::Select
            && self
                .studio
                .as_ref()
                .is_some_and(|s| matches!(s.mode, Mode::Scene | Mode::Decoration))
        {
            if !self.editor.paused || self.editor.waiting {
                return true;
            }
            let mut studio = self.studio.take().unwrap();
            let cycle = self.modifiers.alt_key();
            let mouse = studio
                .layout
                .as_ref()
                .map(|l| l.point(point, self.sim.camera));
            let axis_handle = mouse
                .and_then(|m| crate::studio_gizmo::handle_at(&studio, self, m))
                .is_some_and(|h| h != crate::studio_gizmo::Handle::Free);
            if self.modifiers.shift_key() && !cycle && !axis_handle {
                if let Some(target) = crate::studio_scene::pick(&studio, self, point, false) {
                    crate::studio_group::toggle(&mut studio, self, target);
                } else {
                    crate::studio_group::begin(&mut studio, self, point, true);
                }
                self.studio = Some(studio);
                return true;
            }
            if !cycle && mouse.is_some_and(|m| crate::studio_gizmo::begin(&mut studio, self, m)) {
                self.studio = Some(studio);
                return true;
            }
            let hit = crate::studio_scene::pick(&studio, self, point, cycle);
            if let Some(target) = hit {
                if cycle {
                    crate::studio_scene::choose(&mut studio, self, target);
                } else if studio.members.len() > 1 && studio.members.contains(&target) {
                    crate::studio_gizmo::begin_body(&mut studio, self, point);
                } else {
                    studio.members.clear();
                    studio.members.push(target);
                    studio.actor = None;
                    studio.custom = None;
                    studio.selected_actor = None;
                    match target {
                        crate::studio_scene::Target::Actor(id) => {
                            if self.editor.begin_actor_move(&mut self.sim, id, point) {
                                studio.selected_actor = Some(id);
                            }
                        }
                        crate::studio_scene::Target::Prop(id) => {
                            self.editor.begin_object_move(&mut self.sim, id, point);
                        }
                    }
                    self.preview_pending = false;
                }
            } else {
                crate::studio_group::begin(&mut studio, self, point, false);
            }
            self.studio = Some(studio);
            return true;
        }
        let Some(studio) = &mut self.studio else {
            return false;
        };
        if self.editor.tool != MapTool::Place {
            return false;
        }
        if let Some(kind) = studio.actor {
            self.editor.selected = None;
            studio.selected_actor = self.editor.place_actor(&mut self.sim, kind, point);
            self.status = if studio.selected_actor.is_some() {
                "Персонаж размещён".into()
            } else {
                "Не удалось разместить персонажа: лимит объектов".into()
            };
            return true;
        }
        if let Some(asset) = studio.custom.and_then(|i| studio.objects.get(i)).cloned() {
            studio.selected_actor = None;
            match asset.raster(point.map(|p| p.floor() as i32)) {
                Ok(raster) => {
                    self.status = if self
                        .editor
                        .place_raster(
                            &mut self.sim,
                            raster,
                            asset.physics,
                            asset.destructible,
                            asset.plane,
                        )
                        .is_some()
                    {
                        format!("{} размещён", asset.name)
                    } else {
                        "Не удалось разместить объект: лимит физики".into()
                    };
                }
                Err(e) => self.status = e.to_string(),
            };
            return true;
        }
        if self.editor.spec.custom_raster {
            self.status = "Выберите ресурс в библиотеке или дублируйте пиксельный объект".into();
            return true;
        }
        false
    }
    pub(super) fn studio_zoom(&mut self, delta: MouseScrollDelta) {
        if self.storage_blocks_input() {
            return;
        }
        let mouse = self.mouse_logical();
        if self
            .studio
            .as_ref()
            .is_some_and(|s| s.gizmo.is_some() || s.marquee.is_some() || s.far.active())
        {
            return;
        }
        let Some(studio) = &mut self.studio else {
            return;
        };
        if !studio.area.contains(egui::pos2(mouse[0], mouse[1]))
            || !matches!(
                studio.mode,
                Mode::Scene | Mode::Terrain | Mode::Decoration | Mode::Far
            )
        {
            return;
        }
        let Some(old) = &studio.layout else {
            return;
        };
        let anchor = old.world(mouse, self.sim.camera);
        let steps = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.0,
        };
        studio.zoom = (studio.zoom * (steps * 0.13).exp())
            .clamp(if studio.overview { 1.0 / 64.0 } else { 0.5 }, 8.0);
        let r = self.renderer.as_ref().unwrap();
        let next = viewport_layout(
            [r.config.width, r.config.height],
            old.dpi,
            studio.area,
            studio.zoom,
        );
        self.sim.camera = [
            anchor[0] - (mouse[0] - next.viewport.x) / next.scale,
            anchor[1] - (mouse[1] - next.viewport.y) / next.scale,
        ];
        studio.layout = Some(next);
        self.pan = None;
        self.clamp_editor_camera();
    }
    pub(super) fn studio_event(&mut self, event: &WindowEvent) -> bool {
        if !self.editor.enabled {
            return false;
        }
        let Some(studio) = &mut self.studio else {
            return false;
        };
        if let (Some(input), Some(window)) = (&mut studio.input, self.window.as_deref()) {
            let _ = input.on_window_event(window, event);
        }
        if matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            }
        ) && (studio.gizmo.is_some() || studio.marquee.is_some() || studio.far.active())
        {
            self.finish_studio_pointer(false);
            return true;
        }
        let studio = self.studio.as_mut().unwrap();
        let assets = matches!(studio.mode, Mode::Material | Mode::Drawing);
        match event {
            WindowEvent::Resized(_) => {
                if studio.far.active() {
                    self.editor.end(&mut self.sim);
                }
                studio.marquee = None;
                if studio.gizmo.take().is_some() {
                    self.editor.end(&mut self.sim);
                    studio.transform = None;
                }
                false
            }
            WindowEvent::KeyboardInput { event, .. } => {
                use winit::keyboard::{KeyCode, PhysicalKey};
                let shortcut = (self.modifiers.control_key() || self.modifiers.super_key())
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(
                            KeyCode::KeyS | KeyCode::KeyO | KeyCode::KeyZ | KeyCode::KeyD
                        )
                    );
                let overview_key = studio.overview
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(KeyCode::Space | KeyCode::Delete | KeyCode::Backspace)
                    );
                shortcut
                    || overview_key
                    || assets
                    || studio.context.egui_wants_keyboard_input()
                    || studio.pending_map.is_some()
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let dpi = self
                    .window
                    .as_ref()
                    .map_or(1.0, |w| w.scale_factor() as f32);
                let point = egui::pos2(self.cursor.x as f32 / dpi, self.cursor.y as f32 / dpi);
                let popup = studio
                    .context
                    .layer_id_at(point)
                    .is_some_and(|l| l.order > egui::Order::Background);
                let consume = (studio.overview && *button == MouseButton::Left)
                    || assets
                    || !studio.area.contains(point)
                    || popup
                    || studio.pending_map.is_some()
                    || self.map_request.is_some();
                if consume && *state == ElementState::Released {
                    if *button == MouseButton::Left {
                        self.editor.end(&mut self.sim);
                        studio.gizmo = None;
                        studio.transform = None;
                    }
                    self.pan = None;
                }
                consume
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let popup = studio
                    .context
                    .pointer_hover_pos()
                    .and_then(|p| studio.context.layer_id_at(p))
                    .is_some_and(|l| l.order > egui::Order::Background);
                if !assets && !popup && studio.pending_map.is_none() {
                    self.studio_zoom(*delta);
                }
                true
            }
            WindowEvent::CursorMoved { position, .. } if assets || studio.pending_map.is_some() => {
                self.cursor = *position;
                true
            }
            _ => false,
        }
    }
}
