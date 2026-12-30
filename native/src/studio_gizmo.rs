//! Native-resolution scene handles. A gesture owns one editor transaction.
use crate::{
    App,
    editor_ui::Layout,
    studio_scene::{self as scene, Target},
    studio_ui::{Mode, Studio},
};
use egui::{Color32, Pos2, Stroke, Vec2};
use strata_native::editor::{Editor, MapTool};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    Free,
    X,
    Y,
    Rotate,
}
pub struct Gesture {
    target: Target,
    handle: Handle,
    start: [f32; 2],
    screen_pivot: [f32; 2],
    pivot: [f32; 2],
    angle: f32,
    scale: f32,
    previous: f32,
    turn: f32,
}
fn pose(studio: &Studio, app: &App, target: Target) -> Option<([f32; 2], f32)> {
    if studio.members.len() > 1 {
        return crate::studio_group::bounds(studio, app)
            .map(|b| ([(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5], 0.0));
    }
    match target {
        Target::Prop(id) => Editor::object_pose(&app.sim, id),
        Target::Actor(id) => app
            .sim
            .enemies
            .entities
            .iter()
            .find(|a| a.id == id)
            .map(|a| (a.position, 0.0)),
    }
}
fn enabled(studio: &Studio, app: &App) -> Option<Target> {
    if studio.overview
        || !matches!(studio.mode, Mode::Scene | Mode::Decoration)
        || !app.editor.paused
        || app.editor.waiting
        || app.editor.tool != MapTool::Select
        || app.storage_blocks_input()
        || studio.pending_map.is_some()
    {
        return None;
    }
    scene::selected(studio, app).filter(|t| scene::selectable(studio, app, *t))
}
/// All distances are logical UI pixels, independent of viewport zoom and DPI.
pub fn hit(offset: [f32; 2], rotate: bool) -> Option<Handle> {
    let [x, y] = offset;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    if x.abs() <= 8.0 && y.abs() <= 8.0 {
        Some(Handle::Free)
    } else if (14.0..=70.0).contains(&x) && y.abs() <= 7.0 {
        Some(Handle::X)
    } else if (-70.0..=-14.0).contains(&y) && x.abs() <= 7.0 {
        Some(Handle::Y)
    } else if rotate && (x.hypot(y) - 42.0).abs() <= 6.0 {
        Some(Handle::Rotate)
    } else {
        None
    }
}
pub fn handle_at(studio: &Studio, app: &App, mouse: [f32; 2]) -> Option<Handle> {
    let target = enabled(studio, app)?;
    let (pivot, _) = pose(studio, app, target)?;
    let l = studio.layout.as_ref()?;
    let c = l.point(pivot, app.sim.camera);
    if !l.viewport.contains(mouse)
        || !l.area.contains(mouse)
        || !l.viewport.contains(c)
        || !l.area.contains(c)
    {
        return None;
    }
    hit(
        [mouse[0] - c[0], mouse[1] - c[1]],
        matches!(target, Target::Prop(_)) && studio.members.len() <= 1,
    )
}
pub fn begin(studio: &mut Studio, app: &mut App, mouse: [f32; 2]) -> bool {
    let Some(target) = enabled(studio, app) else {
        return false;
    };
    let Some((pivot, angle)) = pose(studio, app, target) else {
        return false;
    };
    let Some(layout) = &studio.layout else {
        return false;
    };
    if !layout.viewport.contains(mouse) || !layout.area.contains(mouse) {
        return false;
    }
    let center = layout.point(pivot, app.sim.camera);
    if !layout.viewport.contains(center) || !layout.area.contains(center) {
        return false;
    }
    let Some(handle) = hit(
        [mouse[0] - center[0], mouse[1] - center[1]],
        matches!(target, Target::Prop(_)) && studio.members.len() <= 1,
    ) else {
        return false;
    };
    let scale = layout.scale;
    start(
        studio,
        app,
        Gesture {
            target,
            handle,
            start: mouse,
            screen_pivot: center,
            pivot,
            angle,
            scale,
            previous: (mouse[1] - center[1]).atan2(mouse[0] - center[0]),
            turn: 0.0,
        },
    )
}
fn start(studio: &mut Studio, app: &mut App, g: Gesture) -> bool {
    let started = if studio.members.len() > 1 {
        app.editor.begin_group_move(&mut app.sim, &studio.members)
    } else {
        match g.target {
            Target::Prop(id) => app.editor.begin_object_move(&mut app.sim, id, g.pivot),
            Target::Actor(id) => app.editor.begin_actor_move(&mut app.sim, id, g.pivot),
        }
    };
    if !started {
        return false;
    }
    studio.transform = None;
    studio.gizmo = Some(g);
    app.input = Default::default();
    app.pan = None;
    true
}
pub fn begin_body(studio: &mut Studio, app: &mut App, point: [f32; 2]) -> bool {
    let Some(target) = enabled(studio, app) else {
        return false;
    };
    let Some((pivot, angle)) = pose(studio, app, target) else {
        return false;
    };
    let Some(l) = &studio.layout else {
        return false;
    };
    let mouse = l.point(point, app.sim.camera);
    let center = l.point(pivot, app.sim.camera);
    let scale = l.scale;
    start(
        studio,
        app,
        Gesture {
            target,
            handle: Handle::Free,
            start: mouse,
            screen_pivot: center,
            pivot,
            angle,
            scale,
            previous: 0.0,
            turn: 0.0,
        },
    )
}
pub fn motion(studio: &mut Studio, app: &mut App, mouse: [f32; 2]) -> bool {
    let Some(g) = studio.gizmo.as_mut() else {
        return false;
    };
    if !app.editor.dragging || !app.editor.paused || app.editor.waiting {
        studio.gizmo = None;
        return false;
    }
    if !mouse.into_iter().all(f32::is_finite) {
        return true;
    }
    let snap = app.editor.snap || app.modifiers.shift_key();
    let mut pivot = g.pivot;
    let mut angle = g.angle;
    if g.handle == Handle::Rotate {
        let x = mouse[0] - g.screen_pivot[0];
        let y = mouse[1] - g.screen_pivot[1];
        // The pivot has no meaningful angular direction.
        if x.hypot(y) < 4.0 {
            return true;
        }
        let now = y.atan2(x);
        let delta = (now - g.previous + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        g.turn += delta;
        g.previous = now;
        let turn = if snap {
            (g.turn / (std::f32::consts::PI / 12.0)).round() * (std::f32::consts::PI / 12.0)
        } else {
            g.turn
        };
        angle += turn;
    } else {
        for i in 0..2 {
            if (g.handle == Handle::X && i == 1) || (g.handle == Handle::Y && i == 0) {
                continue;
            }
            let delta = (mouse[i] - g.start[i]) / g.scale;
            pivot[i] += if snap {
                (delta / 8.0).round() * 8.0
            } else {
                delta.round()
            };
        }
        if studio.members.len() <= 1 {
            pivot[0] = pivot[0].clamp(0.0, strata_native::terrain::WIDTH as f32 - 1.0);
            pivot[1] = pivot[1].clamp(0.0, strata_native::terrain::HEIGHT as f32 - 1.0);
        }
    }
    if studio.members.len() > 1 {
        app.editor
            .preview_group_move(&mut app.sim, [pivot[0] - g.pivot[0], pivot[1] - g.pivot[1]]);
    } else {
        app.editor.preview_move(&mut app.sim, pivot, angle);
    }
    true
}
pub fn finish(studio: &mut Studio, app: &mut App, cancel: bool) -> bool {
    if studio.gizmo.is_none() {
        return false;
    }
    if cancel && app.editor.dragging {
        if !app.editor.cancel_move(&mut app.sim) {
            return true;
        }
    } else {
        app.editor.end(&mut app.sim);
    }
    studio.gizmo = None;
    studio.transform = None;
    true
}
pub fn draw(studio: &Studio, app: &App, layout: &Layout, painter: &egui::Painter) {
    let Some(target) = enabled(studio, app) else {
        return;
    };
    let Some((pivot, _)) = pose(studio, app, target) else {
        return;
    };
    let c = layout.point(pivot, app.sim.camera);
    if !layout.viewport.contains(c) || !layout.area.contains(c) {
        return;
    }
    let center = Pos2::new(c[0], c[1]);
    let active = studio
        .gizmo
        .as_ref()
        .filter(|g| g.target == target)
        .map(|g| g.handle);
    let mouse = app.mouse_logical();
    let hover = if layout.viewport.contains(mouse) && layout.area.contains(mouse) {
        hit(
            [mouse[0] - c[0], mouse[1] - c[1]],
            matches!(target, Target::Prop(_)) && studio.members.len() <= 1,
        )
    } else {
        None
    };
    if active.is_some() || hover.is_some() {
        painter.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    let color = |h, idle| {
        if active == Some(h) || hover == Some(h) {
            Color32::WHITE
        } else {
            idle
        }
    };
    let x = color(Handle::X, Color32::from_rgb(242, 112, 100));
    let y = color(Handle::Y, Color32::from_rgb(122, 222, 148));
    if matches!(target, Target::Prop(_)) && studio.members.len() <= 1 {
        painter.circle_stroke(
            center,
            42.0,
            Stroke::new(2.0, color(Handle::Rotate, Color32::from_rgb(230, 192, 94))),
        );
    }
    painter.arrow(
        center + Vec2::new(14.0, 0.0),
        Vec2::new(50.0, 0.0),
        Stroke::new(3.0, x),
    );
    painter.arrow(
        center + Vec2::new(0.0, -14.0),
        Vec2::new(0.0, -50.0),
        Stroke::new(3.0, y),
    );
    painter.rect_filled(
        egui::Rect::from_center_size(center, Vec2::splat(12.0)),
        2.0,
        color(Handle::Free, Color32::from_rgb(105, 215, 220)),
    );
    if let Some(g) = &studio.gizmo {
        let text = if g.handle == Handle::Rotate {
            let a = pose(studio, app, target).unwrap().1;
            format!("{:.1}° · Esc — отмена", a.to_degrees())
        } else {
            format!("X {:.0}  Y {:.0} · Esc — отмена", pivot[0], pivot[1])
        };
        painter.text(
            center + Vec2::new(12.0, 20.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handle_priority_and_creature_rotation() {
        assert_eq!(hit([0.0, 0.0], true), Some(Handle::Free));
        assert_eq!(hit([42.0, 0.0], true), Some(Handle::X));
        assert_eq!(hit([0.0, -42.0], true), Some(Handle::Y));
        assert_eq!(hit([-42.0, 0.0], true), Some(Handle::Rotate));
        assert_eq!(hit([-42.0, 0.0], false), None);
        assert_eq!(hit([f32::NAN, 0.0], true), None);
    }
}
