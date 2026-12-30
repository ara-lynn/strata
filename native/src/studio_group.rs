//! Selection is session UI state; only group movement enters map history.
use crate::{
    App,
    editor_ui::Layout,
    studio_scene::{self as scene, Target},
    studio_ui::{Mode, Studio},
};
pub struct Marquee {
    start: [f32; 2],
    end: [f32; 2],
    additive: bool,
}
fn replace(studio: &mut Studio, app: &mut App, mut ids: Vec<Target>) {
    ids.retain(|t| {
        scene::selectable(studio, app, *t)
            && !(studio.mode == Mode::Decoration && matches!(t, Target::Actor(_)))
    });
    let mut seen = std::collections::HashSet::new();
    ids.retain(|t| seen.insert(*t));
    app.editor.end(&mut app.sim);
    studio.transform = None;
    if ids.len() == 1 {
        scene::choose(studio, app, ids[0]);
        return;
    }
    if ids.is_empty() {
        scene::clear(studio, app);
        return;
    }
    studio.actor = None;
    studio.custom = None;
    studio.selected_actor = None;
    app.editor.selected = None;
    match ids.last().copied() {
        Some(Target::Actor(id)) => studio.selected_actor = Some(id),
        Some(Target::Prop(id)) => app.editor.selected = Some(id),
        None => {}
    }
    studio.members = ids;
    app.editor.tool = strata_native::editor::MapTool::Select;
}
pub fn toggle(studio: &mut Studio, app: &mut App, target: Target) {
    if !scene::selectable(studio, app, target) {
        return;
    }
    let mut ids = studio.members.clone();
    if ids.is_empty() {
        ids.extend(scene::selected(studio, app));
    }
    if let Some(i) = ids.iter().position(|t| *t == target) {
        ids.remove(i);
    } else {
        ids.push(target);
    }
    replace(studio, app, ids);
}
pub fn reconcile(studio: &mut Studio, app: &mut App) {
    if app.editor.tool != strata_native::editor::MapTool::Select {
        studio.members.clear();
        studio.marquee = None;
        return;
    }
    let primary = scene::selected(studio, app);
    if primary.is_some_and(|t| !studio.members.contains(&t)) {
        studio.members.clear();
        studio.members.extend(primary);
    }
    let invalid = studio.members.iter().any(|t| {
        !scene::selectable(studio, app, *t)
            || (studio.mode == Mode::Decoration && matches!(t, Target::Actor(_)))
    });
    if invalid || (primary.is_none() && !studio.members.is_empty()) {
        let ids = std::mem::take(&mut studio.members);
        replace(studio, app, ids);
    }
}
pub fn bounds(studio: &Studio, app: &App) -> Option<[f32; 4]> {
    studio
        .members
        .iter()
        .filter_map(|t| scene::bounds(app, *t))
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}
pub fn begin(studio: &mut Studio, app: &mut App, point: [f32; 2], additive: bool) {
    app.editor.end(&mut app.sim);
    if additive && studio.members.is_empty() {
        studio.members.extend(scene::selected(studio, app));
    }
    studio.marquee = Some(Marquee {
        start: point,
        end: point,
        additive,
    });
    app.input = Default::default();
    app.pan = None;
}
pub fn motion(studio: &mut Studio, app: &App, mouse: [f32; 2]) -> bool {
    let Some(m) = &mut studio.marquee else {
        return false;
    };
    if let Some(l) = &studio.layout {
        m.end = l.world(mouse, app.sim.camera);
    }
    true
}
pub fn finish(studio: &mut Studio, app: &mut App, cancel: bool) -> bool {
    let Some(m) = studio.marquee.take() else {
        return false;
    };
    if cancel {
        return true;
    }
    let b = [
        m.start[0].min(m.end[0]),
        m.start[1].min(m.end[1]),
        m.start[0].max(m.end[0]),
        m.start[1].max(m.end[1]),
    ];
    let mut ids = if m.additive {
        studio.members.clone()
    } else {
        Vec::new()
    };
    let scale = studio.layout.as_ref().map_or(1.0, |l| l.scale);
    if (b[2] - b[0]).max(b[3] - b[1]) * scale >= 3.0 {
        let intersects = |a: [f32; 4]| a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1];
        let visible = |a: [f32; 4]| {
            studio.layout.as_ref().is_some_and(|l| {
                let lo = l.world(
                    [l.area.x.max(l.viewport.x), l.area.y.max(l.viewport.y)],
                    app.sim.camera,
                );
                let hi = l.world(
                    [
                        (l.area.x + l.area.w).min(l.viewport.x + l.viewport.w),
                        (l.area.y + l.area.h).min(l.viewport.y + l.viewport.h),
                    ],
                    app.sim.camera,
                );
                a[0] <= hi[0] && a[2] >= lo[0] && a[1] <= hi[1] && a[3] >= lo[1]
            })
        };
        for p in &app.sim.physics.props {
            let t = Target::Prop(p.id);
            if scene::selectable(studio, app, t)
                && scene::bounds(app, t).is_some_and(|a| visible(a) && intersects(a))
            {
                ids.push(t);
            }
        }
        if studio.mode == Mode::Scene {
            let camera = strata_native::camera::origin(app.sim.camera);
            for a in app
                .sim
                .enemies
                .entities
                .iter()
                .filter(|a| a.visible(camera, 28.0))
                .take(128)
            {
                let t = Target::Actor(a.id);
                let b = scene::actor_bounds(a);
                if a.opacity() > 0.0
                    && scene::selectable(studio, app, t)
                    && visible(b)
                    && intersects(b)
                {
                    ids.push(t);
                }
            }
        }
    }
    replace(studio, app, ids);
    true
}
pub fn draw(studio: &Studio, app: &App, layout: &Layout, painter: &egui::Painter) {
    let color = egui::Color32::from_rgb(105, 215, 189);
    let rect = |b: [f32; 4]| {
        let p = layout.point([b[0], b[1]], app.sim.camera);
        let q = layout.point([b[2], b[3]], app.sim.camera);
        egui::Rect::from_min_max(egui::pos2(p[0], p[1]), egui::pos2(q[0], q[1]))
    };
    if matches!(studio.mode, Mode::Scene | Mode::Decoration) && studio.members.len() > 1 {
        for t in &studio.members {
            if let Some(b) = scene::bounds(app, *t) {
                painter.rect_stroke(
                    rect(b).expand(2.0),
                    0,
                    egui::Stroke::new(1.0, color),
                    egui::StrokeKind::Outside,
                );
            }
        }
        if let Some(b) = bounds(studio, app) {
            painter.rect_stroke(
                rect(b).expand(5.0),
                0,
                egui::Stroke::new(1.0, color.gamma_multiply(0.5)),
                egui::StrokeKind::Outside,
            );
        }
    }
    if let Some(m) = &studio.marquee {
        let r = rect([
            m.start[0].min(m.end[0]),
            m.start[1].min(m.end[1]),
            m.start[0].max(m.end[0]),
            m.start[1].max(m.end[1]),
        ]);
        painter.rect_filled(r, 0, color.gamma_multiply(0.12));
        painter.rect_stroke(
            r,
            0,
            egui::Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
    }
}
