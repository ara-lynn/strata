//! GPU texture ownership for the read-only schematic map.
use crate::{App, editor_ui::Layout};
use egui::{Color32, Rect, Stroke, StrokeKind};
use strata_native::{
    editor_map::{Overview, SIZE},
    terrain::{HEIGHT, WIDTH},
};
pub struct MapView {
    worker: Option<Overview>,
    texture: Option<egui::TextureHandle>,
    pub key: (u64, u64),
    error: Option<String>,
}
impl MapView {
    pub fn new(app: &App) -> Self {
        let (worker, error) = match Overview::start(&app.sim.world) {
            Ok(w) => (Some(w), None),
            Err(e) => (None, Some(e.to_string())),
        };
        Self {
            worker,
            texture: None,
            key: (app.sim.tick, app.editor.map_revision()),
            error,
        }
    }
    pub fn ready(&self) -> bool {
        self.texture.is_some()
    }
    pub fn draw(&mut self, ui: &egui::Ui, app: &App, layout: &Layout, area: Rect) {
        if let Some(result) = self.worker.as_ref().and_then(Overview::poll) {
            match result {
                Ok(Some(pixels)) => {
                    self.texture = Some(ui.ctx().load_texture(
                        "world-overview",
                        egui::ColorImage::from_rgba_unmultiplied(SIZE, &pixels),
                        egui::TextureOptions::NEAREST,
                    ));
                }
                Ok(None) => self.error = Some("Построение обзора отменено".into()),
                Err(e) => self.error = Some(format!("Ошибка обзора: {e}")),
            }
            self.worker = None;
        }
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(area, 0, Color32::from_rgb(10, 14, 20));
        let point = |p| {
            let p = layout.point(p, app.sim.camera);
            egui::pos2(p[0], p[1])
        };
        let world = Rect::from_min_max(point([0.0, 0.0]), point([WIDTH as f32, HEIGHT as f32]));
        if let Some(t) = &self.texture {
            painter.image(
                t.id(),
                world,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            world,
            0,
            Stroke::new(1.0, Color32::from_rgb(90, 125, 145)),
            StrokeKind::Inside,
        );
        // Only known actors, no population/physics generation for the overview.
        for actor in &app.sim.enemies.entities {
            painter.circle_filled(point(actor.position), 2.0, Color32::from_rgb(215, 127, 107));
        }
        painter.circle_filled(
            point([app.sim.player.x, app.sim.player.y]),
            4.0,
            Color32::from_rgb(110, 245, 175),
        );
        let detail = Rect::from_min_max(
            point(app.sim.camera),
            point([app.sim.camera[0] + 400.0, app.sim.camera[1] + 300.0]),
        );
        painter.rect_stroke(
            detail,
            0,
            Stroke::new(1.0, Color32::from_rgb(110, 245, 175)),
            StrokeKind::Inside,
        );
        let label = self.error.clone().unwrap_or_else(|| {
            if let Some(w) = &self.worker {
                format!("Построение карты: {:.0}%", w.progress() * 100.0)
            } else {
                "Обзор · двойной щелчок — перейти к редактированию · ПКМ — перемещение".into()
            }
        });
        painter.text(
            area.left_top() + egui::vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
    }
}
