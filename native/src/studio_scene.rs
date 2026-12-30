//! Scene identities stay separate from placement templates and from each other.
use crate::{
    App,
    editor_ui::Layout,
    studio_ui::{Mode, Studio, actor_name},
};
use strata_native::{
    editor::MapTool,
    physics::{BodyKind, PX},
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Actor(u32),
    Prop(u32),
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
pub fn choose(studio: &mut Studio, app: &mut App, target: Target) {
    app.editor.end(&mut app.sim);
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
    if studio.mode == Mode::Scene {
        for actor in &app.sim.enemies.entities {
            let name = actor_name(actor.kind);
            if matches(name, actor.id) {
                rows.push((Target::Actor(actor.id), name));
            }
        }
    }
    for prop in &app.sim.physics.props {
        let name = app
            .sim
            .map_metadata
            .objects
            .get(&prop.id)
            .map_or(label(prop.kind), |s| s.asset.label());
        if matches(name, prop.id) {
            rows.push((Target::Prop(prop.id), name));
        }
    }
    let count = rows.len();
    egui::ScrollArea::vertical()
        .id_salt("scene_browser")
        .max_height(190.0)
        .show_rows(ui, 22.0, count, |ui, range| {
            for i in range {
                let (target, name) = rows[i];
                let (actor, id) = match target {
                    Target::Actor(id) => (true, id),
                    Target::Prop(id) => (false, id),
                };
                ui.push_id((actor, id), |ui| {
                    let response = ui.selectable_label(
                        selected(studio, app) == Some(target),
                        format!("{} #{id} · {name}", if actor { "NPC" } else { "Объект" }),
                    );
                    if response.clicked() {
                        choose(studio, app, target);
                    }
                    if response.double_clicked() {
                        focus(studio, app);
                    }
                });
            }
        });
    studio.scene_rows = rows;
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
    if !matches!(studio.mode, Mode::Scene | Mode::Decoration) {
        return;
    }
    let bounds = match selected(studio, app) {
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
    };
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
