//! UI and input adapter for the non-physical parallax plane.
use crate::{App, editor_ui::Layout};
use egui::{Color32, Stroke};
use strata_native::{
    editor::{Asset, ObjectSpec},
    engine::profile_brush::{self, Operation},
    far_plan::{FarGround, FarObject, camera_origin},
};
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Place,
    Ground,
}
#[derive(Clone, Copy)]
enum Gesture {
    Move {
        index: usize,
        start: [i32; 2],
        position: [i32; 2],
    },
    Ground {
        last: [i32; 2],
    },
}
struct Preview {
    spec: ObjectSpec,
    raster: strata_native::fracture::Raster,
    texture: egui::TextureHandle,
}
pub struct State {
    tool: Tool,
    selected: Option<usize>,
    spec: ObjectSpec,
    position: [i32; 2],
    operation: Operation,
    radius: i32,
    strength: i32,
    snap_ground: bool,
    follow_ground: bool,
    pub in_scene: bool,
    show_profile: bool,
    gesture: Option<Gesture>,
    revision: u64,
    preview: Option<Preview>,
    last_preview: std::time::Instant,
}
impl State {
    pub fn new() -> Self {
        let mut state = Self {
            tool: Tool::Select,
            selected: None,
            spec: Default::default(),
            position: [0; 2],
            operation: Operation::Set,
            radius: 40,
            strength: 4,
            snap_ground: true,
            follow_ground: true,
            in_scene: false,
            show_profile: true,
            gesture: None,
            revision: u64::MAX,
            preview: None,
            last_preview: std::time::Instant::now(),
        };
        if let Some(p) = strata_native::catalog::get()
            .presets
            .iter()
            .find(|p| p.generator == Asset::Tree)
        {
            state.preset(p);
            state.tool = Tool::Select;
        }
        state
    }
    pub fn reset_document(&mut self) {
        self.selected = None;
        self.gesture = None;
        self.preview = None;
        self.revision = u64::MAX;
    }
    pub fn active(&self) -> bool {
        self.gesture.is_some()
    }
    pub fn choose_select(&mut self) {
        self.tool = Tool::Select;
    }
    pub fn choose_objects(&mut self) {
        self.tool = Tool::Place;
        self.selected = None;
    }
    pub fn choose_ground(&mut self) {
        self.tool = Tool::Ground;
        self.selected = None;
    }
    pub fn clear_selection(&mut self) {
        self.tool = Tool::Select;
        self.selected = None;
    }

    fn sync(&mut self, app: &App) {
        if self.active() && !app.editor.dragging {
            self.gesture = None;
        }
        let rev = app.sim.map_metadata.far_plan.revision;
        if !self.active() && self.revision != rev {
            self.selected = None;
            self.revision = rev;
        }
        if self
            .selected
            .is_some_and(|i| i >= app.sim.map_metadata.far_plan.objects.len())
        {
            self.selected = None;
        }
    }
    fn preset(&mut self, p: &strata_native::catalog::ObjectPreset) {
        self.spec = ObjectSpec {
            asset: p.generator,
            width: p.size[0],
            height: p.size[1],
            seed: self.spec.seed,
            shape: p.shape,
            bare: p.bare,
            moss: p.moss,
            preset_id: Some(p.id.clone()),
            plane: -2,
            physics_enabled: false,
            destructible: false,
            ..Default::default()
        };
        self.selected = None;
        self.tool = Tool::Place;
        self.preview = None;
    }
    fn select(&mut self, app: &App, index: usize) {
        if let Some(o) = app.sim.map_metadata.far_plan.objects.get(index) {
            self.selected = Some(index);
            self.spec = o.spec.clone();
            self.position = o.position;
            self.tool = Tool::Select;
            self.revision = app.sim.map_metadata.far_plan.revision;
        }
    }
    pub fn left(&mut self, ui: &mut egui::Ui, app: &mut App) {
        self.sync(app);
        let previous_tool = self.tool;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tool, Tool::Select, "Выбор");
            ui.selectable_value(&mut self.tool, Tool::Place, "Объекты");
            ui.selectable_value(&mut self.tool, Tool::Ground, "Грунт");
        });
        if previous_tool != self.tool && self.tool != Tool::Select {
            self.selected = None;
        }
        ui.separator();
        if self.tool == Tool::Ground {
            ui.label("Силуэт земли");
            for (op, name) in [
                (Operation::Set, "Высота по курсору"),
                (Operation::Raise, "Поднять"),
                (Operation::Lower, "Опустить"),
                (Operation::Smooth, "Сгладить"),
            ] {
                ui.selectable_value(&mut self.operation, op, name);
            }
            ui.add(egui::Slider::new(&mut self.radius, 8..=160).text("Радиус"));
            if matches!(self.operation, Operation::Raise | Operation::Lower) {
                ui.add(egui::Slider::new(&mut self.strength, 1..=24).text("Сила"));
            }
            ui.checkbox(&mut self.follow_ground, "Объекты следуют за землёй");
            ui.small("ЛКМ — провести кистью. Редактируется профиль поверхности, без пещер.");
            ui.small("Текстуры обновляются после отпускания ЛКМ; во время жеста виден контур.");
        } else {
            ui.label("Фоновые декорации");
            for p in &strata_native::catalog::get().presets {
                if p.generator.plant() || matches!(p.generator, Asset::Boulder | Asset::Cliff) {
                    if ui
                        .selectable_label(
                            self.tool == Tool::Place
                                && self.spec.preset_id.as_deref() == Some(&p.id),
                            &p.name,
                        )
                        .clicked()
                    {
                        self.preset(p);
                    }
                }
            }
            ui.checkbox(&mut self.snap_ground, "Привязать к земле");
            ui.checkbox(&mut app.editor.snap, "Шаг перемещения 8 px");
            ui.small("Выбор: щелчок по объекту, затем перетащить. Объекты: ЛКМ — разместить.");
        }
        ui.separator();
        ui.checkbox(&mut self.in_scene, "Предпросмотр в общей сцене");
        ui.checkbox(&mut self.show_profile, "Показать профиль земли");
        ui.small("Слой ×0.78 · без коллизий и физики\nP — объекты · V — выбор · B — грунт\nКолесо — масштаб, ПКМ/СКМ — камера\nEsc — отменить жест · F — к объекту");
        ui.separator();
        if ui.button("Очистить дальний слой").clicked() && app.editor.begin_far_edit(&mut app.sim)
        {
            let plan = &mut app.sim.map_metadata.far_plan;
            plan.objects.clear();
            plan.generated = true;
            plan.ground = Some(FarGround {
                points: vec![
                    [0, strata_native::terrain::HEIGHT],
                    [
                        strata_native::terrain::WIDTH,
                        strata_native::terrain::HEIGHT,
                    ],
                ],
            });
            app.editor.far_changed();
            self.commit(app);
            self.selected = None;
        }
    }
    pub fn inspector(&mut self, ui: &mut egui::Ui, app: &mut App) {
        self.sync(app);
        ui.strong("Объекты дальнего фона");
        let count = app.sim.map_metadata.far_plan.objects.len();
        egui::ScrollArea::vertical()
            .id_salt("far_objects")
            .max_height(180.0)
            .show_rows(ui, 22.0, count, |ui, range| {
                for i in range {
                    let o = &app.sim.map_metadata.far_plan.objects[i];
                    if ui
                        .selectable_label(
                            self.selected == Some(i),
                            format!("#{} · {}", i + 1, o.spec.asset.label()),
                        )
                        .clicked()
                    {
                        self.select(app, i);
                    }
                }
            });
        ui.small(format!(
            "Всего: {count}. Координаты — пиксели дальнего слоя."
        ));
        ui.separator();
        if self.tool == Tool::Ground {
            ui.label("Кисть меняет высоту поверхности. Подъёмы и впадины сохраняются в карте; один жест — один Undo.");
            return;
        }
        ui.label(if self.selected.is_some() {
            "Параметры выбранного объекта"
        } else {
            "Параметры размещения"
        });
        if self.selected.is_some() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut self.position[0])
                        .prefix("X ")
                        .range(0..=strata_native::terrain::WIDTH),
                );
                ui.add(
                    egui::DragValue::new(&mut self.position[1])
                        .prefix("Y ")
                        .range(0..=strata_native::terrain::HEIGHT),
                );
            });
        }
        ui.label("Seed");
        ui.add(egui::DragValue::new(&mut self.spec.seed));
        ui.add(egui::Slider::new(&mut self.spec.width, 16..=320).text("Ширина"));
        ui.add(egui::Slider::new(&mut self.spec.height, 16..=440).text("Высота"));
        if self.spec.asset.plant() {
            ui.checkbox(&mut self.spec.bare, "Без листвы");
        }
        if self.spec.asset == Asset::Tree {
            egui::ComboBox::from_id_salt("far_tree_shape")
                .selected_text(
                    ["Прямое", "Кривое", "Раздвоенное", "Высокое"][self.spec.shape.min(3) as usize],
                )
                .show_ui(ui, |ui| {
                    for (i, name) in ["Прямое", "Кривое", "Раздвоенное", "Высокое"]
                        .iter()
                        .enumerate()
                    {
                        ui.selectable_value(&mut self.spec.shape, i as u8, *name);
                    }
                });
        }
        if matches!(self.spec.asset, Asset::Boulder | Asset::Cliff) {
            ui.checkbox(&mut self.spec.moss, "Мох");
        }
        if let Some(i) = self.selected {
            if ui.button("Применить к выбранному").clicked()
                && i < count
                && app.editor.begin_far_edit(&mut app.sim)
            {
                app.sim.map_metadata.far_plan.objects[i] = FarObject {
                    position: self.position,
                    spec: self.normalized_spec(),
                };
                app.editor.far_changed();
                self.commit(app);
                self.preview = None;
            }
            ui.horizontal(|ui| {
                if ui.button("К объекту · F").clicked() {
                    self.focus(app);
                }
                if ui.button("На землю").clicked() {
                    self.to_ground(app);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Дублировать").clicked() {
                    self.duplicate(app);
                }
                if ui.button("Удалить").clicked() {
                    self.delete(app);
                }
            });
        } else {
            ui.small("Выберите объект в сцене/списке или разместите новый.");
        }
    }
    fn normalized_spec(&self) -> ObjectSpec {
        let mut s = self.spec.clone();
        s.plane = -2;
        s.physics_enabled = false;
        s.destructible = false;
        s.custom_raster = false;
        s
    }
    fn commit(&mut self, app: &mut App) {
        app.editor.end(&mut app.sim);
        self.revision = app.sim.map_metadata.far_plan.revision;
    }
    fn on_ground(&self, app: &App, mut p: [i32; 2]) -> [i32; 2] {
        if self.snap_ground {
            if let Some(y) = app
                .sim
                .map_metadata
                .far_plan
                .ground
                .as_ref()
                .and_then(|g| g.height(p[0]))
                .filter(|y| *y < strata_native::terrain::HEIGHT)
            {
                p[1] = y + 1;
            }
        }
        p
    }
    pub fn focus(&self, app: &mut App) {
        if let Some(o) = self
            .selected
            .and_then(|i| app.sim.map_metadata.far_plan.objects.get(i))
        {
            app.sim.camera = [
                (o.position[0] as f32 - 200.0) / strata_native::far_plan::PARALLAX,
                (o.position[1] as f32 - o.spec.height as f32 * 0.5 - 150.0)
                    / strata_native::far_plan::PARALLAX,
            ];
            app.clamp_editor_camera();
        }
    }
    pub fn delete(&mut self, app: &mut App) {
        if let Some(i) = self.selected {
            if i < app.sim.map_metadata.far_plan.objects.len()
                && app.editor.begin_far_edit(&mut app.sim)
            {
                app.sim.map_metadata.far_plan.objects.remove(i);
                app.editor.far_changed();
                self.commit(app);
                self.selected = None;
                self.preview = None;
            }
        }
    }
    pub fn duplicate(&mut self, app: &mut App) {
        if let Some(mut o) = self
            .selected
            .and_then(|i| app.sim.map_metadata.far_plan.objects.get(i))
            .cloned()
        {
            if app.sim.map_metadata.far_plan.objects.len() >= 2048 {
                return;
            }
            o.position[0] += 16;
            if app.editor.begin_far_edit(&mut app.sim) {
                app.sim.map_metadata.far_plan.objects.push(o);
                app.editor.far_changed();
                self.commit(app);
                self.select(app, app.sim.map_metadata.far_plan.objects.len() - 1);
            }
        }
    }
    fn to_ground(&mut self, app: &mut App) {
        if let Some(i) = self.selected {
            if let Some(o) = app.sim.map_metadata.far_plan.objects.get(i) {
                if let Some(y) = app
                    .sim
                    .map_metadata
                    .far_plan
                    .ground
                    .as_ref()
                    .and_then(|g| g.height(o.position[0]))
                    .filter(|y| *y < strata_native::terrain::HEIGHT)
                {
                    if app.editor.begin_far_edit(&mut app.sim) {
                        app.sim.map_metadata.far_plan.objects[i].position[1] = y + 1;
                        app.editor.far_changed();
                        self.commit(app);
                        self.select(app, i);
                    }
                }
            }
        }
    }
    fn pick(&self, app: &App, p: [i32; 2]) -> Option<usize> {
        for (i, o) in app
            .sim
            .map_metadata
            .far_plan
            .objects
            .iter()
            .enumerate()
            .rev()
        {
            if (p[0] - o.position[0]).abs() > o.spec.width as i32 + 64
                || p[1] > o.position[1] + 24
                || p[1] < o.position[1] - o.spec.height as i32 - 128
            {
                continue;
            }
            if let Some(r) = o.spec.raster(o.position) {
                let x = p[0] - r.origin[0];
                let y = p[1] - r.origin[1];
                if x >= 0
                    && y >= 0
                    && (x as usize) < r.width
                    && (y as usize) < r.height
                    && r.cells[y as usize * r.width + x as usize] != 0
                {
                    return Some(i);
                }
            }
        }
        None
    }
    pub fn begin(&mut self, app: &mut App, point: [f32; 2]) {
        if !app.editor.paused || app.editor.waiting || !point.into_iter().all(f32::is_finite) {
            return;
        }
        self.sync(app);
        let p = point.map(|v| v.floor() as i32);
        if p[0] < 0 || p[1] < 0 {
            return;
        }
        match self.tool {
            Tool::Place => {
                if app.sim.map_metadata.far_plan.objects.len() >= 2048 {
                    app.status = "Лимит дальнего слоя: 2048 объектов".into();
                    return;
                }
                let position = self.on_ground(app, p);
                if app.editor.begin_far_edit(&mut app.sim) {
                    app.sim.map_metadata.far_plan.objects.push(FarObject {
                        position,
                        spec: self.normalized_spec(),
                    });
                    app.editor.far_changed();
                    self.commit(app);
                }
            }
            Tool::Select => {
                self.selected = self.pick(app, p);
                if let Some(i) = self.selected {
                    self.select(app, i);
                    let position = self.position;
                    if app.editor.begin_far_edit(&mut app.sim) {
                        self.gesture = Some(Gesture::Move {
                            index: i,
                            start: p,
                            position,
                        });
                    }
                }
            }
            Tool::Ground => {
                if app.editor.begin_far_edit(&mut app.sim) {
                    self.gesture = Some(Gesture::Ground { last: p });
                    self.brush(app, p);
                }
            }
        }
    }
    fn brush(&mut self, app: &mut App, p: [i32; 2]) {
        let plan = &mut app.sim.map_metadata.far_plan;
        let Some(g) = &mut plan.ground else {
            return;
        };
        if g.points.is_empty() {
            g.points = vec![
                [0, strata_native::terrain::HEIGHT],
                [
                    strata_native::terrain::WIDTH,
                    strata_native::terrain::HEIGHT,
                ],
            ];
            app.editor.far_changed();
        }
        // Insert local knots so sparse imported/cleared profiles are paintable too.
        let first = ((p[0] - self.radius).max(0) + 7) / 8 * 8;
        for x in (first..=(p[0] + self.radius).min(strata_native::terrain::WIDTH)).step_by(8) {
            if let Err(i) = g.points.binary_search_by_key(&x, |p| p[0]) {
                let y = g.height(x).unwrap_or_else(|| g.points.last().unwrap()[1]);
                g.points.insert(i, [x, y]);
                app.editor.far_changed();
            }
        }
        let mut attached = Vec::new();
        if self.follow_ground {
            for (i, o) in plan.objects.iter().enumerate() {
                if (o.position[0] - p[0]).abs() <= self.radius + 16 {
                    if let Some(y) = g.height(o.position[0]) {
                        if (o.position[1] - y - 1).abs() <= 8 {
                            attached.push((i, o.position[1] - y));
                        }
                    }
                }
            }
        }
        if profile_brush::apply(
            &mut g.points,
            p,
            self.radius,
            self.strength,
            self.operation,
            strata_native::terrain::HEIGHT,
        ) {
            for (i, offset) in attached {
                if let Some(y) = g.height(plan.objects[i].position[0]) {
                    plan.objects[i].position[1] = y + offset;
                }
            }
            app.editor.far_changed();
        }
    }
    pub fn motion(&mut self, app: &mut App, point: [f32; 2]) {
        if !app.editor.dragging || !point.into_iter().all(f32::is_finite) {
            return;
        }
        let p = point.map(|v| v.floor() as i32);
        match self.gesture {
            Some(Gesture::Move {
                index,
                start,
                position,
            }) => {
                let mut delta = [p[0] - start[0], p[1] - start[1]];
                if app.editor.snap || app.modifiers.shift_key() {
                    delta = delta.map(|v| (v as f32 / 8.0).round() as i32 * 8);
                }
                let next = self.on_ground(
                    app,
                    [
                        (position[0] + delta[0]).clamp(0, strata_native::terrain::WIDTH),
                        (position[1] + delta[1]).clamp(0, strata_native::terrain::HEIGHT),
                    ],
                );
                if let Some(o) = app.sim.map_metadata.far_plan.objects.get_mut(index) {
                    if o.position != next {
                        o.position = next;
                        self.position = next;
                        app.editor.far_changed();
                    }
                }
            }
            Some(Gesture::Ground { last }) => {
                let steps = ((p[0] - last[0]).abs().max((p[1] - last[1]).abs())
                    / (self.radius / 2).max(4))
                .max(1)
                .min(256);
                for i in 1..=steps {
                    self.brush(
                        app,
                        [
                            last[0] + (p[0] - last[0]) * i / steps,
                            last[1] + (p[1] - last[1]) * i / steps,
                        ],
                    );
                }
                self.gesture = Some(Gesture::Ground { last: p });
            }
            None => {}
        }
    }
    pub fn finish(&mut self, app: &mut App, cancel: bool) {
        if !self.active() {
            return;
        }
        let moved = matches!(self.gesture, Some(Gesture::Move { .. }));
        if cancel {
            app.editor.cancel_move(&mut app.sim);
        } else {
            self.commit(app);
        }
        self.gesture = None;
        self.revision = app.sim.map_metadata.far_plan.revision;
        if moved {
            if let Some(i) = self.selected {
                self.select(app, i);
            }
        }
    }
    fn preview(&mut self, ctx: &egui::Context, spec: &ObjectSpec) -> bool {
        if self.preview.as_ref().is_some_and(|p| p.spec == *spec) {
            return true;
        }
        if self.preview.is_some() && self.last_preview.elapsed().as_millis() < 100 {
            return false;
        }
        self.last_preview = std::time::Instant::now();
        let Some(r) = spec.raster([0, 0]) else {
            return false;
        };
        let pixels = r
            .cells
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let c = r.colors.get(i).copied().unwrap_or(0x68766b);
                if *m == 0 {
                    Color32::TRANSPARENT
                } else {
                    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
                }
            })
            .collect();
        let texture = ctx.load_texture(
            "far-preview",
            egui::ColorImage::new([r.width, r.height], pixels),
            egui::TextureOptions::NEAREST,
        );
        self.preview = Some(Preview {
            spec: spec.clone(),
            raster: r,
            texture,
        });
        true
    }
    pub fn draw(&mut self, app: &App, l: &Layout, painter: &egui::Painter) {
        if !app.editor.paused {
            return;
        }
        let origin = camera_origin(app.sim.camera);
        let mouse = app.mouse_logical();
        let q = l.world(mouse, origin);
        let to_screen = |p: [f32; 2]| {
            let p = l.point(p, origin);
            egui::pos2(p[0], p[1])
        };
        if self.show_profile {
            if let Some(g) = &app.sim.map_metadata.far_plan.ground {
                let first = g
                    .points
                    .partition_point(|p| (p[0] as f32) < origin[0] - 8.0)
                    .saturating_sub(1);
                let end = g
                    .points
                    .partition_point(|p| (p[0] as f32) < origin[0] + 408.0)
                    .min(g.points.len());
                for p in g.points[first..end].windows(2) {
                    painter.line_segment(
                        [
                            to_screen(p[0].map(|v| v as f32)),
                            to_screen(p[1].map(|v| v as f32)),
                        ],
                        Stroke::new(1.0, Color32::from_rgb(110, 205, 190)),
                    );
                }
            }
        }
        let selected = self
            .selected
            .and_then(|i| app.sim.map_metadata.far_plan.objects.get(i));
        let ghost =
            if self.tool == Tool::Place && l.viewport.contains(mouse) && l.area.contains(mouse) {
                Some((self.spec.clone(), self.on_ground(app, q.map(|v| v as i32))))
            } else {
                selected.map(|o| (o.spec.clone(), o.position))
            };
        if let Some((spec, pos)) = ghost {
            if self.preview(painter.ctx(), &spec) {
                let preview = self.preview.as_ref().unwrap();
                let r = &preview.raster;
                let rect = egui::Rect::from_min_max(
                    to_screen([(pos[0] + r.origin[0]) as f32, (pos[1] + r.origin[1]) as f32]),
                    to_screen([
                        (pos[0] + r.origin[0]) as f32 + r.width as f32,
                        (pos[1] + r.origin[1]) as f32 + r.height as f32,
                    ]),
                );
                if !self.in_scene || self.active() || self.tool == Tool::Place {
                    painter.image(
                        preview.texture.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                painter.rect_stroke(
                    rect.expand(1.0),
                    0,
                    Stroke::new(1.0, Color32::from_rgb(105, 215, 189)),
                    egui::StrokeKind::Outside,
                );
            }
        }
        if self.tool == Tool::Ground && l.area.contains(mouse) {
            let x = q[0];
            painter.line_segment(
                [
                    to_screen([x - self.radius as f32, q[1]]),
                    to_screen([x + self.radius as f32, q[1]]),
                ],
                Stroke::new(2.0, Color32::from_rgb(245, 190, 90)),
            );
        }
        let pending = app.renderer.as_ref().is_some_and(|r| {
            !r.far_layer
                .visible_ready(app.sim.camera, app.sim.map_metadata.far_plan.revision)
        });
        if self.active() || pending {
            let pos = egui::pos2(
                l.area.x.max(l.viewport.x) + 10.0,
                l.area.y.max(l.viewport.y) + 10.0,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(pos, egui::vec2(290.0, 24.0)),
                3,
                Color32::from_black_alpha(175),
            );
            painter.text(
                pos + egui::vec2(6.0, 4.0),
                egui::Align2::LEFT_TOP,
                if self.active() {
                    "ЛКМ — применить · Esc — отмена"
                } else {
                    "Обновление текстур фона…"
                },
                egui::FontId::proportional(13.0),
                Color32::WHITE,
            );
        }
    }
}
