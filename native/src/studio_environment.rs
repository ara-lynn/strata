//! Native controls and overlays for environment authoring, separate from material painting.
use crate::{App, editor_ui::Layout};
use egui::{Color32, Ui};
use strata_native::{editor::MapTool, environment_regions::Region};
pub fn tools(ui: &mut Ui, app: &mut App) {
    ui.strong("Области окружения");
    for (value, name) in [
        (Region::Auto, "Авто — убрать ручную отметку"),
        (Region::Outside, "Улица — небо и дальний лес"),
        (Region::Cave, "Пещера — подземный фон"),
    ] {
        if ui
            .selectable_label(app.editor.environment_region == value, name)
            .clicked()
        {
            app.editor.end(&mut app.sim);
            app.editor.environment_region = value;
        }
    }
    ui.separator();
    ui.label("ЛКМ — рисовать область\nEsc — отменить текущий мазок\nB — вернуться к грунту");
    ui.small("Окружение не меняет грунт, стены или физику.");
    ui.checkbox(&mut app.sim.night, "Ночь");
}
pub fn inspector(ui: &mut Ui, app: &mut App) {
    ui.heading("Окружение");
    ui.label("Радиус кисти");
    ui.add(egui::Slider::new(&mut app.editor.environment_radius, 16..=192).suffix(" px"));
    ui.checkbox(&mut app.editor.environment_overlay, "Показать области");
    ui.label("Ширина плавного перехода");
    let before = app.sim.map_metadata.environment.feather;
    let mut feather = before;
    egui::ComboBox::from_id_salt("environment_feather")
        .selected_text(format!("{feather} px"))
        .show_ui(ui, |ui| {
            for n in [16, 32, 48, 64, 96] {
                ui.selectable_value(&mut feather, n, format!("{n} px"));
            }
        });
    if before != feather {
        app.editor.set_environment_feather(&mut app.sim, feather);
    }
    ui.label("Голубой — улица; оранжевый — пещера. Более яркие клетки отмечены вручную.");
    ui.small("Авто учитывает небо и путь под перекрытиями. Узкие проходы быстрее переходят в пещеру. Слишком маленькая область может смешиваться с окружением целиком.");
    if !app
        .renderer
        .as_ref()
        .unwrap()
        .surface_relief
        .environment
        .settled
    {
        ui.label("Обновление окружения…");
    }
    ui.separator();
    ui.small("Цвета и плотность тумана: Ландшафт → кисть грунта → Атмосфера и туман.");
}
pub fn draw(app: &App, layout: &Layout, painter: &egui::Painter) {
    if app.editor.tool != MapTool::Environment || !app.editor.paused {
        return;
    }
    let e = &app.renderer.as_ref().unwrap().surface_relief.environment;
    if app.editor.environment_overlay {
        let first = app.sim.camera.map(|v| (v.floor() as i32).div_euclid(16));
        for y in first[1]..=first[1] + 20 {
            for x in first[0]..=first[0] + 26 {
                let world = [x * 16, y * 16];
                let region = strata_native::environment_regions::key(world[0], world[1])
                    .map(|k| app.sim.map_metadata.environment.get(k))
                    .unwrap_or_default();
                let q = [
                    (world[0] - e.origin[0]).div_euclid(16),
                    (world[1] - e.origin[1]).div_euclid(16),
                ];
                let auto = if e.valid && (0..40).contains(&q[0]) && (0..40).contains(&q[1]) {
                    e.values[(q[1] * 40 + q[0]) as usize]
                } else {
                    0
                };
                let cave = match region {
                    Region::Cave => true,
                    Region::Outside => false,
                    Region::Auto => auto >= 128,
                };
                let alpha = if region == Region::Auto { 24 } else { 72 };
                let color = if cave {
                    Color32::from_rgba_unmultiplied(245, 145, 75, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(40, 175, 240, alpha)
                };
                let a = layout.point(world.map(|v| v as f32), app.sim.camera);
                let b = layout.point(world.map(|v| (v + 16) as f32), app.sim.camera);
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(a[0], a[1]), egui::pos2(b[0], b[1])),
                    0,
                    color,
                );
            }
        }
    }
}
