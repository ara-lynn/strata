//! Scene identities stay separate from placement templates and from each other.
use crate::{
    App,
    editor_ui::Layout,
    studio_ui::{Mode, Studio, actor_name},
};
pub use strata_native::editor::EntityId as Target;
use strata_native::{
    editor::MapTool,
    physics::{BodyKind, PX},
};
pub struct TransformDraft {
    target: Target,
    baseline: [f32; 3],
    values: [f32; 3],
}
fn pose(app: &App, target: Target) -> Option<[f32; 3]> {
    match target {
        Target::Prop(id) => {
            let (p, angle) = strata_native::editor::Editor::object_pose(&app.sim, id)?;
            Some([p[0], p[1], angle.to_degrees()])
        }
        Target::Actor(id) => {
            let e = app.sim.enemies.entities.iter().find(|e| e.id == id)?;
            Some([e.position[0], e.position[1], 0.0])
        }
    }
}
fn apply_pose(app: &mut App, target: Target, values: [f32; 3]) -> bool {
    match target {
        Target::Prop(id) => app.editor.set_object_pose(
            &mut app.sim,
            id,
            [values[0], values[1]],
            values[2].to_radians(),
        ),
        Target::Actor(id) => app
            .editor
            .move_actor_to(&mut app.sim, id, [values[0], values[1]]),
    }
}
pub fn transform_controls(studio: &mut Studio, ui: &mut egui::Ui, app: &mut App, target: Target) {
    let Some(current) = pose(app, target) else {
        return;
    };
    if studio
        .transform
        .as_ref()
        .is_none_or(|d| d.target != target || d.baseline != current)
    {
        studio.transform = Some(TransformDraft {
            target,
            baseline: current,
            values: current,
        });
    }
    ui.separator();
    ui.strong("Положение");
    let rooted =
        matches!(target, Target::Prop(id) if app.sim.forest.roots.iter().any(|r| r.id == id));
    ui.small(if rooted {
        "X/Y — корень дерева, в пикселях мира"
    } else if matches!(target, Target::Actor(_)) {
        "X/Y — опорная точка существа, в пикселях мира"
    } else {
        "X/Y — центр объекта, в пикселях мира"
    });
    let draft = studio.transform.as_mut().unwrap();
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut draft.values[0])
                .prefix("X ")
                .speed(1.0),
        );
        ui.add(
            egui::DragValue::new(&mut draft.values[1])
                .prefix("Y ")
                .speed(1.0),
        );
    });
    if matches!(target, Target::Prop(_)) {
        ui.add(
            egui::DragValue::new(&mut draft.values[2])
                .prefix("Угол ")
                .suffix("°")
                .speed(1.0),
        );
    }
    let dirty = draft.values != draft.baseline;
    let values = draft.values;
    let mut commit = false;
    let mut reset = false;
    ui.horizontal(|ui| {
        commit = ui
            .add_enabled(
                dirty && app.editor.paused && !app.editor.waiting,
                egui::Button::new("Применить положение"),
            )
            .clicked();
        reset = ui
            .add_enabled(dirty, egui::Button::new("Сбросить"))
            .clicked();
    });
    let applied = commit && apply_pose(app, target, values);
    if commit && !applied {
        app.editor.message = "Не удалось применить положение: проверьте координаты".into();
    }
    if reset || applied {
        studio.transform = None;
    }
    ui.small("Во вьюпорте: стрелки X/Y — оси, центр — перенос, кольцо — поворот. Shift: 8 px / 15°. Esc — отмена жеста.");
    ui.small("Клавиши-стрелки — сдвиг на 1 px; Shift или сетка — на 8 px. WASD — камера.");
    ui.separator();
}
/// One key press is one transaction; held repeat never serializes large rasters.
pub fn nudge(studio: &Studio, app: &mut App, delta: [f32; 2]) -> bool {
    if studio.members.len() > 1 {
        if app.editor.begin_group_move(&mut app.sim, &studio.members) {
            app.editor.preview_group_move(&mut app.sim, delta);
            app.editor.end(&mut app.sim);
        }
        return true;
    }
    let Some(target) = selected(studio, app).filter(|t| selectable(studio, app, *t)) else {
        return false;
    };
    let Some(mut values) = pose(app, target) else {
        return false;
    };
    values[0] += delta[0];
    values[1] += delta[1];
    apply_pose(app, target, values);
    true
}
/// Match the sprite origin and foot adjustment used by render.wgsl.
pub fn actor_bounds(actor: &strata_native::kikimora::Enemy) -> [f32; 4] {
    let d = &strata_native::game_data::initial().actors[actor.kind as usize + 1];
    let x = actor.position[0].floor() - d.draw_offset[0];
    let y = (actor.position[1] + actor.foot_adjust() as f32).floor() - d.draw_offset[1];
    [x, y, x + d.frame[0] as f32, y + d.frame[1] as f32]
}
pub fn selected(studio: &Studio, app: &App) -> Option<Target> {
    studio
        .selected_actor
        .map(Target::Actor)
        .or(app.editor.selected.map(Target::Prop))
}
fn plane_index(plane: i8) -> usize {
    (plane.clamp(-1, 1) + 1) as usize
}
pub fn target_plane(app: &App, target: Target) -> Option<i8> {
    match target {
        Target::Actor(id) => app
            .sim
            .enemies
            .entities
            .iter()
            .any(|e| e.id == id)
            .then_some(0),
        Target::Prop(id) => app
            .sim
            .physics
            .props
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.render_layer()),
    }
}
pub fn selectable(studio: &Studio, app: &App, target: Target) -> bool {
    target_plane(app, target).is_some_and(|plane| studio.pick_planes[plane_index(plane)])
}
/// Precise prop masks / actor frames, render-order priority, optional cycling.
pub fn pick(studio: &Studio, app: &App, point: [f32; 2], cycle: bool) -> Option<Target> {
    if !point.into_iter().all(f32::is_finite) {
        return None;
    }
    let mut hits = Vec::new();
    for (index, prop) in app.sim.physics.props.iter().enumerate() {
        let plane = prop.render_layer();
        if studio.pick_planes[plane_index(plane)]
            && strata_native::editor::Editor::object_contains(&app.sim, prop, point)
        {
            hits.push((plane, 0u8, index, Target::Prop(prop.id)));
        }
    }
    if studio.mode == Mode::Scene && studio.pick_planes[1] {
        let camera = strata_native::camera::origin(app.sim.camera);
        for (index, actor) in app
            .sim
            .enemies
            .entities
            .iter()
            .filter(|e| e.visible(camera, 28.0))
            .take(128)
            .enumerate()
        {
            let b = actor_bounds(actor);
            if actor.opacity() > 0.0
                && point[0] >= b[0]
                && point[0] < b[2]
                && point[1] >= b[1]
                && point[1] < b[3]
            {
                hits.push((0, 1, index, Target::Actor(actor.id)));
            }
        }
    }
    hits.sort_unstable_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)));
    let next = if cycle {
        selected(studio, app)
            .and_then(|target| hits.iter().position(|h| h.3 == target))
            .map_or(0, |i| (i + 1) % hits.len())
    } else {
        0
    };
    hits.get(next).map(|h| h.3)
}
pub fn clear(studio: &mut Studio, app: &mut App) {
    studio.members.clear();
    app.editor.end(&mut app.sim);
    studio.selected_actor = None;
    app.editor.select_id(&app.sim, None);
    app.preview_pending = false;
}
pub fn choose(studio: &mut Studio, app: &mut App, target: Target) {
    if selected(studio, app) != Some(target) {
        studio.transform = None;
    }
    if !selectable(studio, app, target) {
        return;
    }
    app.editor.end(&mut app.sim);
    studio.members.clear();
    studio.members.push(target);
    studio.actor = None;
    studio.custom = None;
    studio.selected_actor = None;
    app.editor.select_id(&app.sim, None);
    app.editor.tool = MapTool::Select;
    match target {
        Target::Actor(id) => {
            studio.selected_actor = app
                .sim
                .enemies
                .entities
                .iter()
                .any(|e| e.id == id)
                .then_some(id);
        }
        Target::Prop(id) => app.editor.select_id(&app.sim, Some(id)),
    }
    app.preview_pending = false;
}
pub fn focus(studio: &Studio, app: &mut App) {
    if studio.members.len() > 1 {
        if let Some(b) = crate::studio_group::bounds(studio, app) {
            app.sim.camera = [(b[0] + b[2]) * 0.5 - 200.0, (b[1] + b[3]) * 0.5 - 150.0];
            app.clamp_editor_camera();
        }
        return;
    }
    let point = match selected(studio, app) {
        Some(Target::Actor(id)) => app
            .sim
            .enemies
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| {
                let b = actor_bounds(e);
                [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5]
            }),
        Some(Target::Prop(id)) => app.sim.physics.props.iter().find(|p| p.id == id).map(|p| {
            let t = app.sim.physics.scene.bodies[p.handle].translation() * PX;
            [t.x, t.y]
        }),
        None => None,
    };
    if let Some(point) = point {
        app.sim.camera = [point[0] - 200.0, point[1] - 150.0];
        app.clamp_editor_camera();
    }
}
fn label(kind: BodyKind) -> &'static str {
    match kind {
        BodyKind::Tree => "Дерево",
        BodyKind::Crate => "Ящик",
        BodyKind::Rock => "Камень",
        BodyKind::Beam => "Брус",
        BodyKind::WoodFragment => "Древесина",
        BodyKind::TerrainChunk => "Грунт",
        BodyKind::Stalactite => "Сталактит",
        BodyKind::Outcrop => "Скала",
        BodyKind::StoneFragment => "Осколок камня",
    }
}
pub fn browser(studio: &mut Studio, ui: &mut egui::Ui, app: &mut App) {
    ui.strong("Планы, доступные для выбора");
    ui.horizontal_wrapped(|ui| {
        for (slot, name) in studio
            .pick_planes
            .iter_mut()
            .zip(["Задний", "Персонаж", "Передний"])
        {
            ui.checkbox(slot, name);
        }
        if ui.small_button("Все").clicked() {
            studio.pick_planes = [true; 3];
        }
    });
    crate::studio_group::reconcile(studio, app);
    ui.small("Alt + щелчок — следующий объект под курсором");
    ui.strong("Список сцены");
    ui.add(
        egui::TextEdit::singleline(&mut studio.scene_search)
            .id(egui::Id::unique("scene_search"))
            .hint_text("Название или ID"),
    );
    let filter = studio.scene_search.trim().to_lowercase();
    let id_filter = filter.parse::<u32>().ok();
    let mut rows = std::mem::take(&mut studio.scene_rows);
    rows.clear();
    let matches = |name: &str, id: u32| {
        filter.is_empty() || id_filter == Some(id) || name.to_lowercase().contains(&filter)
    };
    if studio.mode == Mode::Scene && studio.pick_planes[1] {
        for actor in &app.sim.enemies.entities {
            let name = actor_name(actor.kind);
            if matches(name, actor.id) {
                rows.push((Target::Actor(actor.id), name, 0));
            }
        }
    }
    for prop in &app.sim.physics.props {
        if !studio.pick_planes[plane_index(prop.render_layer())] {
            continue;
        }
        let name = app
            .sim
            .map_metadata
            .objects
            .get(&prop.id)
            .map_or(label(prop.kind), |s| s.asset.label());
        if matches(name, prop.id) {
            rows.push((Target::Prop(prop.id), name, prop.render_layer()));
        }
    }
    let count = rows.len();
    egui::ScrollArea::vertical()
        .id_salt("scene_browser")
        .max_height(190.0)
        .show_rows(ui, 22.0, count, |ui, range| {
            for i in range {
                let (target, name, plane) = rows[i];
                let (actor, id) = match target {
                    Target::Actor(id) => (true, id),
                    Target::Prop(id) => (false, id),
                };
                ui.push_id((actor, id), |ui| {
                    let title = format!(
                        "{} #{id} · {name} · {}",
                        if actor { "NPC" } else { "Объект" },
                        match plane {
                            -1 => "задний",
                            1 => "передний",
                            _ => "персонаж",
                        }
                    );
                    let response = ui
                        .add(
                            egui::Button::selectable(
                                studio.members.contains(&target)
                                    || selected(studio, app) == Some(target),
                                title.as_str(),
                            )
                            .truncate(),
                        )
                        .on_hover_text(title);
                    if response.clicked() {
                        if ui.input(|i| i.modifiers.shift) {
                            crate::studio_group::toggle(studio, app, target);
                        } else {
                            choose(studio, app, target);
                        }
                    }
                    if response.double_clicked() {
                        focus(studio, app);
                    }
                });
            }
        });
    studio.scene_rows = rows;
    crate::studio_group::reconcile(studio, app);
    ui.small(format!(
        "Найдено: {count}. Предметы — в загруженной области."
    ));
    if ui
        .add_enabled(
            selected(studio, app).is_some(),
            egui::Button::new("Показать выбранное · F"),
        )
        .clicked()
    {
        focus(studio, app);
    }
    ui.separator();
}
pub fn outline(studio: &Studio, app: &App, layout: &Layout, painter: &egui::Painter) {
    if !matches!(studio.mode, Mode::Scene | Mode::Decoration)
        || selected(studio, app).is_some_and(|t| !selectable(studio, app, t))
    {
        return;
    }
    let bounds = selected(studio, app).and_then(|target| bounds(app, target));
    if let Some(b) = bounds {
        let p = layout.point([b[0], b[1]], app.sim.camera);
        let q = layout.point([b[2], b[3]], app.sim.camera);
        painter.rect_stroke(
            egui::Rect::from_min_max(egui::pos2(p[0], p[1]), egui::pos2(q[0], q[1])).expand(2.0),
            0,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(105, 215, 189)),
            egui::StrokeKind::Outside,
        );
    }
}

pub fn bounds(app: &App, target: Target) -> Option<[f32; 4]> {
    match Some(target) {
        Some(Target::Actor(id)) => app
            .sim
            .enemies
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(actor_bounds),
        Some(Target::Prop(id)) => app.sim.physics.props.iter().find(|p| p.id == id).map(|p| {
            let b = &app.sim.physics.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let (sin, cos) = b.rotation().angle().sin_cos();
            let hx = (p.size[0] * cos.abs() + p.size[1] * sin.abs()) * 0.5;
            let hy = (p.size[0] * sin.abs() + p.size[1] * cos.abs()) * 0.5;
            [t.x - hx, t.y - hy, t.x + hx, t.y + hy]
        }),
        None => None,
    }
}
