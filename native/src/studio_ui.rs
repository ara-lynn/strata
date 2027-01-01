//! Native egui editor shell; all map operations use the existing transaction model.
use crate::{
    App,
    app_storage::{DraftChoice, MapAction, MapRequest},
    editor_ui::{Action, Layout, Rect},
};
use egui::{Color32, Panel, Ui};
use std::path::PathBuf;
use strata_native::{
    editor::{Asset, BrushShape, MapTool},
    editor_assets::{self, MaterialAsset, ObjectAsset},
    kikimora::Kind,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Scene,
    Terrain,
    Decoration,
    Far,
    Material,
    Drawing,
}
impl Mode {
    pub const ALL: [Self; 6] = [
        Self::Scene,
        Self::Terrain,
        Self::Decoration,
        Self::Far,
        Self::Material,
        Self::Drawing,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Scene => "Игровые объекты",
            Self::Terrain => "Ландшафт",
            Self::Decoration => "Декорации",
            Self::Far => "Дальний фон",
            Self::Material => "Материалы",
            Self::Drawing => "Рисование объектов",
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Pen {
    Pencil,
    Eraser,
    Fill,
}
pub struct Studio {
    pub context: egui::Context,
    pub input: Option<egui_winit::State>,
    pub layout: Option<Layout>,
    pub mode: Mode,
    pub zoom: f32,
    pub overview: bool,
    detail_zoom: f32,
    pub map: Option<crate::studio_map::MapView>,
    pub actor: Option<Kind>,
    pub custom: Option<usize>,
    pub selected_actor: Option<u32>,
    pub(super) transform: Option<crate::studio_scene::TransformDraft>,
    pub pick_planes: [bool; 3],
    pub(super) members: Vec<crate::studio_scene::Target>,
    pub(super) marquee: Option<crate::studio_group::Marquee>,
    pub(super) gizmo: Option<crate::studio_gizmo::Gesture>,
    pub pending_map: Option<MapAction>,
    pub(super) far: crate::studio_far::State,
    root: Option<PathBuf>,
    pub objects: Vec<ObjectAsset>,
    materials: Vec<MaterialAsset>,
    pub drawing: ObjectAsset,
    material: MaterialAsset,
    material_is_new: bool,
    pen: Pen,
    color: [u8; 3],
    pixel_material: u8,
    pub drawing_dirty: bool,
    pub material_dirty: bool,
    texture: Option<egui::TextureHandle>,
    texture_dirty: bool,
    material_texture: Option<(crate::material_pattern_preview::Key, egui::TextureHandle)>,
    material_preview_worker: Option<crate::material_pattern_preview::Preview>,
    undo: Vec<ObjectAsset>,
    redo: Vec<ObjectAsset>,
    stroke: bool,
    last_pixel: Option<[usize; 2]>,
    pub area: egui::Rect,
    pub canvas_rect: egui::Rect,
    pub scene_hovered: bool,
    message: String,
    search: String,
    pub(super) scene_search: String,
    pub(super) scene_rows: Vec<(crate::studio_scene::Target, &'static str, i8)>,
    save_object_requested: bool,
    save_material_requested: bool,
    material_reload: bool,
    material_before: Option<strata_native::catalog::CatalogRead>,
    place_object_requested: bool,
}
impl Studio {
    pub fn new(window: Option<&winit::window::Window>, root: Option<PathBuf>) -> Self {
        let context = egui::Context::default();
        context.set_theme(egui::ThemePreference::Light);
        context.set_visuals(egui::Visuals::light());
        context.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "Cantarell".into(),
            std::sync::Arc::new(egui::FontData::from_static(crate::ui_font::bytes())),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "Cantarell".into());
        context.set_fonts(fonts);
        context.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.button_padding = egui::vec2(10.0, 6.0);
            s.visuals.selection.bg_fill = Color32::from_rgb(194, 229, 223);
            s.visuals.selection.stroke.color = Color32::from_rgb(25, 88, 79);
            s.visuals.panel_fill = Color32::from_rgb(241, 243, 246);
            s.visuals.window_fill = Color32::from_rgb(250, 251, 252);
            s.visuals.extreme_bg_color = Color32::WHITE;
            s.visuals.hyperlink_color = Color32::from_rgb(24, 102, 91);
        });
        let input = window.map(|w| {
            egui_winit::State::new(
                context.clone(),
                egui::ViewportId::ROOT,
                w,
                Some(w.scale_factor() as f32),
                w.theme(),
                None,
            )
        });
        let material = MaterialAsset::from_definition(strata_native::catalog::get().definition(2));
        let mut state = Self {
            context,
            input,
            layout: None,
            mode: Mode::Terrain,
            zoom: 1.0,
            overview: false,
            detail_zoom: 1.0,
            map: None,
            actor: None,
            custom: None,
            selected_actor: None,
            transform: None,
            pick_planes: [true; 3],
            members: Vec::new(),
            marquee: None,
            gizmo: None,
            pending_map: None,
            far: crate::studio_far::State::new(),
            root,
            objects: Vec::new(),
            materials: Vec::new(),
            drawing: Default::default(),
            material,
            material_is_new: false,
            pen: Pen::Pencil,
            color: [139, 99, 63],
            pixel_material: 8,
            drawing_dirty: false,
            material_dirty: false,
            texture: None,
            texture_dirty: true,
            material_texture: None,
            material_preview_worker: None,
            undo: Vec::new(),
            redo: Vec::new(),
            stroke: false,
            last_pixel: None,
            area: egui::Rect::NOTHING,
            canvas_rect: egui::Rect::NOTHING,
            scene_hovered: false,
            message: String::new(),
            search: String::new(),
            scene_search: String::new(),
            scene_rows: Vec::new(),
            save_object_requested: false,
            save_material_requested: false,
            material_reload: false,
            material_before: None,
            place_object_requested: false,
        };
        state.reload();
        state
    }
    pub fn resources_dirty(&self) -> bool {
        self.drawing_dirty || self.material_dirty
    }
    fn reload(&mut self) {
        self.objects.clear();
        if let Some(root) = &self.root {
            for path in editor_assets::files(root, "objects") {
                match editor_assets::read_json::<ObjectAsset>(&path).and_then(|v| {
                    v.validate()?;
                    Ok(v)
                }) {
                    Ok(v) => self.objects.push(v),
                    Err(e) => self.message = format!("{}: {e}", path.display()),
                }
            }
        }
        match editor_assets::material_catalog(self.root.as_deref()) {
            Ok(v) => self.materials = v,
            Err(e) => self.message = format!("Ошибка каталога: {e:#}"),
        }
    }
    fn save_object(&mut self) -> bool {
        let result = self
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Выберите проект"))
            .and_then(|root| self.drawing.save(root));
        match result {
            Ok(()) => {
                self.drawing_dirty = false;
                if let Some(index) = self.objects.iter().position(|o| o.id == self.drawing.id) {
                    self.objects[index] = self.drawing.clone();
                } else {
                    self.objects.push(self.drawing.clone());
                }
                self.message = "Объект сохранён в общей библиотеке проекта".into();
                true
            }
            Err(e) => {
                self.message = format!("Ошибка записи объекта: {e:#}");
                false
            }
        }
    }
    fn copy_material(&mut self) {
        match self.material.duplicate(self.root.as_deref()) {
            Ok(v) => {
                self.material = v;
                self.material_is_new = true;
                self.material_dirty = true;
            }
            Err(e) => self.message = format!("Не удалось создать материал: {e:#}"),
        }
    }
    fn save_material(&mut self) -> bool {
        let previous = strata_native::catalog::get();
        if self.material_is_new {
            self.material.definition.key = self.material.id.clone();
        }
        let result = self
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Выберите проект"))
            .and_then(|root| self.material.save_live(root));
        match result {
            Ok(()) => {
                if self.material_before.is_none() {
                    self.material_before = Some(previous);
                }
                self.material_reload = true;
                self.material_dirty = false;
                self.material_is_new = false;
                if let Some(i) = self
                    .materials
                    .iter()
                    .position(|v| v.definition.id == self.material.definition.id)
                {
                    self.materials[i] = self.material.clone();
                } else {
                    self.materials.push(self.material.clone());
                }
                self.materials.sort_by(|a, b| {
                    a.definition
                        .name
                        .to_lowercase()
                        .cmp(&b.definition.name.to_lowercase())
                        .then(a.definition.id.cmp(&b.definition.id))
                });
                self.message = "Материал сохранён и доступен в палитре ландшафта".into();
                true
            }
            Err(e) => {
                self.message = format!("Ошибка материала: {e:#}");
                false
            }
        }
    }
    pub fn change_mode(&mut self, mode: Mode, app: &mut App) {
        if mode == self.mode {
            return;
        }
        if self.far.active() {
            self.far.finish(app, false);
        }
        app.editor.end(&mut app.sim);
        app.input = Default::default();
        app.pan = None;
        app.ui_drag = None;
        if self.overview {
            self.zoom = self.detail_zoom;
        }
        self.overview = false;
        self.map = None;
        self.mode = mode;
        if mode == Mode::Far {
            app.sim.map_metadata.far_plan.ensure(&app.sim.world.terrain);
        }
        self.members.clear();
        self.marquee = None;
        self.gizmo = None;
        self.transform = None;
        self.actor = None;
        self.custom = None;
        self.selected_actor = None;
        app.editor.selected = None;
        if let Some(generator) = match mode {
            Mode::Scene => Some(Asset::Crate),
            Mode::Decoration => Some(Asset::Tree),
            _ => None,
        } {
            if let Some(preset) = strata_native::catalog::get()
                .presets
                .iter()
                .find(|p| p.generator == generator)
            {
                app.editor.choose_preset(preset);
                app.editor.selected = None;
            }
        }
        app.editor.tool = if mode == Mode::Terrain {
            MapTool::Brush
        } else {
            MapTool::Place
        };
        app.editor.tab = if mode == Mode::Terrain { 0 } else { 1 };
    }
    pub fn frame(
        &mut self,
        app: &mut App,
        mut raw: egui::RawInput,
    ) -> (Vec<Action>, Option<MapAction>) {
        let r = app.renderer.as_ref().unwrap();
        let size = [r.config.width, r.config.height];
        let dpi = app.window.as_ref().map_or_else(
            || self.context.pixels_per_point(),
            |w| w.scale_factor() as f32,
        );
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(size[0] as f32 / dpi, size[1] as f32 / dpi),
        ));
        if self
            .selected_actor
            .is_some_and(|id| !app.sim.enemies.entities.iter().any(|e| e.id == id))
        {
            self.selected_actor = None;
        }
        let ctx = self.context.clone();
        let mut actions = Vec::new();
        let mut map_action = None;
        let old_layout = self.layout.as_ref().map(|l| (l.viewport, l.scale));
        let old_zoom = self.zoom;
        let old_overview = self.overview;
        let blocked = app.storage_blocks_input() || self.pending_map.is_some();
        let editable = app.editor.paused && !app.editor.waiting && !blocked;
        let mut fit_world = false;
        let output = ctx.run_ui(raw, |root| {
            if !blocked {
                if !ctx.egui_wants_keyboard_input()
                    && !self.overview
                    && editable
                    && matches!(self.mode, Mode::Scene | Mode::Decoration)
                {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D)) {
                        actions.push(Action::Duplicate);
                    }
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
                        crate::studio_scene::focus(self, app);
                    }
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
                    match self.mode {
                        Mode::Drawing => {
                            self.save_object_requested = true;
                        }
                        Mode::Material => {
                            self.save_material_requested = true;
                        }
                        _ => actions.push(Action::Save),
                    }
                }
                if ctx.input_mut(|i| {
                    i.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::S,
                    )
                }) {
                    if matches!(self.mode, Mode::Drawing | Mode::Material) {
                        self.message = "Для копии ресурса задайте новый ID и сохраните его".into();
                    } else {
                        actions.push(Action::SaveAs);
                    }
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O)) {
                    actions.push(Action::OpenFile);
                }
                if !ctx.egui_wants_keyboard_input()
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
                {
                    if self.mode == Mode::Drawing {
                        if let Some(old) = self.undo.pop() {
                            self.redo.push(self.drawing.clone());
                            self.drawing = old;
                            self.touch();
                        }
                    } else {
                        actions.push(Action::Undo);
                    }
                }
                if !ctx.egui_wants_keyboard_input()
                    && ctx.input_mut(|i| {
                        i.consume_key(
                            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                            egui::Key::Z,
                        )
                    })
                {
                    if self.mode == Mode::Drawing {
                        if let Some(next) = self.redo.pop() {
                            self.undo.push(self.drawing.clone());
                            self.drawing = next;
                            self.touch();
                        }
                    } else {
                        actions.push(Action::Redo);
                    }
                }
            }
            Panel::top("studio_header")
                .resizable(false)
                .show(root, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.heading("STRATA Editor");
                        ui.separator();
                        for (label, action, enabled) in [
                            ("Открыть карту", Action::OpenFile, !blocked),
                            (
                                match self.mode {
                                    Mode::Drawing => "Сохранить объект",
                                    Mode::Material => "Сохранить материал",
                                    _ => "Сохранить карту",
                                },
                                Action::Save,
                                editable,
                            ),
                            (
                                "Карта как…",
                                Action::SaveAs,
                                editable && !matches!(self.mode, Mode::Drawing | Mode::Material),
                            ),
                            ("Отменить", Action::Undo, editable && app.editor.can_undo()),
                            ("Повторить", Action::Redo, editable && app.editor.can_redo()),
                            (
                                if app.editor.paused {
                                    "Тест"
                                } else {
                                    "Стоп"
                                },
                                Action::Run,
                                !blocked
                                    && !app.editor.waiting
                                    && !self.overview
                                    && !matches!(self.mode, Mode::Drawing | Mode::Material),
                            ),
                        ] {
                            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                                if action == Action::Save {
                                    match self.mode {
                                        Mode::Drawing => {
                                            self.save_object_requested = true;
                                        }
                                        Mode::Material => {
                                            self.save_material_requested = true;
                                        }
                                        _ => actions.push(action),
                                    }
                                } else {
                                    actions.push(action);
                                }
                            }
                        }
                        ui.label(if app.editor.has_unsaved_changes() {
                            format!("{} *", app.map_name())
                        } else {
                            app.map_name().into_owned()
                        });
                    });
                    ui.add_enabled_ui(editable, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for mode in Mode::ALL {
                                if ui
                                    .selectable_label(self.mode == mode, mode.name())
                                    .clicked()
                                {
                                    self.change_mode(mode, app);
                                }
                            }
                        });
                    });
                });
            Panel::bottom("studio_status")
                .resizable(false)
                .show(root, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(if self.message.is_empty() {
                            &app.status
                        } else {
                            &self.message
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(format!("Масштаб {:.0}%", self.zoom * 100.0));
                        });
                    });
                });
            Panel::left("studio_tools")
                .default_size(220.0)
                .min_size(180.0)
                .max_size(350.0)
                .resizable(true)
                .show(root, |ui| {
                    ui.heading(self.mode.name());
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("tools_scroll")
                        .show(ui, |ui| {
                            ui.add_enabled_ui(editable && !self.overview, |ui| {
                                self.tools(ui, app, &mut actions)
                            });
                        });
                });
            Panel::right("studio_inspector")
                .default_size(280.0)
                .min_size(220.0)
                .max_size(400.0)
                .resizable(true)
                .show(root, |ui| {
                    ui.heading("Свойства");
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("inspector_scroll")
                        .show(ui, |ui| {
                            if self.overview {
                                ui.label("Навигация по карте");
                                ui.label(
                                    "Двойной щелчок — открыть выбранное место для редактирования.",
                                );
                            } else {
                                ui.add_enabled_ui(editable, |ui| {
                                    self.inspector(ui, app, &mut actions)
                                });
                            }
                        });
                });
            // Only asset modes have an opaque central panel. Scene UI keeps a
            // transparent viewport hole so its background never covers the game.
            let central_frame = if matches!(self.mode, Mode::Drawing | Mode::Material) {
                egui::Frame::NONE.fill(root.visuals().panel_fill)
            } else {
                egui::Frame::NONE
            };
            egui::CentralPanel::default()
                .frame(central_frame)
                .show(root, |ui| {
                    if self.mode == Mode::Drawing {
                        ui.add_enabled_ui(editable, |ui| self.canvas(ui));
                    } else if self.mode == Mode::Material {
                        self.material_preview(ui);
                    } else {
                        let header_background = ui.painter().add(egui::Shape::Noop);
                        let header_top = ui.cursor().top();
                        ui.horizontal_wrapped(|ui| {
                            if self.mode == Mode::Far {
                                ui.label("Дальний слой ×0.78");
                            }
                            if ui
                                .add_enabled(
                                    self.mode != Mode::Far
                                        && app.editor.paused
                                        && !app.editor.waiting
                                        && !blocked,
                                    egui::Button::new("Обзор карты").selected(self.overview),
                                )
                                .clicked()
                            {
                                self.overview = !self.overview;
                                app.editor.end(&mut app.sim);
                                app.input = Default::default();
                                app.pan = None;
                                if self.overview {
                                    self.detail_zoom = self.zoom;
                                    self.zoom = 0.125;
                                    app.water_wait();
                                } else {
                                    self.zoom = self.detail_zoom;
                                    self.map = None;
                                }
                            }
                            if self.overview && ui.small_button("Весь мир").clicked() {
                                fit_world = true;
                            }
                            ui.label("Масштаб");
                            ui.add(
                                egui::Slider::new(
                                    &mut self.zoom,
                                    (if self.overview { 1.0 / 64.0 } else { 0.5 })..=8.0,
                                )
                                .logarithmic(true)
                                .show_value(false),
                            );
                            for (label, value) in
                                [("50%", 0.5), ("100%", 1.0), ("200%", 2.0), ("400%", 4.0)]
                            {
                                if ui.small_button(label).clicked() {
                                    self.zoom = value;
                                }
                            }
                            if ui.small_button("К игроку").clicked() {
                                actions.push(Action::ToPlayer);
                            }
                        });
                        self.area = ui.available_rect_before_wrap();
                        ui.painter().set(
                            header_background,
                            egui::Shape::rect_filled(
                                egui::Rect::from_min_max(
                                    egui::pos2(ui.max_rect().left(), header_top),
                                    egui::pos2(ui.max_rect().right(), self.area.top()),
                                ),
                                0,
                                ui.visuals().panel_fill,
                            ),
                        );
                        self.scene_hovered = self.area.contains(
                            ui.input(|i| i.pointer.hover_pos())
                                .unwrap_or(egui::pos2(-1.0, -1.0)),
                        );
                        let response = ui.allocate_rect(
                            self.area,
                            if self.overview {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        if fit_world {
                            let unit = viewport_layout(size, dpi, self.area, 1.0).scale;
                            self.zoom = (self.area.width() / strata_native::terrain::WIDTH as f32)
                                .min(self.area.height() / strata_native::terrain::HEIGHT as f32)
                                / unit;
                            self.zoom = self.zoom.clamp(1.0 / 64.0, 8.0);
                            app.sim.camera = [
                                strata_native::terrain::WIDTH as f32 / 2.0 - 200.0,
                                strata_native::terrain::HEIGHT as f32 / 2.0 - 150.0,
                            ];
                        }
                        let layout = viewport_layout(size, dpi, self.area, self.zoom);
                        let image = egui::Rect::from_min_size(
                            egui::pos2(layout.viewport.x, layout.viewport.y),
                            egui::vec2(layout.viewport.w, layout.viewport.h),
                        );
                        if self.overview {
                            if !app.editor.waiting {
                                let key = (app.sim.tick, app.editor.map_revision());
                                if self.map.as_ref().is_none_or(|m| m.key != key) {
                                    self.map = Some(crate::studio_map::MapView::new(app));
                                }
                                self.map.as_mut().unwrap().draw(ui, app, &layout, self.area);
                            }
                            if response.double_clicked() && !blocked && !app.editor.waiting {
                                if let Some(p) = response.interact_pointer_pos() {
                                    let world = layout.world([p.x, p.y], app.sim.camera);
                                    if world[0] < 0.0
                                        || world[1] < 0.0
                                        || world[0] >= strata_native::terrain::WIDTH as f32
                                        || world[1] >= strata_native::terrain::HEIGHT as f32
                                    {
                                        self.layout = Some(layout);
                                        return;
                                    }
                                    app.sim.camera = [world[0] - 200.0, world[1] - 150.0];
                                    self.overview = false;
                                    self.zoom = self.detail_zoom;
                                    self.map = None;
                                    app.input = Default::default();
                                    app.pan = None;
                                    // Recompute next frame; do not reuse overview picking for paint.
                                }
                            }
                        } else {
                            // Mask the letterbox with UI geometry; the scene is drawn directly on the same GPU target.
                            let painter = ui.painter().with_clip_rect(self.area);
                            for region in [
                                egui::Rect::from_min_max(
                                    self.area.min,
                                    egui::pos2(self.area.max.x, image.min.y.max(self.area.min.y)),
                                ),
                                egui::Rect::from_min_max(
                                    egui::pos2(self.area.min.x, image.max.y.min(self.area.max.y)),
                                    self.area.max,
                                ),
                                egui::Rect::from_min_max(
                                    self.area.min,
                                    egui::pos2(image.min.x.max(self.area.min.x), self.area.max.y),
                                ),
                                egui::Rect::from_min_max(
                                    egui::pos2(image.max.x.min(self.area.max.x), self.area.min.y),
                                    self.area.max,
                                ),
                            ] {
                                if region.is_positive() {
                                    painter.rect_filled(region, 0, Color32::from_rgb(10, 14, 20));
                                }
                            }
                            painter.rect_stroke(
                                self.area.shrink(0.5),
                                0,
                                egui::Stroke::new(1.0, Color32::from_rgb(60, 71, 84)),
                                egui::StrokeKind::Inside,
                            );
                            if app.editor.grid {
                                let scale = layout.scale;
                                let camera = strata_native::camera::origin(app.sim.camera);
                                let color = Color32::from_white_alpha(24);
                                for n in 0..=50 {
                                    let x = layout.viewport.x
                                        + (n as f32 * 8.0 - camera[0].rem_euclid(8.0)) * scale;
                                    painter.line_segment(
                                        [
                                            egui::pos2(x, self.area.min.y),
                                            egui::pos2(x, self.area.max.y),
                                        ],
                                        egui::Stroke::new(1.0, color),
                                    );
                                }
                                for n in 0..=38 {
                                    let y = layout.viewport.y
                                        + (n as f32 * 8.0 - camera[1].rem_euclid(8.0)) * scale;
                                    painter.line_segment(
                                        [
                                            egui::pos2(self.area.min.x, y),
                                            egui::pos2(self.area.max.x, y),
                                        ],
                                        egui::Stroke::new(1.0, color),
                                    );
                                }
                            }
                            if let Some(p) = ui
                                .input(|i| i.pointer.hover_pos())
                                .filter(|p| self.area.contains(*p) && image.contains(*p))
                            {
                                if self.mode == Mode::Terrain
                                    && editable
                                    && app.editor.tool == MapTool::Sample
                                {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                                    let world = layout.world([p.x, p.y], app.sim.camera);
                                    let name = app.editor.sampled_material(&app.sim, world).map_or(
                                        "Нет материала".to_owned(),
                                        |id| {
                                            strata_native::catalog::get()
                                                .definition(id)
                                                .name.clone()
                                        },
                                    );
                                    painter.text(
                                        p + egui::vec2(14.0, 14.0),
                                        egui::Align2::LEFT_TOP,
                                        name,
                                        egui::FontId::proportional(13.0),
                                        Color32::from_rgb(255, 220, 120),
                                    );
                                }
                                if self.mode == Mode::Terrain
                                    && editable
                                    && matches!(
                                        app.editor.tool,
                                        MapTool::Brush | MapTool::Noise | MapTool::Environment
                                    )
                                {
                                    let color = if app.editor.material == 0 {
                                        Color32::from_rgb(235, 110, 100)
                                    } else {
                                        Color32::from_rgb(105, 215, 189)
                                    };
                                    let world =
                                        layout.world([p.x, p.y], app.sim.camera).map(f32::floor);
                                    if app.editor.tool == MapTool::Noise || app.editor.noisy_brush() {
                                        let r = app.editor.radius as i32;
                                        let step = ((r * 2) / 16).max(1) as usize;
                                        for dy in (-r..=r).step_by(step) {
                                            for dx in (-r..=r).step_by(step) {
                                                let q = [world[0] as i32 + dx, world[1] as i32 + dy];
                                                let weight = strata_native::engine::brush_noise::NoiseBrush::weight([dx,dy], app.editor.radius, app.editor.shape == BrushShape::Square);
                                                if weight > 0.0 && app.editor.noise.paints(q, weight) {
                                                    let a = layout.point(q.map(|v| v as f32), app.sim.camera);
                                                    painter.rect_filled(egui::Rect::from_min_size(egui::pos2(a[0],a[1]), egui::vec2(layout.scale,layout.scale)),0,color.gamma_multiply(0.45));
                                                }
                                            }
                                        }
                                    }
                                    if app.editor.shape == BrushShape::Square && app.editor.tool != MapTool::Environment
                                    {
                                        let r = app.editor.radius as f32;
                                        let lo = layout
                                            .point([world[0] - r, world[1] - r], app.sim.camera);
                                        let hi = layout.point(
                                            [world[0] + r + 1.0, world[1] + r + 1.0],
                                            app.sim.camera,
                                        );
                                        painter.rect_stroke(
                                            egui::Rect::from_min_max(
                                                egui::pos2(lo[0], lo[1]),
                                                egui::pos2(hi[0], hi[1]),
                                            ),
                                            0,
                                            egui::Stroke::new(1.0, color),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else {
                                        let centre = layout.point(
                                            [world[0] + 0.5, world[1] + 0.5],
                                            app.sim.camera,
                                        );
                                        painter.circle_stroke(
                                            egui::pos2(centre[0], centre[1]),
                                            (if app.editor.tool == MapTool::Environment {
                                                app.editor.environment_radius as f32 + 0.5
                                            } else {
                                                app.editor.radius as f32 + 0.5
                                            }) * layout.scale,
                                            egui::Stroke::new(1.0, color),
                                        );
                                    }
                                }
                            }
                        }
                        if !self.overview
                            && self.mode == Mode::Terrain
                            && app.editor.tool == MapTool::Rectangle
                        {
                            if let Some((a, b)) = app.editor.stroke_bounds() {
                                let lo = [a[0].min(b[0]) as f32, a[1].min(b[1]) as f32];
                                let hi = [(a[0].max(b[0]) + 1) as f32, (a[1].max(b[1]) + 1) as f32];
                                let lo = layout.point(lo, app.sim.camera);
                                let hi = layout.point(hi, app.sim.camera);
                                let rect = egui::Rect::from_min_max(
                                    egui::pos2(lo[0], lo[1]),
                                    egui::pos2(hi[0], hi[1]),
                                );
                                let painter =
                                    ui.painter().with_clip_rect(self.area.intersect(image));
                                let color = if app.editor.material == 0 {
                                    Color32::from_rgb(235, 110, 100)
                                } else {
                                    Color32::from_rgb(105, 215, 189)
                                };
                                painter.rect_filled(rect, 0, color.gamma_multiply(0.18));
                                painter.rect_stroke(
                                    rect,
                                    0,
                                    egui::Stroke::new(1.0, color),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }
                        if !self.overview {
                            let painter = ui.painter().with_clip_rect(self.area.intersect(image));
                            crate::studio_scene::outline(self, app, &layout, &painter);
                            crate::studio_group::draw(self, app, &layout, &painter);
                            if self.mode == Mode::Far {
                                self.far.draw(app, &layout, &painter);
                            }
                            if self.mode == Mode::Terrain {
                                crate::studio_environment::draw(app, &layout, &painter);
                            }
                            crate::studio_gizmo::draw(self, app, &layout, &painter);
                        }
                        self.layout = Some(if old_overview && !self.overview {
                            viewport_layout(size, dpi, self.area, self.zoom)
                        } else {
                            layout
                        });
                    }
                });
            if let Some(MapRequest::Confirm(_)) = &app.map_request {
                egui::Window::new("Несохранённая карта")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(&ctx, |ui| {
                        ui.label("Сохранить изменения карты перед продолжением?");
                        ui.horizontal(|ui| {
                            for (label, choice) in [
                                ("Сохранить", DraftChoice::Save),
                                ("Не сохранять", DraftChoice::Discard),
                                ("Отмена", DraftChoice::Cancel),
                            ] {
                                if ui.button(label).clicked() {
                                    actions.push(Action::Draft(choice));
                                }
                            }
                        });
                    });
            }
            if self.pending_map.is_some() {
                egui::Window::new("Несохранённые ресурсы")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(&ctx, |ui| {
                        ui.label("Сохранить черновики материалов и объектов?");
                        ui.horizontal(|ui| {
                            if ui.button("Сохранить").clicked() {
                                let a = !self.drawing_dirty || self.save_object();
                                let b = !self.material_dirty || self.save_material();
                                if a && b {
                                    map_action = self.pending_map.take();
                                }
                            }
                            if ui.button("Не сохранять").clicked() {
                                self.drawing_dirty = false;
                                self.material_dirty = false;
                                map_action = self.pending_map.take();
                            }
                            if ui.button("Отмена").clicked() {
                                self.pending_map = None;
                            }
                        });
                    });
            }
        });
        if std::mem::take(&mut self.save_material_requested) {
            self.save_material();
        }
        if std::mem::take(&mut self.material_reload) {
            if let Some(previous) = self.material_before.take() {
                app.sim.physics.refresh_material_properties(&previous);
            }
            for c in app.sim.world.chunks.values_mut() {
                c.dirty = true;
                for revision in &mut c.collision_revision {
                    *revision = revision.wrapping_add(1);
                }
            }
            app.sim.world.phase_revision = app.sim.world.phase_revision.wrapping_add(1);
            app.preview_pending = true;
        }
        if std::mem::take(&mut self.save_object_requested) {
            let saved = self.save_object();
            if std::mem::take(&mut self.place_object_requested) && saved {
                if let Some(i) = self.objects.iter().position(|o| o.id == self.drawing.id) {
                    self.custom = Some(i);
                    self.actor = None;
                    self.mode = Mode::Scene;
                    app.editor.tool = MapTool::Place;
                }
            }
        }
        if self.zoom != old_zoom && self.overview == old_overview && !fit_world {
            if let (Some((old, scale)), Some(new)) = (old_layout, self.layout.as_ref()) {
                let mouse = ctx
                    .input(|i| i.pointer.hover_pos())
                    .filter(|p| self.area.contains(*p))
                    .unwrap_or(self.area.center());
                let anchor = [
                    mouse.x.clamp(self.area.min.x, self.area.max.x),
                    mouse.y.clamp(self.area.min.y, self.area.max.y),
                ];
                let camera = strata_native::camera::origin(app.sim.camera);
                app.sim.camera = [
                    camera[0] + (anchor[0] - old.x) / scale
                        - (anchor[0] - new.viewport.x) / new.scale,
                    camera[1] + (anchor[1] - old.y) / scale
                        - (anchor[1] - new.viewport.y) / new.scale,
                ];
            }
        }
        if let (Some(input), Some(window)) = (&mut self.input, app.window.as_deref()) {
            input.handle_platform_output(window, output.platform_output);
        }
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        let r = app.renderer.as_mut().unwrap();
        r.editor_gui.as_mut().unwrap().prepare(
            &r.device,
            &r.queue,
            size,
            output.pixels_per_point,
            output.textures_delta,
            meshes,
        );
        (actions, map_action)
    }
    fn tools(&mut self, ui: &mut Ui, app: &mut App, actions: &mut Vec<Action>) {
        match self.mode {
            Mode::Far => self.far.left(ui, app),
            Mode::Terrain => {
                for (tool, label) in [
                    (MapTool::Brush, "Кисть · B"),
                    (MapTool::Noise, "Шум границ · N"),
                    (MapTool::Rectangle, "Область · R"),
                    (MapTool::Sample, "Пипетка · I"),
                    (MapTool::Environment, "Окружение · O"),
                ] {
                    if ui
                        .selectable_label(app.editor.tool == tool, label)
                        .clicked()
                    {
                        actions.push(Action::Tool(tool));
                    }
                }
                ui.separator();
                if app.editor.tool == MapTool::Environment {
                    crate::studio_environment::tools(ui, app);
                    return;
                }
                if app.editor.tool == MapTool::Noise {
                    ui.label("Перемешивает существующие материалы и пустоту у границ. Выбор материала не нужен.");
                    return;
                }
                ui.strong(format!(
                    "Материал: {}",
                    strata_native::catalog::get()
                        .definition(app.editor.material)
                        .name
                ));
                for &id in &strata_native::catalog::get().palette {
                    let catalog_lease = strata_native::catalog::get();
                    let d = catalog_lease.definition(id);
                    let color = if id == 255 {
                        d.water_color.unwrap_or([31, 107, 145])
                    } else {
                        d.color
                    };
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().rect_filled(
                            rect,
                            2,
                            Color32::from_rgb(color[0], color[1], color[2]),
                        );
                        if ui
                            .selectable_label(app.editor.material == id, &d.name)
                            .clicked()
                        {
                            actions.push(Action::Material(id));
                        }
                    });
                }
            }
            Mode::Scene | Mode::Decoration => {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(app.editor.tool == MapTool::Place, "Расставить")
                        .clicked()
                    {
                        app.editor.tool = MapTool::Place;
                        app.editor.selected = None;
                        self.selected_actor = None;
                    }
                    if ui
                        .selectable_label(app.editor.tool == MapTool::Select, "Выбрать")
                        .clicked()
                    {
                        app.editor.tool = MapTool::Select;
                        self.actor = None;
                        self.custom = None;
                    }
                });
                ui.text_edit_singleline(&mut self.search);
                if self.mode == Mode::Scene {
                    ui.label("Персонажи и животные");
                    for kind in [
                        Kind::Kikimora,
                        Kind::Leshy,
                        Kind::Poludnitsa,
                        Kind::Wolf,
                        Kind::Fox,
                        Kind::Hare,
                        Kind::Raven,
                        Kind::Magpie,
                    ] {
                        let name =
                            &strata_native::game_data::initial().actors[kind as usize + 1].id;
                        if (name.contains(&self.search)
                            || actor_name(kind)
                                .to_lowercase()
                                .contains(&self.search.to_lowercase()))
                            && ui
                                .selectable_label(self.actor == Some(kind), actor_name(kind))
                                .clicked()
                        {
                            self.actor = Some(kind);
                            self.custom = None;
                            self.selected_actor = None;
                            app.editor.selected = None;
                            app.editor.tool = MapTool::Place;
                        }
                    }
                    ui.separator();
                    ui.label("Предметы");
                } else {
                    ui.label("Природа и декорации");
                }
                let presets = &strata_native::catalog::get().presets;
                for (index, preset) in presets.iter().enumerate() {
                    if (preset.generator.plant()
                        || matches!(preset.generator, Asset::Boulder | Asset::Cliff))
                        == (self.mode == Mode::Decoration)
                        && preset
                            .name
                            .to_lowercase()
                            .contains(&self.search.to_lowercase())
                    {
                        if ui
                            .selectable_label(
                                self.actor.is_none()
                                    && self.custom.is_none()
                                    && app.editor.spec.preset_id.as_deref() == Some(&preset.id),
                                &preset.name,
                            )
                            .clicked()
                        {
                            actions.push(Action::Preset(index as u16));
                            self.selected_actor = None;
                            self.actor = None;
                            self.custom = None;
                        }
                    }
                }
                ui.separator();
                ui.label("Нарисованные объекты");
                for (i, asset) in self.objects.iter().enumerate() {
                    if asset
                        .name
                        .to_lowercase()
                        .contains(&self.search.to_lowercase())
                        && ui
                            .selectable_label(self.custom == Some(i), &asset.name)
                            .clicked()
                    {
                        self.custom = Some(i);
                        self.actor = None;
                        self.selected_actor = None;
                        app.editor.selected = None;
                        app.editor.tool = MapTool::Place;
                    }
                }
            }
            Mode::Material => {
                ui.label("Материалы");
                ui.text_edit_singleline(&mut self.search);
                for material in &self.materials {
                    if material
                        .definition
                        .name
                        .to_lowercase()
                        .contains(&self.search.to_lowercase())
                        && ui
                            .selectable_label(
                                !self.material_is_new
                                    && self.material.definition.id == material.definition.id,
                                &material.definition.name,
                            )
                            .clicked()
                    {
                        if self.material_dirty {
                            self.message="Сохраните, сбросьте или создайте материал на основе текущего черновика".into();
                        } else {
                            self.material = material.clone();
                            self.material_is_new = false;
                        }
                    }
                }
                ui.separator();
                if ui.button("Создать на основе").on_hover_text("Скопировать текущие параметры в новый самостоятельный материал. Связи с выбранным материалом не будет.").clicked() {self.copy_material();}
                if ui.button("Сохранить материал").clicked() {
                    self.save_material_requested = true;
                }
                if ui.button("Сбросить черновик").clicked() {
                    if let Some(saved) = self
                        .materials
                        .iter()
                        .find(|v| v.definition.id == self.material.definition.id)
                    {
                        self.material = saved.clone();
                        self.material_is_new = false;
                        self.material_dirty = false;
                    }
                }
            }
            Mode::Drawing => {
                for (pen, label) in [
                    (Pen::Pencil, "Карандаш"),
                    (Pen::Eraser, "Ластик"),
                    (Pen::Fill, "Заливка"),
                ] {
                    ui.selectable_value(&mut self.pen, pen, label);
                }
                ui.color_edit_button_srgb(&mut self.color);
                ui.separator();
                ui.label("Материал пикселей");
                for id in [2, 8, 14, 15, 16, 21] {
                    if ui
                        .selectable_label(
                            self.pixel_material == id,
                            &strata_native::catalog::get().definition(id).name,
                        )
                        .clicked()
                    {
                        self.pixel_material = id;
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("Отменить"))
                        .clicked()
                    {
                        self.redo.push(self.drawing.clone());
                        self.drawing = self.undo.pop().unwrap();
                        self.touch();
                    }
                    if ui
                        .add_enabled(!self.redo.is_empty(), egui::Button::new("Повторить"))
                        .clicked()
                    {
                        self.undo.push(self.drawing.clone());
                        self.drawing = self.redo.pop().unwrap();
                        self.touch();
                    }
                });
                if ui.button("Сохранить объект").clicked() {
                    self.save_object_requested = true;
                }
                if ui.button("Новый холст").clicked() {
                    self.record();
                    self.drawing = Default::default();
                    self.drawing.id = format!("object_{}", self.objects.len() + 1);
                    self.touch();
                }
                ui.separator();
                ui.label("Общая библиотека");
                for i in 0..self.objects.len() {
                    if ui.button(&self.objects[i].name).clicked() {
                        if !self.drawing_dirty {
                            self.drawing = self.objects[i].clone();
                            self.texture_dirty = true;
                            self.undo.clear();
                            self.redo.clear();
                        } else {
                            self.message = "Сохраните текущий объект или отмените изменения".into();
                        }
                    }
                }
            }
        }
        if matches!(self.mode, Mode::Scene | Mode::Terrain | Mode::Decoration) {
            ui.separator();
            ui.checkbox(&mut app.editor.grid, "Сетка 8 px");
            ui.checkbox(&mut app.editor.snap, "Привязка");
            ui.small(if app.editor.paused {
                "Редактирование: без затенения"
            } else {
                "Тест: игровое освещение"
            });
            ui.checkbox(&mut app.sim.night, "Ночь");
            ui.checkbox(&mut app.sim.weather.enabled, "Осадки");
            ui.small("Колесо — масштаб\nПКМ / СКМ — перемещение");
        }
    }
    fn inspector(&mut self, ui: &mut Ui, app: &mut App, actions: &mut Vec<Action>) {
        match self.mode {
            Mode::Far => self.far.inspector(ui, app),
            Mode::Terrain => {
                if app.editor.tool == MapTool::Environment {
                    crate::studio_environment::inspector(ui, app);
                    return;
                }
                if app.editor.tool == MapTool::Sample {
                    ui.strong("Пипетка материала");
                    ui.label("ЛКМ — выбрать материал и вернуться к кисти. Пустое место не меняет выбор. Esc — отмена.");
                }
                ui.label("Радиус кисти");
                ui.add(egui::Slider::new(&mut app.editor.radius, 1..=48).suffix(" px"));
                ui.label("Форма кисти");
                let mut shape = app.editor.shape;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut shape, BrushShape::Circle, "Круглая");
                    ui.selectable_value(&mut shape, BrushShape::Square, "Квадратная");
                    ui.selectable_value(&mut shape, BrushShape::Noise, "Шумовая");
                });
                if shape != app.editor.shape {
                    actions.push(Action::BrushShape(shape));
                }
                if app.editor.tool == MapTool::Noise || app.editor.noisy_brush() {
                    ui.add(
                        egui::Slider::new(&mut app.editor.noise.scale, 2.0..=32.0)
                            .text("Масштаб шума")
                            .suffix(" px"),
                    );
                    if app.editor.tool == MapTool::Noise {
                        ui.add(
                            egui::Slider::new(&mut app.editor.noise.strength, 0.0..=12.0)
                                .text("Сила ряби")
                                .suffix(" px"),
                        );
                        ui.small(
                            "Искажает только выбранные слои. Центр кисти действует сильнее краёв.",
                        );
                    } else {
                        ui.add(
                            egui::Slider::new(&mut app.editor.noise.density, 0.05..=1.0)
                                .text("Заполнение"),
                        );
                    }
                    if ui.button("Другой узор").clicked() {
                        app.editor.end(&mut app.sim);
                        app.editor.noise.seed = app.editor.noise.seed.wrapping_add(0x9e3779b9);
                    }
                    ui.small("Esc — отменить текущий жест. Cmd/Ctrl+Z — отменить завершённый.");
                }
                ui.separator();
                ui.strong("Что изменяет инструмент");
                let mut layer = app.editor.terrain_layer();
                for (value, name) in [
                    (
                        strata_native::editor::TerrainLayer::GroundAndBackground,
                        "Грунт и фон",
                    ),
                    (
                        strata_native::editor::TerrainLayer::GroundOnly,
                        "Только грунт",
                    ),
                    (
                        strata_native::editor::TerrainLayer::BackgroundOnly,
                        "Только фон",
                    ),
                ] {
                    ui.radio_value(&mut layer, value, name);
                }
                if layer != app.editor.terrain_layer() {
                    app.editor.end(&mut app.sim);
                    app.editor.set_terrain_layer(layer);
                }
                let erasing = app.editor.material == 0;
                let liquid = !erasing
                    && (app.editor.material == 255
                        || strata_native::catalog::get()
                            .material_profile(app.editor.material)
                            .phase
                            == strata_native::engine::material::Phase::Liquid);
                if app.editor.tool == MapTool::Noise {
                    ui.label("Рябь смещает границы существующего грунта и пустоты, не рисуя выбранный материал.");
                } else if liquid {
                    ui.label(
                        "Жидкость заменит грунт в области рисования. Задний фон останется прежним.",
                    );
                } else {
                    ui.label(match (layer, erasing) {
                    (strata_native::editor::TerrainLayer::GroundAndBackground, true) => "Будут удалены грунт и фон внутри области.",
                    (strata_native::editor::TerrainLayer::GroundAndBackground, false) => "Твёрдый материал создаёт грунт и фон. Жидкости заполняют только игровой слой.",
                    (strata_native::editor::TerrainLayer::GroundOnly, true) => "Грунт будет удалён, фон останется — так можно прокладывать пещеры.",
                    (strata_native::editor::TerrainLayer::GroundOnly, false) => "Изменится только грунт. Фон останется прежним.",
                    (strata_native::editor::TerrainLayer::BackgroundOnly, _) => "Изменится только фон. Коллизия грунта сохранится.",
                });
                }
                if layer == strata_native::editor::TerrainLayer::BackgroundOnly
                    && app.editor.tool != MapTool::Noise
                    && !erasing
                    && !liquid
                    && strata_native::catalog::get()
                        .material_profile(app.editor.material)
                        .phase
                        != strata_native::engine::material::Phase::Solid
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Для рисования фона выберите твёрдый материал.",
                    );
                }
                ui.small("Пустота — удалить выбранный слой · E. Отмена — Cmd/Ctrl+Z");
                ui.collapsing("Атмосфера и туман", |ui| {
                    let mut fog = app.sim.map_metadata.fog.clone();
                    let mut changed = false;
                    for (name, profile) in [("Лес", &mut fog.forest), ("Пещеры", &mut fog.caves)]
                    {
                        ui.label(name);
                        changed |= ui.color_edit_button_srgb(&mut profile.color).changed();
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut profile.rear, 0.0..=0.95)
                                    .text("Задний план"),
                            )
                            .changed();
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut profile.front, 0.0..=0.95)
                                    .text("Передний план"),
                            )
                            .changed();
                    }
                    if ui.button("Сбросить туман").clicked() {
                        fog = Default::default();
                        changed = true;
                    }
                    if changed {
                        app.editor.set_fog(&mut app.sim, fog);
                    }
                });
            }
            Mode::Scene | Mode::Decoration => {
                crate::studio_scene::browser(self, ui, app);
                ui.small("Shift + щелчок — добавить/исключить. Пустое место + ЛКМ — рамка.");
                if self.members.len() > 1 {
                    ui.strong(format!("Выбрано объектов: {}", self.members.len()));
                    ui.label("Переносите группу ручками во вьюпорте или клавишами-стрелками. Shift / сетка — шаг 8 px. Esc отменяет перенос.");
                    ui.small("Поворот, копирование и удаление группы пока не поддерживаются.");
                    if ui.button("Оставить один объект").clicked() {
                        if let Some(target) = crate::studio_scene::selected(self, app) {
                            crate::studio_scene::choose(self, app, target);
                        }
                    }
                    return;
                }
                if let Some(id) = self.selected_actor {
                    if let Some(enemy) = app
                        .sim
                        .enemies
                        .entities
                        .iter()
                        .find(|e| e.id == id)
                        .cloned()
                    {
                        ui.strong(actor_name(enemy.kind));
                        ui.label(format!("ID {id}"));
                        crate::studio_scene::transform_controls(
                            self,
                            ui,
                            app,
                            crate::studio_scene::Target::Actor(id),
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Дублировать").clicked() {
                                actions.push(Action::Duplicate);
                            }
                            if ui.button("Удалить").clicked() {
                                actions.push(Action::Delete);
                            }
                        });
                        return;
                    }
                }
                if app.editor.tool == MapTool::Select && app.editor.selected.is_none() {
                    ui.label("Выберите объект в сцене или списке.");
                    return;
                }
                if let Some(kind) = self.actor {
                    ui.strong(actor_name(kind));
                    ui.label("ЛКМ во вьюпорте — добавить");
                    ui.label(format!("Здоровье: {}", kind.settings().health));
                    return;
                }
                if let Some(i) = self.custom {
                    if let Some(asset) = self.objects.get(i) {
                        ui.strong(&asset.name);
                        ui.label(format!("{} × {} px", asset.width, asset.height));
                        ui.label("ЛКМ — разместить объект");
                        if ui.button("Редактировать рисунок").clicked() {
                            if !self.drawing_dirty {
                                self.drawing = asset.clone();
                                self.texture_dirty = true;
                                self.mode = Mode::Drawing;
                            }
                        }
                    }
                    return;
                }
                if let Some(id) = app.editor.selected {
                    crate::studio_scene::transform_controls(
                        self,
                        ui,
                        app,
                        crate::studio_scene::Target::Prop(id),
                    );
                }
                let spec = &mut app.editor.spec;
                let mut changed = false;
                if spec.custom_raster {
                    ui.label(format!(
                        "Пиксельный объект · {} × {} px",
                        spec.width, spec.height
                    ));
                    ui.small("Размер и рисунок меняются в пиксельном редакторе.");
                } else {
                    ui.label("Seed");
                    changed |= ui.add(egui::DragValue::new(&mut spec.seed)).changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut spec.width, 4..=320).text("Ширина"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut spec.height, 4..=440).text("Высота"))
                        .changed();
                }
                changed |= ui.checkbox(&mut spec.physics_enabled, "Физика").changed();
                changed |= ui.checkbox(&mut spec.destructible, "Разрушение").changed();
                ui.horizontal(|ui| {
                    ui.label("План");
                    for (p, name) in [(-1, "Задний"), (0, "Игрок"), (1, "Передний")]
                    {
                        changed |= ui.selectable_value(&mut spec.plane, p, name).changed();
                    }
                });
                if spec.asset.plant() {
                    changed |= ui.checkbox(&mut spec.bare, "Без листвы").changed();
                }
                if !spec.custom_raster && spec.asset == Asset::Tree {
                    egui::ComboBox::from_id_salt("tree_shape")
                        .selected_text(match spec.shape {
                            1 => "Кривое",
                            2 => "Раздвоенное",
                            3 => "Высокое",
                            _ => "Прямое",
                        })
                        .show_ui(ui, |ui| {
                            for (value, name) in [
                                (0, "Прямое"),
                                (1, "Кривое"),
                                (2, "Раздвоенное"),
                                (3, "Высокое"),
                            ] {
                                changed |=
                                    ui.selectable_value(&mut spec.shape, value, name).changed();
                            }
                        });
                }
                if !spec.custom_raster && matches!(spec.asset, Asset::Boulder | Asset::Cliff) {
                    changed |= ui.checkbox(&mut spec.moss, "Мох").changed();
                }
                changed |= ui
                    .add(egui::Slider::new(&mut spec.glow.intensity, 0.0..=8.0).text("Свечение"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut spec.glow.radius, 1.0..=16.0).text("Радиус света"))
                    .changed();
                changed |= ui.color_edit_button_srgb(&mut spec.glow.color).changed();
                if changed {
                    app.editor.object_dirty = true;
                    app.preview_pending = true;
                }
                if app.editor.selected.is_some() {
                    if ui.button("Применить только свечение").clicked() {
                        actions.push(Action::ApplyGlow);
                    }
                    if ui.button("Применить к выбранному").clicked() {
                        actions.push(Action::Apply);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Дублировать").clicked() {
                            actions.push(Action::Duplicate);
                        }
                        if ui.button("Удалить").clicked() {
                            actions.push(Action::Delete);
                        }
                    });
                    if ui.button("Копировать в пиксельный редактор").clicked()
                    {
                        if let Some(r) = app
                            .editor
                            .selected
                            .and_then(|id| app.sim.physics.props.iter().find(|p| p.id == id))
                            .and_then(strata_native::editor::normalized_preview)
                        {
                            if r.width <= 128 && r.height <= 128 {
                                self.record();
                                self.drawing.width = r.width;
                                self.drawing.height = r.height;
                                self.drawing.cells = r.cells;
                                self.drawing.colors = r.colors;
                                self.drawing.colors.resize(self.drawing.cells.len(), 0);
                                self.touch();
                                self.mode = Mode::Drawing;
                            } else {
                                self.message =
                                    "Для холста поддерживаются объекты до 128 × 128 px".into();
                            }
                        }
                    }
                }
            }
            Mode::Material => {
                let m = &mut self.material;
                let mut changed = false;
                ui.strong(format!("Материал: {}", m.definition.name));
                if self.material_is_new {
                    ui.label("Ключ материала");
                    changed |= ui.text_edit_singleline(&mut m.id).changed();
                }
                ui.label("Название");
                changed |= ui.text_edit_singleline(&mut m.definition.name).changed();
                changed |= ui.color_edit_button_srgb(&mut m.definition.color).changed();
                m.definition.editor_color = (u32::from(m.definition.color[0]) << 16)
                    | (u32::from(m.definition.color[1]) << 8)
                    | u32::from(m.definition.color[2]);
                if m.definition.phase == Some(strata_native::engine::material::Phase::Solid) {
                    ui.separator();
                    use strata_native::cut_texture::{CutTexture, Kind};
                    let mut kind = if m.definition.stone_structure.is_some_and(|p| p.enabled) {
                        Kind::Stone
                    } else {
                        m.definition.cut_texture.kind
                    };
                    let previous_kind = kind;
                    egui::ComboBox::from_id_salt("material-texture-kind")
                        .selected_text(kind.label())
                        .show_ui(ui, |ui| {
                            for k in [Kind::Stone, Kind::Sand, Kind::Gravel, Kind::Inclusions] {
                                ui.selectable_value(&mut kind, k, k.label());
                            }
                        });
                    if previous_kind != kind {
                        m.definition.cut_texture = CutTexture::preset(kind);
                        if let Some(p) = &mut m.definition.stone_structure {
                            p.enabled = kind == Kind::Stone;
                        } else if kind == Kind::Stone {
                            m.definition.stone_structure =
                                Some(strata_native::stone_structure::Profile {
                                    fracture_enabled: false,
                                    ..Default::default()
                                });
                        }
                        changed = true;
                    }
                    let mut texture_enabled = if kind == Kind::Stone {
                        m.definition.stone_structure.is_some_and(|p| p.enabled)
                    } else {
                        m.definition.cut_texture.active()
                    };
                    if ui
                        .checkbox(&mut texture_enabled, "Фактура включена")
                        .changed()
                    {
                        m.definition.cut_texture.kind = kind;
                        m.definition.cut_texture.enabled = Some(texture_enabled);
                        if texture_enabled && m.definition.cut_texture.contrast == 0.0 {
                            m.definition.cut_texture = CutTexture::preset(kind);
                        }
                        if kind == Kind::Stone {
                            m.definition
                                .stone_structure
                                .get_or_insert(strata_native::stone_structure::Profile {
                                    enabled: false,
                                    fracture_enabled: false,
                                    ..Default::default()
                                })
                                .enabled = texture_enabled;
                        }
                        changed = true;
                    }
                    if kind != Kind::Stone {
                        ui.add_enabled_ui(texture_enabled, |ui| {
                            let t = &mut m.definition.cut_texture;
                            let before = *t;
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.scale, 0.02..=1.0)
                                        .text("Мелкость рисунка"),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.contrast, 0.0..=0.6)
                                        .text("Контраст фактуры"),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.relief, 0.0..=2.0)
                                        .text("Рельеф / normal map"),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.coverage, 0.0..=0.8)
                                        .text("Количество зерна / камней"),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.max_size, 2..=7)
                                        .text("Размер камушков, px"),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.cluster_threshold, 0.0..=0.7)
                                        .text("Редкость скоплений"),
                                )
                                .changed();
                            if kind == Kind::Inclusions {
                                changed |= ui
                                    .add(
                                        egui::Slider::new(&mut t.edge_width, 8.0..=48.0)
                                            .text("Полоса у кромки, px"),
                                    )
                                    .changed();
                            }
                            ui.horizontal(|ui| {
                                ui.label("Вариант / seed");
                                changed |= ui
                                    .add(egui::DragValue::new(&mut t.seed).range(0..=65535))
                                    .changed();
                            });
                            if *t != before {
                                t.enabled = Some(true);
                            }
                        });
                    }
                    let mut fracture = m
                        .definition
                        .stone_structure
                        .is_some_and(|p| p.fracture_enabled);
                    if ui
                        .checkbox(&mut fracture, "Разрушение по рисунку камней")
                        .changed()
                    {
                        m.definition
                            .stone_structure
                            .get_or_insert(strata_native::stone_structure::Profile {
                                enabled: false,
                                fracture_enabled: false,
                                ..Default::default()
                            })
                            .fracture_enabled = fracture;
                        changed = true;
                    }
                    ui.small("Разрушение — отдельная настройка. Оно использует геометрию Cellular / Voronoi ниже, даже при другой видимой фактуре. Без галочки — обычное разрушение материала.");
                    egui::CollapsingHeader::new("Геометрия каменного рисунка · Cellular / Voronoi").default_open(kind==Kind::Stone).show(ui, |ui| {
                        if let Some(p)=&mut m.definition.stone_structure {
                            ui.add_enabled_ui(p.enabled||p.fracture_enabled,|ui| {
                                let mut size=p.size();
                                let max_size=(2.0/p.width.max(p.height)).min(2.0);
                                if ui.add(egui::Slider::new(&mut size,0.1..=max_size).text("Размер камней")).changed(){p.size=Some(size);changed=true;}
                                let max_axis=(2.0/size).min(4.0);
                                changed|=ui.add(egui::Slider::new(&mut p.width,0.1..=max_axis).text("Ширина рисунка ×")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.height,0.1..=max_axis).text("Высота рисунка ×")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.rotation,-180.0..=180.0).text("Вращение °")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.rounding,0.0..=1.0).text("Скругление кромок")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.joint_width,0.25..=4.0).text("Ширина прожилок")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.vein_contrast,0.0..=1.0).text("Контраст прожилок")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.vein_depth,0.0..=2.0).text("Глубина прожилок")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.edge_width,8..=48).text("Зона паттерна")).changed();
                                changed|=ui.add(egui::Slider::new(&mut p.joint_strength,0.1..=1.0).text("Прочность швов")).changed();
                                ui.horizontal(|ui|{ui.label("Вариант / seed");changed|=ui.add(egui::DragValue::new(&mut p.seed).range(0..=65535)).changed();});
                                if ui.button("Сбросить настройки паттерна").clicked(){let (enabled,fracture_enabled)=(p.enabled,p.fracture_enabled);*p=strata_native::stone_structure::Profile{enabled,fracture_enabled,..Default::default()};changed=true;}
                            });
                        }
                        ui.small("Прожилки — швы между камнями. Вращение и размер также меняют линии откалывания. Скругление меняет вид кромок.");
                    });
                }
                if !(m.definition.phase == Some(strata_native::engine::material::Phase::Plasma)) {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut m.definition.density, 0.01..=1000.0)
                                .logarithmic(true)
                                .text("Плотность"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut m.definition.friction, 0.0..=2.0).text("Трение"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut m.definition.blast_resistance, 0.0..=1.0)
                                .text("Прочность"),
                        )
                        .changed();
                    changed |= ui
                        .checkbox(&mut m.definition.cohesive, "Сцепление")
                        .changed();
                    changed |= ui.checkbox(&mut m.definition.loose, "Сыпучий").changed();
                    if m.definition.loose {
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut m.definition.slump_depth, 1..=8)
                                    .text("Осыпание"),
                            )
                            .changed();
                    }
                }
                changed |= ui
                    .add(
                        egui::Slider::new(&mut m.definition.glow.intensity, 0.0..=8.0)
                            .text("Свечение"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut m.definition.field_response.magnetic, 0.0..=16.0)
                            .text("Магнитный отклик"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut m.definition.glow.radius, 1.0..=16.0)
                            .text("Радиус свечения"),
                    )
                    .changed();
                if !(m.definition.phase == Some(strata_native::engine::material::Phase::Plasma)) {
                    ui.label("Цвет свечения");
                    changed |= ui
                        .color_edit_button_srgb(&mut m.definition.glow.color)
                        .changed();
                }
                self.material_dirty |= changed;
                ui.separator();
                ui.small(format!(
                    "Профиль симуляции: {}\nМатериал обновляется после сохранения без перезапуска.",
                    if m.definition.phase == Some(strata_native::engine::material::Phase::Plasma) {
                        "огонь / плазма"
                    } else {
                        m.definition.key.as_str()
                    }
                ));
            }
            Mode::Drawing => {
                let mut changed = false;
                ui.label("ID ресурса");
                changed |= ui.text_edit_singleline(&mut self.drawing.id).changed();
                ui.label("Название");
                changed |= ui.text_edit_singleline(&mut self.drawing.name).changed();
                let mut w = self.drawing.width;
                let mut h = self.drawing.height;
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut w).range(1..=128).prefix("W "));
                    ui.add(egui::DragValue::new(&mut h).range(1..=128).prefix("H "));
                });
                if w != self.drawing.width || h != self.drawing.height {
                    self.record();
                    self.drawing.resize(w, h);
                    self.texture_dirty = true;
                    changed = true;
                }
                changed |= ui.checkbox(&mut self.drawing.physics, "Физика").changed();
                changed |= ui
                    .checkbox(&mut self.drawing.destructible, "Разрушаемый")
                    .changed();
                ui.horizontal(|ui| {
                    for (p, n) in [(-1, "Задний"), (0, "Игрок"), (1, "Передний")]
                    {
                        changed |= ui.selectable_value(&mut self.drawing.plane, p, n).changed();
                    }
                });
                self.drawing_dirty |= changed;
                ui.separator();
                ui.label("Каждый заполненный пиксель содержит выбранный материал и цвет. Прозрачные пиксели не имеют коллизии.");
                if let Some(id) = app.editor.selected {
                    if ui
                        .button(format!("Применить рисунок к объекту #{id}"))
                        .clicked()
                    {
                        let base =
                            app.sim
                                .physics
                                .props
                                .iter()
                                .find(|p| p.id == id)
                                .and_then(|p| {
                                    app.sim.physics.scene.bodies.get(p.handle).map(|b| {
                                        [
                                            b.translation().x * strata_native::physics::PX,
                                            (b.translation().y * strata_native::physics::PX)
                                                + p.size[1] * 0.5,
                                        ]
                                    })
                                });
                        if let Some(base) = base {
                            match self.drawing.raster(base.map(|v| v.round() as i32)) {
                                Ok(r) => {
                                    if app.editor.replace_raster(
                                        &mut app.sim,
                                        r,
                                        self.drawing.physics,
                                        self.drawing.destructible,
                                        self.drawing.plane,
                                    ) {
                                        self.message =
                                            "Рисунок применён к объекту. Изменение можно отменить"
                                                .into();
                                    }
                                }
                                Err(e) => self.message = e.to_string(),
                            }
                        }
                    }
                }
                if ui.button("Разместить на карте").clicked() {
                    self.save_object_requested = true;
                    self.place_object_requested = true;
                }
            }
        }
    }
    fn touch(&mut self) {
        self.drawing_dirty = true;
        self.texture_dirty = true;
    }
    fn record(&mut self) {
        self.undo.push(self.drawing.clone());
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn canvas(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(&self.drawing.name);
            if self.drawing_dirty {
                ui.label("● Не сохранён");
            }
        });
        let pixel = (ui.available_width() / self.drawing.width as f32)
            .min((ui.available_height() - 12.0) / self.drawing.height as f32)
            .floor()
            .clamp(1.0, 24.0);
        let size = egui::vec2(
            self.drawing.width as f32 * pixel,
            self.drawing.height as f32 * pixel,
        );
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        self.canvas_rect = rect;
        let p = ui.painter().with_clip_rect(rect);
        for y in 0..=(size.y / 16.0) as i32 {
            for x in 0..=(size.x / 16.0) as i32 {
                p.rect_filled(
                    egui::Rect::from_min_size(
                        rect.min + egui::vec2(x as f32 * 16.0, y as f32 * 16.0),
                        egui::vec2(16.0, 16.0),
                    ),
                    0,
                    Color32::from_gray(if (x + y) % 2 == 0 { 37 } else { 47 }),
                );
            }
        }
        if self.texture_dirty || self.texture.is_none() {
            let colors = self
                .drawing
                .cells
                .iter()
                .zip(&self.drawing.colors)
                .map(|(&m, &c)| {
                    if m == 0 {
                        Color32::TRANSPARENT
                    } else {
                        Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
                    }
                })
                .collect();
            let image = egui::ColorImage::new([self.drawing.width, self.drawing.height], colors);
            if let Some(t) = &mut self.texture {
                t.set(image, egui::TextureOptions::NEAREST);
            } else {
                self.texture = Some(self.context.load_texture(
                    "object_canvas",
                    image,
                    egui::TextureOptions::NEAREST,
                ));
            }
            self.texture_dirty = false;
        }
        if let Some(t) = &self.texture {
            p.image(
                t.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if pixel >= 5.0 {
            for x in 0..=self.drawing.width {
                let x = rect.min.x + x as f32 * pixel;
                p.line_segment(
                    [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                    egui::Stroke::new(0.5, Color32::from_black_alpha(45)),
                );
            }
            for y in 0..=self.drawing.height {
                let y = rect.min.y + y as f32 * pixel;
                p.line_segment(
                    [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                    egui::Stroke::new(0.5, Color32::from_black_alpha(45)),
                );
            }
        }
        let down = response.is_pointer_button_down_on();
        if down {
            if let Some(point) = response
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
            {
                let at = [
                    ((point.x - rect.min.x) / pixel) as usize,
                    ((point.y - rect.min.y) / pixel) as usize,
                ];
                if !self.stroke {
                    self.record();
                    self.stroke = true;
                    self.last_pixel = None;
                }
                if self.pen != Pen::Fill || self.last_pixel.is_none() {
                    self.paint_pixel(at);
                }
                self.last_pixel = Some(at);
            }
        } else {
            self.stroke = false;
            self.last_pixel = None;
        }
    }
    fn paint_pixel(&mut self, at: [usize; 2]) {
        if at[0] >= self.drawing.width || at[1] >= self.drawing.height {
            return;
        }
        let material = if self.pen == Pen::Eraser {
            0
        } else {
            self.pixel_material
        };
        let color = (u32::from(self.color[0]) << 16)
            | (u32::from(self.color[1]) << 8)
            | u32::from(self.color[2]);
        let color = if material == 0 { 0 } else { color };
        let target = at[1] * self.drawing.width + at[0];
        if self.pen == Pen::Fill {
            let old = (self.drawing.cells[target], self.drawing.colors[target]);
            if old == (material, color) {
                return;
            }
            let mut stack = vec![target];
            while let Some(i) = stack.pop() {
                if if old.0 == 0 {
                    self.drawing.cells[i] != 0
                } else {
                    (self.drawing.cells[i], self.drawing.colors[i]) != old
                } {
                    continue;
                }
                self.drawing.cells[i] = material;
                self.drawing.colors[i] = color;
                let x = i % self.drawing.width;
                let y = i / self.drawing.width;
                if x > 0 {
                    stack.push(i - 1);
                }
                if x + 1 < self.drawing.width {
                    stack.push(i + 1);
                }
                if y > 0 {
                    stack.push(i - self.drawing.width);
                }
                if y + 1 < self.drawing.height {
                    stack.push(i + self.drawing.width);
                }
            }
        } else {
            let start = self.last_pixel.unwrap_or(at);
            let count = start[0]
                .abs_diff(at[0])
                .max(start[1].abs_diff(at[1]))
                .max(1);
            for n in 0..=count {
                let x = (start[0] as f32
                    + (at[0] as f32 - start[0] as f32) * n as f32 / count as f32)
                    .round() as usize;
                let y = (start[1] as f32
                    + (at[1] as f32 - start[1] as f32) * n as f32 / count as f32)
                    .round() as usize;
                let i = y * self.drawing.width + x;
                self.drawing.cells[i] = material;
                self.drawing.colors[i] = color;
            }
        }
        self.touch();
    }
    pub(super) fn material_preview_ready(&self) -> bool {
        let key = crate::material_pattern_preview::Key {
            color: self.material.definition.color,
            pattern: self.material.definition.stone_structure,
            texture: self.material.definition.cut_texture,
        };
        self.material_texture
            .as_ref()
            .is_some_and(|(ready, _)| *ready == key)
    }
    fn material_preview(&mut self, ui: &mut Ui) {
        ui.heading("Предпросмотр материала");
        ui.small("Образец с контрольным освещением");
        ui.label(&self.material.definition.name);
        let key = crate::material_pattern_preview::Key {
            color: self.material.definition.color,
            pattern: self.material.definition.stone_structure,
            texture: self.material.definition.cut_texture,
        };
        if let Some(colors) = self
            .material_preview_worker
            .get_or_insert_with(Default::default)
            .poll(key)
        {
            let image = egui::ColorImage::new([120, 80], colors);
            if let Some((stored, t)) = &mut self.material_texture {
                t.set(image, egui::TextureOptions::NEAREST);
                *stored = key;
            } else {
                self.material_texture = Some((
                    key,
                    self.context.load_texture(
                        "material_preview",
                        image,
                        egui::TextureOptions::NEAREST,
                    ),
                ));
            }
        }
        if self
            .material_texture
            .as_ref()
            .is_none_or(|(stored, _)| *stored != key)
        {
            self.context
                .request_repaint_after(std::time::Duration::from_millis(16));
            ui.small("Обновление образца…");
        }
        let width = ui.available_width().min(480.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(width, width * 2.0 / 3.0), egui::Sense::hover());
        if let Some((_, t)) = &self.material_texture {
            ui.painter().image(
                t.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        ui.label("Сохранение обновляет этот материал. «Создать на основе» копирует параметры в отдельный материал.");
    }
}
pub(super) fn actor_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Kikimora => "Кикимора",
        Kind::Leshy => "Леший",
        Kind::Poludnitsa => "Полудница",
        Kind::Wolf => "Волк",
        Kind::Fox => "Лиса",
        Kind::Hare => "Заяц",
        Kind::Raven => "Ворон",
        Kind::Magpie => "Сорока",
    }
}
pub fn viewport_layout(size: [u32; 2], dpi: f32, area: egui::Rect, zoom: f32) -> Layout {
    let mut layout = Layout::new(size, dpi, true);
    layout.area = Rect::new(area.min.x, area.min.y, area.width(), area.height());
    let fit = ((area.width() * dpi / 400.0).min(area.height() * dpi / 300.0))
        .floor()
        .max(1.0)
        / dpi;
    layout.scale = fit * zoom.clamp(1.0 / 64.0, 8.0);
    layout.viewport = Rect::new(
        area.center().x - 200.0 * layout.scale,
        area.center().y - 150.0 * layout.scale,
        400.0 * layout.scale,
        300.0 * layout.scale,
    );
    layout
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copying_dirty_material_owns_values_and_has_a_distinct_identity() {
        let mut studio = Studio::new(None, None);
        let original = strata_native::catalog::get().definition(2).clone();
        studio.material.definition = original.clone();
        studio.material.definition.color = [120, 45, 67];
        studio.material.definition.density = 90.0;
        studio.material_dirty = true;
        studio.copy_material();
        assert!(studio.material_is_new);
        assert!(studio.material_dirty);
        assert_ne!(studio.material.definition.id, original.id);
        assert_eq!(studio.material.definition.color, [120, 45, 67]);
        assert_eq!(studio.material.definition.density, 90.0);
        assert_eq!(
            strata_native::catalog::get().definition(2).color,
            original.color
        );
    }
    #[test]
    fn fill_treats_all_transparent_pixels_as_one_region() {
        let mut studio = Studio::new(None, None);
        studio.drawing.colors[7] = 0xffffff;
        studio.drawing.colors[15] = 0x892311;
        studio.pen = Pen::Fill;
        studio.pixel_material = 2;
        studio.paint_pixel([0, 0]);
        assert!(studio.drawing.cells.iter().all(|m| *m == 2));
        studio.pen = Pen::Eraser;
        studio.last_pixel = None;
        studio.paint_pixel([3, 3]);
        assert_eq!(studio.drawing.cells[3 * 32 + 3], 0);
        assert_eq!(studio.drawing.colors[3 * 32 + 3], 0);
    }
}
