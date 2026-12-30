//! Native-resolution UI. Only the scene and asset preview use nearest pixel sampling.
use crate::app_storage::{DraftChoice, MapAction};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use strata_native::{
    editor::{Asset, Editor, MapTool},
    fracture::Raster,
    physics::PX,
    simulation::Simulation,
};
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[1] >= self.y && p[0] < self.x + self.w && p[1] < self.y + self.h
    }
}

#[cfg(test)]
#[test]
fn file_buttons_appear_only_in_editor_mode() {
    let sim = Simulation::new(137);
    let mut editor = Editor::default();
    let gameplay = Layout::new([1000, 800], 1.0, false);
    let name = "Лесная долина";
    let frame = build(&editor, &sim, &gameplay, [0.0, 0.0], name, "", None);
    assert!(frame.texts.iter().any(|text| text.value.contains(name)));
    assert!(
        !frame
            .hits
            .iter()
            .any(|hit| matches!(hit.action, Action::OpenFile | Action::Save | Action::SaveAs))
    );

    editor.enabled = true;
    let editing = Layout::new([1000, 800], 1.0, true);
    let frame = build(&editor, &sim, &editing, [0.0, 0.0], name, "", None);
    assert!(frame.texts.iter().any(|text| text.value.contains(name)));
    for action in [Action::OpenFile, Action::Save, Action::SaveAs] {
        assert!(frame.hits.iter().any(|hit| hit.action == action));
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Toggle,
    Run,
    Save,
    SaveAs,
    OpenFile,
    Draft(DraftChoice),
    Undo,
    Redo,
    Tool(MapTool),
    Tab(u8),
    Material(u8),
    Radius,
    Square(bool),
    Background(bool),
    Grid,
    Snap,
    Preset(u16),
    LibraryPage(i8),
    Width,
    Height,
    Seed,
    SeedPrev,
    SeedNext,
    Shuffle,
    Plane(i8),
    Shape(u8),
    Physics,
    GlowPanel,
    GlowIntensity,
    GlowRadius,
    GlowColor(u8),
    ApplyGlow,
    Destructible,
    Bare,
    Moss,
    Apply,
    Delete,
    Duplicate,
    ToPlayer,
    Day,
    Weather,
    FogZone(bool),
    FogColor(u8),
    FogDensity(bool),
    FogPreset(u32),
    FogReset,
    WorkLight,
    Navigate,
    Weapon(usize),
}
pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub dpi: f32,
    pub area: Rect,
    pub viewport: Rect,
    pub scale: f32,
    pub left: f32,
    pub right: f32,
}
impl Layout {
    pub fn new(size: [u32; 2], dpi: f32, editor: bool) -> Self {
        let width = size[0] as f32 / dpi;
        let height = size[1] as f32 / dpi;
        let left = 224.0;
        let right = 296.0;
        let area = if editor {
            Rect::new(
                left + 12.0,
                100.0,
                (width - left - right - 24.0).max(400.0 / dpi),
                (height - 140.0).max(300.0 / dpi),
            )
        } else {
            Rect::new(0.0, 50.0, width, (height - 108.0).max(300.0 / dpi))
        };
        let scale = ((area.w * dpi / 400.0).min(area.h * dpi / 300.0))
            .floor()
            .max(1.0);
        let viewport = Rect::new(
            (area.x * dpi + ((area.w * dpi - 400.0 * scale) * 0.5).floor()) / dpi,
            (area.y * dpi + ((area.h * dpi - 300.0 * scale) * 0.5).floor()) / dpi,
            400.0 * scale / dpi,
            300.0 * scale / dpi,
        );
        Self {
            width,
            height,
            dpi,
            area,
            viewport,
            scale: scale / dpi,
            left,
            right,
        }
    }
    pub fn world(&self, p: [f32; 2], camera: [f32; 2]) -> [f32; 2] {
        let camera = strata_native::camera::origin(camera);
        [
            camera[0] + (p[0] - self.viewport.x) / self.scale,
            camera[1] + (p[1] - self.viewport.y) / self.scale,
        ]
    }
    pub fn point(&self, p: [f32; 2], camera: [f32; 2]) -> [f32; 2] {
        let camera = strata_native::camera::origin(camera);
        [
            self.viewport.x + (p[0] - camera[0]) * self.scale,
            self.viewport.y + (p[1] - camera[1]) * self.scale,
        ]
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Quad {
    rect: [f32; 4],
    color: [f32; 4],
    uv: [f32; 4],
    options: [f32; 4],
}
struct Text {
    p: [f32; 2],
    size: u8,
    value: String,
    color: u32,
    max_width: Option<f32>,
}
pub struct Frame {
    quads: Vec<Quad>,
    texts: Vec<Text>,
    pub hits: Vec<Hit>,
    dpi: f32,
}
fn rgb(c: u32) -> [f32; 4] {
    [
        (c >> 16 & 255) as f32 / 255.0,
        (c >> 8 & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
        1.0,
    ]
}
const BG: u32 = 0x171c24;
const PANEL: u32 = 0x202731;
const LINE: u32 = 0x34404e;
const TEXT: u32 = 0xe8edf3;
const MUTED: u32 = 0x99a8b8;
const ACCENT: u32 = 0x69d7bd;
impl Frame {
    pub(crate) fn has_text(&self, text: &str) -> bool {
        self.texts.iter().any(|t| t.value == text)
    }
    fn new(dpi: f32) -> Self {
        Self {
            quads: Vec::new(),
            texts: Vec::new(),
            hits: Vec::new(),
            dpi,
        }
    }
    fn rect(&mut self, r: Rect, color: u32, radius: f32) {
        self.quads.push(Quad {
            rect: [
                r.x * self.dpi,
                r.y * self.dpi,
                r.w * self.dpi,
                r.h * self.dpi,
            ],
            color: rgb(color),
            uv: [0.0; 4],
            options: [radius * self.dpi, 0.0, 0.0, 0.0],
        });
    }
    fn outline(&mut self, r: Rect, color: u32, radius: f32) {
        self.rect(r, color, radius);
        self.quads.last_mut().unwrap().options[2] = self.dpi;
    }
    fn text(&mut self, x: f32, y: f32, size: u8, value: impl Into<String>, color: u32) {
        self.texts.push(Text {
            p: [x, y],
            size,
            value: value.into(),
            color,
            max_width: None,
        });
    }
    fn fitted_text(&mut self, r: Rect, size: u8, value: impl Into<String>, color: u32) {
        self.text(r.x, r.y, size, value, color);
        self.texts.last_mut().unwrap().max_width = Some(r.w);
    }
    fn button(
        &mut self,
        r: Rect,
        label: &str,
        action: Action,
        selected: bool,
        enabled: bool,
        mouse: [f32; 2],
    ) {
        let color = if !enabled {
            0x252d37
        } else if selected {
            0x355c57
        } else if r.contains(mouse) {
            0x3a4858
        } else {
            0x2c3643
        };
        self.rect(r, color, 6.0);
        if selected {
            self.outline(r, ACCENT, 6.0);
        }
        self.text(
            r.x + 10.0,
            r.y + (r.h - 14.0) * 0.5 - 1.0,
            14,
            label,
            if enabled { TEXT } else { 0x697887 },
        );
        self.texts.last_mut().unwrap().max_width = Some((r.w - 20.0).max(1.0));
        if enabled {
            self.hits.push(Hit { rect: r, action });
        }
    }
    fn slider(&mut self, area: Rect, label: &str, value: f32, range: [f32; 2], action: Action) {
        let (x, y, width) = (area.x, area.y, area.w);
        self.text(x, y, 12, label, MUTED);
        self.text(
            x + width - 45.0,
            y,
            12,
            if action == Action::GlowIntensity {
                format!("{value:.2}")
            } else {
                format!("{value:.0}")
            },
            TEXT,
        );
        let t = ((value - range[0]) / (range[1] - range[0]).max(1.0)).clamp(0.0, 1.0);
        let line = Rect::new(x, y + 26.0, width, 4.0);
        self.rect(line, LINE, 2.0);
        self.rect(Rect::new(x, line.y, width * t, 4.0), ACCENT, 2.0);
        self.rect(
            Rect::new(x + width * t - 6.0, line.y - 4.0, 12.0, 12.0),
            0xd5eee6,
            6.0,
        );
        if range[1] > range[0] {
            self.hits.push(Hit {
                rect: Rect::new(x, y + 15.0, width, 24.0),
                action,
            });
        }
    }
    fn check(&mut self, x: f32, y: f32, label: &str, on: bool, action: Action) {
        self.rect(
            Rect::new(x, y, 16.0, 16.0),
            if on { ACCENT } else { LINE },
            4.0,
        );
        if on {
            self.rect(Rect::new(x + 5.0, y + 5.0, 6.0, 6.0), 0x1d3e36, 2.0);
        }
        self.text(x + 25.0, y - 1.0, 14, label, TEXT);
        self.hits.push(Hit {
            rect: Rect::new(x, y - 3.0, 240.0, 24.0),
            action,
        });
    }
    fn sprite(&mut self, r: Rect, uv: [f32; 4], alpha: f32) {
        let mut color = [1.0; 4];
        color[3] = alpha;
        self.quads.push(Quad {
            rect: [
                r.x * self.dpi,
                r.y * self.dpi,
                r.w * self.dpi,
                r.h * self.dpi,
            ],
            color,
            uv,
            options: [0.0, 2.0, 0.0, 0.0],
        });
    }
    pub fn hit(&self, p: [f32; 2]) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.rect.contains(p))
    }
}

pub(super) fn draft_prompt(
    layout: &Layout,
    mouse: [f32; 2],
    action: &MapAction,
    editing: bool,
) -> Frame {
    let mut f = Frame::new(layout.dpi);
    f.rect(Rect::new(0.0, 0.0, layout.width, layout.height), BG, 0.0);
    f.quads.last_mut().unwrap().color[3] = 0.72;
    let panel = Rect::new(
        (layout.width - 496.0) * 0.5,
        (layout.height - 156.0) * 0.5,
        496.0,
        156.0,
    );
    f.rect(panel, PANEL, 10.0);
    f.outline(panel, LINE, 10.0);
    f.text(
        panel.x + 22.0,
        panel.y + 20.0,
        18,
        "Несохранённые правки",
        TEXT,
    );
    let question = match action {
        MapAction::Load(_) => "Сохранить текущую карту перед загрузкой?",
        MapAction::Close => "Сохранить текущую карту перед выходом?",
    };
    f.text(panel.x + 22.0, panel.y + 55.0, 14, question, MUTED);
    for (x, w, label, choice) in [
        (22.0, 108.0, "Отмена", DraftChoice::Cancel),
        (178.0, 164.0, "Не сохранять", DraftChoice::Discard),
        (
            352.0,
            122.0,
            if editing {
                "Сохранить"
            } else {
                "Сохранить как"
            },
            DraftChoice::Save,
        ),
    ] {
        f.button(
            Rect::new(panel.x + x, panel.y + 100.0, w, 34.0),
            label,
            Action::Draft(choice),
            choice == DraftChoice::Save,
            true,
            mouse,
        );
    }
    f
}
pub fn build(
    editor: &Editor,
    sim: &Simulation,
    layout: &Layout,
    mouse: [f32; 2],
    map_name: &str,
    status: &str,
    seed_input: Option<&str>,
) -> Frame {
    let mut f = Frame::new(layout.dpi);
    let w = layout.width;
    let h = layout.height;
    let vx = layout.viewport;
    if editor.enabled {
        if editor.grid {
            let start = sim.camera.map(|v| (v as i32).div_euclid(8) * 8);
            for x in (start[0]..start[0] + 408).step_by(8) {
                let p = layout.point([x as f32, sim.camera[1]], sim.camera);
                f.rect(Rect::new(p[0], vx.y, 0.5, vx.h), 0x45515a, 0.0);
            }
            for y in (start[1]..start[1] + 308).step_by(8) {
                let p = layout.point([sim.camera[0], y as f32], sim.camera);
                f.rect(Rect::new(vx.x, p[1], vx.w, 0.5), 0x45515a, 0.0);
            }
        }
        if let Some(id) = editor.selected
            && let Some(p) = sim.physics.props.iter().find(|p| p.id == id)
        {
            let b = &sim.physics.scene.bodies[p.handle];
            let t = b.translation() * PX;
            let a = b.rotation().angle();
            let hx = (a.cos().abs() * p.size[0] + a.sin().abs() * p.size[1]) * 0.5;
            let hy = (a.sin().abs() * p.size[0] + a.cos().abs() * p.size[1]) * 0.5;
            let q = layout.point([t.x - hx, t.y - hy], sim.camera);
            let r = Rect::new(q[0], q[1], hx * 2.0 * layout.scale, hy * 2.0 * layout.scale);
            f.outline(r, ACCENT, 2.0);
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                f.rect(
                    Rect::new(r.x + r.w * dx - 3.0, r.y + r.h * dy - 3.0, 6.0, 6.0),
                    ACCENT,
                    2.0,
                );
            }
        }
        if vx.contains(mouse) && editor.paused && !editor.waiting {
            if matches!(editor.tool, MapTool::Brush | MapTool::Erase) {
                let r = editor.radius as f32 * layout.scale;
                f.outline(
                    Rect::new(mouse[0] - r, mouse[1] - r, r * 2.0, r * 2.0),
                    if editor.tool == MapTool::Erase {
                        0xf2a68e
                    } else {
                        ACCENT
                    },
                    if editor.square { 0.0 } else { r },
                );
            } else if editor.tool == MapTool::Rectangle && editor.dragging {
                if let Some(p) = editor.stroke_start {
                    let p = layout.point(p.map(|v| v as f32), sim.camera);
                    f.outline(
                        Rect::new(
                            p[0].min(mouse[0]),
                            p[1].min(mouse[1]),
                            (p[0] - mouse[0]).abs(),
                            (p[1] - mouse[1]).abs(),
                        ),
                        ACCENT,
                        0.0,
                    );
                }
            } else if editor.tool == MapTool::Place
                && let Some(r) = &editor.preview
            {
                let q = [
                    mouse[0] + r.origin[0] as f32 * layout.scale,
                    mouse[1] + r.origin[1] as f32 * layout.scale,
                ];
                let r = Rect::new(
                    q[0],
                    q[1],
                    r.width as f32 * layout.scale,
                    r.height as f32 * layout.scale,
                );
                let clip = Rect::new(
                    r.x.max(vx.x),
                    r.y.max(vx.y),
                    (r.x + r.w).min(vx.x + vx.w) - r.x.max(vx.x),
                    (r.y + r.h).min(vx.y + vx.h) - r.y.max(vx.y),
                );
                if clip.w > 0.0 && clip.h > 0.0 {
                    f.sprite(
                        clip,
                        [
                            (clip.x - r.x) / r.w,
                            (clip.y - r.y) / r.h,
                            (clip.x + clip.w - r.x) / r.w,
                            (clip.y + clip.h - r.y) / r.h,
                        ],
                        0.48,
                    );
                }
            }
        }
        f.rect(Rect::new(0.0, 58.0, layout.left, h - 86.0), PANEL, 0.0);
        f.rect(
            Rect::new(w - layout.right, 58.0, layout.right, h - 86.0),
            PANEL,
            0.0,
        );
        f.fitted_text(
            Rect::new(layout.left + 16.0, 73.0, layout.area.w - 158.0, 18.0),
            12,
            format!("Карта  ·  {map_name}  /  16 384 × 5 120"),
            TEXT,
        );
        f.text(
            w - layout.right - 146.0,
            73.0,
            12,
            if editor.paused {
                "РЕДАКТИРОВАНИЕ"
            } else {
                "СИМУЛЯЦИЯ"
            },
            if editor.paused { MUTED } else { ACCENT },
        );
        f.outline(
            Rect::new(vx.x - 1.0, vx.y - 1.0, vx.w + 2.0, vx.h + 2.0),
            LINE,
            2.0,
        );
        f.text(16.0, 78.0, 12, "ИНСТРУМЕНТЫ", MUTED);
        for (i, (tool, label)) in [
            (MapTool::Brush, "Кисть  B"),
            (MapTool::Erase, "Ластик  E"),
            (MapTool::Rectangle, "Область  R"),
            (MapTool::Select, "Выбор  V"),
        ]
        .into_iter()
        .enumerate()
        {
            f.button(
                Rect::new(
                    14.0 + (i % 2) as f32 * 101.0,
                    103.0 + (i / 2) as f32 * 37.0,
                    94.0,
                    31.0,
                ),
                label,
                Action::Tool(tool),
                editor.tool == tool,
                true,
                mouse,
            );
        }
        for (i, label) in ["Рельеф", "Объекты", "Туман"].into_iter().enumerate() {
            f.button(
                Rect::new(14.0 + i as f32 * 68.0, 193.0, 63.0, 32.0),
                label,
                Action::Tab(i as u8),
                editor.tab == i as u8,
                true,
                mouse,
            );
        }
        if editor.tab == 0 {
            f.text(16.0, 245.0, 12, "МАТЕРИАЛЫ", MUTED);
            let catalog = strata_native::catalog::get();
            for (i, &mat) in catalog.palette.iter().enumerate() {
                let material = catalog.definition(mat);
                let label = material.name.as_str();
                let color = material.editor_color;
                let x = 14.0 + (i % 2) as f32 * 101.0;
                let y = 269.0 + (i / 2) as f32 * 37.0;
                f.button(
                    Rect::new(x, y, 94.0, 31.0),
                    "",
                    Action::Material(mat),
                    editor.material == mat,
                    true,
                    mouse,
                );
                f.rect(Rect::new(x + 8.0, y + 10.0, 10.0, 10.0), color, 3.0);
                f.text(x + 23.0, y + 7.0, 12, label, TEXT);
            }
        } else if editor.tab == 2 {
            f.text(16.0, 245.0, 12, "ОБЛАСТЬ ТУМАНА", MUTED);
            for (i, label) in ["Лес / поверхность", "Пещеры"].into_iter().enumerate()
            {
                f.button(
                    Rect::new(14.0, 270.0 + i as f32 * 42.0, 195.0, 34.0),
                    label,
                    Action::FogZone(i == 1),
                    editor.fog_caves == (i == 1),
                    true,
                    mouse,
                );
            }
            f.text(17.0, 382.0, 12, "Цвет и плотность сохраняются", MUTED);
            f.text(17.0, 403.0, 12, "вместе с картой.", MUTED);
            f.text(17.0, 440.0, 12, "Переход между областями", MUTED);
            f.text(17.0, 461.0, 12, "плавный, по глубине мира.", MUTED);
        } else {
            f.text(16.0, 245.0, 12, "РАЗМЕСТИТЬ НА КАРТЕ", MUTED);
            let catalog = strata_native::catalog::get();
            let page = editor.library_page.min((catalog.presets.len() - 1) / 8);
            for (index, preset) in catalog.presets.iter().enumerate().skip(page * 8).take(8) {
                let i = index % 8;
                f.button(
                    Rect::new(
                        14.0 + (i % 2) as f32 * 101.0,
                        270.0 + (i / 2) as f32 * 41.0,
                        94.0,
                        35.0,
                    ),
                    &preset.name,
                    Action::Preset(index as u16),
                    editor.spec.asset == preset.generator
                        && editor
                            .spec
                            .preset_id
                            .as_deref()
                            .is_none_or(|id| id == preset.id)
                        && editor.tool == MapTool::Place,
                    true,
                    mouse,
                );
            }
            if catalog.presets.len() > 8 {
                for (x, label, direction, enabled) in [
                    (14.0, "←", -1, page > 0),
                    (116.0, "→", 1, (page + 1) * 8 < catalog.presets.len()),
                ] {
                    f.button(
                        Rect::new(x, 436.0, 94.0, 25.0),
                        label,
                        Action::LibraryPage(direction),
                        false,
                        enabled,
                        mouse,
                    );
                }
            }
            f.text(17.0, 470.0, 12, "ЛКМ — поставить или выбрать", MUTED);
            f.text(17.0, 491.0, 12, "Перетаскивание — переместить", MUTED);
        }
        f.button(
            Rect::new(14.0, h - 202.0, 94.0, 31.0),
            "К игроку",
            Action::ToPlayer,
            false,
            true,
            mouse,
        );
        f.button(
            Rect::new(115.0, h - 202.0, 94.0, 31.0),
            "Дождь",
            Action::Weather,
            sim.weather.enabled,
            true,
            mouse,
        );
        f.check(17.0, h - 160.0, "Сетка 8 px", editor.grid, Action::Grid);
        f.check(
            17.0,
            h - 131.0,
            "Привязка к сетке",
            editor.snap,
            Action::Snap,
        );
        f.check(
            17.0,
            h - 102.0,
            "Рабочий свет",
            editor.work_light,
            Action::WorkLight,
        );
        f.text(17.0, h - 61.0, 12, "ПКМ / средняя — панорама", MUTED);
        let x = w - layout.right + 20.0;
        let pw = layout.right - 40.0;
        if editor.tab == 2 {
            f.text(x, 78.0, 18, "Цветная дымка", TEXT);
            let profile = if editor.fog_caves {
                sim.map_metadata.fog.caves
            } else {
                sim.map_metadata.fog.forest
            };
            let color = (profile.color[0] as u32) << 16
                | (profile.color[1] as u32) << 8
                | profile.color[2] as u32;
            f.rect(Rect::new(x, 116.0, pw, 64.0), color, 8.0);
            for (i, c) in [0x689eb9, 0x783a34, 0x7b956d, 0x8a8791]
                .into_iter()
                .enumerate()
            {
                f.button(
                    Rect::new(
                        x + i as f32 * (pw + 6.0) / 4.0,
                        193.0,
                        (pw - 18.0) / 4.0,
                        30.0,
                    ),
                    "",
                    Action::FogPreset(c),
                    color == c,
                    editor.paused && !editor.waiting,
                    mouse,
                );
                f.rect(
                    Rect::new(
                        x + 8.0 + i as f32 * (pw + 6.0) / 4.0,
                        201.0,
                        (pw - 18.0) / 4.0 - 16.0,
                        14.0,
                    ),
                    c,
                    3.0,
                );
            }
            for (i, label) in ["Красный", "Зелёный", "Синий"].into_iter().enumerate()
            {
                f.slider(
                    Rect::new(x, 245.0 + i as f32 * 53.0, pw, 40.0),
                    label,
                    profile.color[i] as f32,
                    [0.0, 255.0],
                    Action::FogColor(i as u8),
                );
            }
            f.slider(
                Rect::new(x, 421.0, pw, 40.0),
                "Задний план, %",
                profile.rear * 100.0,
                [0.0, 95.0],
                Action::FogDensity(false),
            );
            f.slider(
                Rect::new(x, 479.0, pw, 40.0),
                "Передний план, %",
                profile.front * 100.0,
                [0.0, 95.0],
                Action::FogDensity(true),
            );
            f.button(
                Rect::new(x, 548.0, pw, 32.0),
                "Вернуть исходный туман",
                Action::FogReset,
                false,
                editor.paused && !editor.waiting,
                mouse,
            );
            f.text(x, 604.0, 12, "Игровой план сохраняет свой цвет.", MUTED);
            f.text(x, 627.0, 12, "Освещение влияет на цвет дымки.", MUTED);
        } else if editor.tab == 1 {
            f.text(
                x,
                78.0,
                18,
                if let Some(id) = editor.selected {
                    format!("Объект #{id}")
                } else {
                    "Новый объект".into()
                },
                TEXT,
            );
            f.button(
                Rect::new(x + pw - 90.0, 76.0, 90.0, 27.0),
                "Свечение",
                Action::GlowPanel,
                editor.glow_panel,
                true,
                mouse,
            );
            if editor.glow_panel {
                f.text(x, 125.0, 12, "ЦВЕТНОЙ ОРЕОЛ", MUTED);
                f.slider(
                    Rect::new(x, 155.0, pw, 40.0),
                    "Интенсивность (0 — выкл.)",
                    editor.spec.glow.intensity,
                    [0.0, 8.0],
                    Action::GlowIntensity,
                );
                f.slider(
                    Rect::new(x, 215.0, pw, 40.0),
                    "Радиус, px",
                    editor.spec.glow.radius,
                    [1.0, 16.0],
                    Action::GlowRadius,
                );
                for (i, label) in ["Красный", "Зелёный", "Синий"].into_iter().enumerate()
                {
                    f.slider(
                        Rect::new(x, 285.0 + i as f32 * 55.0, pw, 40.0),
                        label,
                        editor.spec.glow.color[i] as f32,
                        [0.0, 255.0],
                        Action::GlowColor(i as u8),
                    );
                }
                let c = editor.spec.glow.color;
                let color = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
                f.rect(Rect::new(x, 460.0, pw, 32.0), color, 6.0);
                f.button(
                    Rect::new(x, 520.0, pw, 34.0),
                    if editor.selected.is_some() {
                        "Применить свечение"
                    } else {
                        "Размещать на карте"
                    },
                    if editor.selected.is_some() {
                        Action::ApplyGlow
                    } else {
                        Action::Tool(MapTool::Place)
                    },
                    false,
                    editor.paused
                        && !editor.waiting
                        && (editor.selected.is_none() || editor.glow_dirty),
                    mouse,
                );
                f.text(x, 580.0, 12, "Закрытый источник не светится", MUTED);
                f.text(x, 603.0, 12, "сквозь перекрывающие объекты.", MUTED);
            } else {
                let boxr = Rect::new(x, 112.0, pw, 174.0);
                f.rect(boxr, 0x171e26, 7.0);
                f.rect(
                    Rect::new(x + 12.0, boxr.y + boxr.h - 18.0, pw - 24.0, 1.0),
                    LINE,
                    0.0,
                );
                if let Some(r) = &editor.preview {
                    let s = ((pw - 32.0) / r.width as f32)
                        .min(145.0 / r.height as f32)
                        .min(2.0);
                    f.sprite(
                        Rect::new(
                            x + (pw - r.width as f32 * s) * 0.5,
                            boxr.y + boxr.h - 19.0 - r.height as f32 * s,
                            r.width as f32 * s,
                            r.height as f32 * s,
                        ),
                        [0.0, 0.0, 1.0, 1.0],
                        1.0,
                    );
                }
                f.slider(
                    Rect::new(x, 305.0, pw, 40.0),
                    "Ширина, px",
                    editor.spec.width as f32,
                    editor.spec.width_range(),
                    Action::Width,
                );
                f.slider(
                    Rect::new(x, 357.0, pw, 40.0),
                    "Высота, px",
                    editor.spec.height as f32,
                    editor.spec.height_range(),
                    Action::Height,
                );
                f.text(x, 412.0, 12, "ВАРИАНТ / SEED", MUTED);
                f.button(
                    Rect::new(x, 434.0, 32.0, 30.0),
                    "−",
                    Action::SeedPrev,
                    false,
                    true,
                    mouse,
                );
                f.button(
                    Rect::new(x + 38.0, 434.0, pw - 112.0, 30.0),
                    seed_input.unwrap_or(&editor.spec.seed.to_string()),
                    Action::Seed,
                    seed_input.is_some(),
                    true,
                    mouse,
                );
                f.button(
                    Rect::new(x + pw - 68.0, 434.0, 30.0, 30.0),
                    "+",
                    Action::SeedNext,
                    false,
                    true,
                    mouse,
                );
                f.button(
                    Rect::new(x + pw - 32.0, 434.0, 32.0, 30.0),
                    "rnd",
                    Action::Shuffle,
                    false,
                    true,
                    mouse,
                );
                let mut y = 484.0;
                if editor.spec.asset == Asset::Tree {
                    for (i, label) in ["Прямое", "Кривое", "Раздвоенное", "Высокое"]
                        .into_iter()
                        .enumerate()
                    {
                        f.button(
                            Rect::new(
                                x + (i % 2) as f32 * (pw + 6.0) * 0.5,
                                y + (i / 2) as f32 * 35.0,
                                (pw - 6.0) * 0.5,
                                29.0,
                            ),
                            label,
                            Action::Shape(i as u8),
                            editor.spec.shape == i as u8,
                            true,
                            mouse,
                        );
                    }
                    y += 79.0;
                }
                if editor.spec.asset.plant() {
                    f.check(x, y, "Без листвы", editor.spec.bare, Action::Bare);
                } else if matches!(editor.spec.asset, Asset::Boulder | Asset::Cliff) {
                    f.check(x, y, "Мох на поверхности", editor.spec.moss, Action::Moss);
                }
                y += 32.0;
                f.check(x, y, "Физика", editor.spec.physics_enabled, Action::Physics);
                f.check(
                    x + pw * 0.5,
                    y,
                    "Разрушаемый",
                    editor.spec.destructible,
                    Action::Destructible,
                );
                y += 32.0;
                f.text(x, y, 12, "ПЛАН РАЗМЕЩЕНИЯ", MUTED);
                y += 23.0;
                for (i, (plane, label)) in [(-1, "Задний"), (0, "Игровой"), (1, "Передний")]
                    .into_iter()
                    .enumerate()
                {
                    f.button(
                        Rect::new(x + i as f32 * (pw + 6.0) / 3.0, y, (pw - 12.0) / 3.0, 30.0),
                        label,
                        Action::Plane(plane),
                        editor.spec.plane == plane,
                        !(plane == 0 && editor.spec.asset.plant()),
                        mouse,
                    );
                }
                y += 43.0;
                f.button(
                    Rect::new(x, y, pw, 33.0),
                    if editor.selected.is_some() {
                        "Применить свойства"
                    } else {
                        "Размещать на карте"
                    },
                    if editor.selected.is_some() {
                        Action::Apply
                    } else {
                        Action::Tool(MapTool::Place)
                    },
                    false,
                    editor.paused
                        && !editor.waiting
                        && (editor.selected.is_none() || editor.object_dirty),
                    mouse,
                );
                if editor.selected.is_some() {
                    f.button(
                        Rect::new(x, y + 42.0, (pw - 8.0) * 0.5, 31.0),
                        "Дубликат",
                        Action::Duplicate,
                        false,
                        editor.paused && !editor.waiting,
                        mouse,
                    );
                    f.button(
                        Rect::new(x + (pw + 8.0) * 0.5, y + 42.0, (pw - 8.0) * 0.5, 31.0),
                        "Удалить",
                        Action::Delete,
                        false,
                        editor.paused && !editor.waiting,
                        mouse,
                    );
                }
            }
        } else {
            f.text(x, 78.0, 18, "Свойства кисти", TEXT);
            let material = strata_native::catalog::get().definition(editor.material);
            let label = material.name.as_str();
            f.text(x, 115.0, 14, label, ACCENT);
            f.rect(Rect::new(x, 150.0, pw, 132.0), 0x171e26, 8.0);
            let radius = (editor.radius as f32).min(42.0);
            f.rect(
                Rect::new(
                    x + pw * 0.5 - radius,
                    216.0 - radius,
                    radius * 2.0,
                    radius * 2.0,
                ),
                material.editor_color,
                if editor.square { 0.0 } else { radius },
            );
            f.slider(
                Rect::new(x, 306.0, pw, 40.0),
                "Радиус кисти, px",
                editor.radius as f32,
                [1.0, 48.0],
                Action::Radius,
            );
            f.button(
                Rect::new(x, 365.0, (pw - 6.0) * 0.5, 32.0),
                "Круг",
                Action::Square(false),
                !editor.square,
                true,
                mouse,
            );
            f.button(
                Rect::new(x + (pw + 6.0) * 0.5, 365.0, (pw - 6.0) * 0.5, 32.0),
                "Квадрат",
                Action::Square(true),
                editor.square,
                true,
                mouse,
            );
            f.text(x, 425.0, 12, "СЛОЙ КАРТЫ", MUTED);
            f.button(
                Rect::new(x, 450.0, pw, 33.0),
                "Ландшафт / коллизия",
                Action::Background(false),
                !editor.background,
                true,
                mouse,
            );
            f.button(
                Rect::new(x, 491.0, pw, 33.0),
                "Фон пещеры",
                Action::Background(true),
                editor.background,
                editor.material != 255,
                mouse,
            );
            f.text(x, 560.0, 12, "B — кисть    E — ластик", MUTED);
            f.text(x, 583.0, 12, "R — прямоугольная область", MUTED);
            f.text(x, 606.0, 12, "V — выбор и перенос объектов", MUTED);
            f.text(x, 629.0, 12, "Колесо — размер кисти", MUTED);
            let map = Rect::new(x, h - 144.0, pw, 90.0);
            f.text(
                x,
                map.y - 23.0,
                12,
                "ОБЗОР МИРА  ·  нажмите для перехода",
                MUTED,
            );
            f.rect(map, 0x15202b, 5.0);
            for i in 0..64 {
                let wx = i * strata_native::terrain::WIDTH / 64;
                let surface = sim.world.terrain.surface(wx) as f32
                    / strata_native::terrain::HEIGHT as f32
                    * map.h;
                f.rect(
                    Rect::new(
                        map.x + i as f32 * map.w / 64.0,
                        map.y + surface,
                        map.w / 64.0 + 0.1,
                        map.h - surface,
                    ),
                    0x4a4b40,
                    0.0,
                );
            }
            f.outline(
                Rect::new(
                    map.x + sim.camera[0] / 16384.0 * map.w,
                    map.y + sim.camera[1] / 5120.0 * map.h,
                    (400.0 / 16384.0 * map.w).max(4.0),
                    (300.0 / 5120.0 * map.h).max(4.0),
                ),
                ACCENT,
                1.0,
            );
            f.hits.push(Hit {
                rect: map,
                action: Action::Navigate,
            });
        }
    }
    f.rect(Rect::new(0.0, 0.0, w, 58.0), BG, 0.0);
    f.rect(Rect::new(0.0, 57.0, w, 1.0), LINE, 0.0);
    f.text(18.0, 14.0, 24, "STRATA", TEXT);
    if editor.has_unsaved_changes() {
        f.text(105.0, 15.0, 18, "*", ACCENT);
    }
    f.button(
        Rect::new(132.0, 14.0, 112.0, 32.0),
        "Редактор  Tab",
        Action::Toggle,
        editor.enabled,
        true,
        mouse,
    );
    if editor.enabled {
        f.button(
            Rect::new(259.0, 14.0, 100.0, 32.0),
            if editor.paused {
                "Тест"
            } else {
                "Стоп"
            },
            Action::Run,
            !editor.paused,
            !editor.waiting,
            mouse,
        );
        f.button(
            Rect::new(370.0, 14.0, 84.0, 32.0),
            "Отменить",
            Action::Undo,
            false,
            editor.paused && editor.can_undo(),
            mouse,
        );
        f.button(
            Rect::new(462.0, 14.0, 84.0, 32.0),
            "Вернуть",
            Action::Redo,
            false,
            editor.paused && editor.can_redo(),
            mouse,
        );
    } else {
        f.text(
            265.0,
            21.0,
            14,
            format!("Здоровье  {:.0}  ·  {}", sim.hp, sim.weapon.name()),
            MUTED,
        );
        f.fitted_text(
            Rect::new(w * 0.52, 21.0, w * 0.48 - 114.0, 20.0),
            14,
            format!("Мир  ·  {map_name}"),
            TEXT,
        );
    }
    f.button(
        Rect::new(
            w - if editor.enabled { 450.0 } else { 98.0 },
            14.0,
            80.0,
            32.0,
        ),
        if sim.night { "Ночь" } else { "День" },
        Action::Day,
        false,
        true,
        mouse,
    );
    if editor.enabled {
        let can_save = editor.paused && !editor.waiting;
        for (x, width, label, action, enabled) in [
            (362.0, 112.0, "Открыть файл", Action::OpenFile, true),
            (242.0, 100.0, "Сохранить", Action::Save, can_save),
            (134.0, 116.0, "Сохранить как", Action::SaveAs, can_save),
        ] {
            f.button(
                Rect::new(w - x, 14.0, width, 32.0),
                label,
                action,
                action == Action::Save,
                enabled,
                mouse,
            );
        }
    }
    f.rect(Rect::new(0.0, h - 28.0, w, 28.0), BG, 0.0);
    let p = layout.world(mouse, sim.camera);
    f.text(
        16.0,
        h - 22.0,
        12,
        if status.is_empty() {
            if editor.has_unsaved_changes() {
                "Есть несохранённые правки"
            } else {
                &editor.message
            }
        } else {
            status
        },
        MUTED,
    );
    f.text(
        w - 252.0,
        h - 22.0,
        12,
        format!(
            "x {:.0}   y {:.0}   ·   {:.0}×",
            p[0],
            p[1],
            layout.scale * layout.dpi
        ),
        MUTED,
    );
    if !editor.enabled {
        for (i, weapon) in strata_native::weapons::Weapon::ALL.into_iter().enumerate() {
            let count = strata_native::weapons::Weapon::ALL.len();
            let columns = ((w - 24.0) / 118.0).floor().max(1.0) as usize;
            let columns = columns.min(count);
            let width = ((w - 24.0) / columns as f32 - 6.0).min(112.0);
            let rows = count.div_ceil(columns);
            let row = i / columns;
            let in_row = (count - row * columns).min(columns);
            let x = (w - in_row as f32 * (width + 6.0) + 6.0) * 0.5
                + (i % columns) as f32 * (width + 6.0);
            let y = h - 70.0 - (rows - 1 - row) as f32 * 38.0;
            f.button(
                Rect::new(x, y, width, 32.0),
                &weapon.name(),
                Action::Weapon(i),
                sim.weapon == weapon,
                true,
                mouse,
            );
        }
    }
    if editor.waiting {
        f.rect(
            Rect::new(layout.area.x + 20.0, layout.area.y + 20.0, 262.0, 42.0),
            PANEL,
            8.0,
        );
        f.text(
            layout.area.x + 34.0,
            layout.area.y + 32.0,
            14,
            "Подготовка данных редактора…",
            TEXT,
        );
    }
    f
}
struct Glyph {
    uv: [f32; 4],
    bounds: [f32; 4],
    advance: f32,
}
pub struct UiRenderer {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    buffer: wgpu::Buffer,
    preview: wgpu::Texture,
    font: FontArc,
    glyphs: HashMap<(char, u8), Glyph>,
    dpi: f32,
    count: u32,
    revision: u64,
    font_texture: wgpu::Texture,
}
impl UiRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let font = [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
            "C:/Windows/Fonts/arial.ttf",
        ]
        .iter()
        .find_map(|path| {
            std::fs::read(path)
                .ok()
                .and_then(|bytes| FontArc::try_from_vec(bytes).ok())
        })
        .unwrap_or_else(|| {
            FontArc::try_from_slice(include_bytes!("../../engine-data/ui/Cantarell-Regular.ttf"))
                .expect("bundled fallback font")
        });
        let font_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native DPI font atlas"),
            size: wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let preview = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("editor asset preview"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("UI window pixels"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vector UI quads and native text"),
            size: std::mem::size_of::<Quad>() as u64 * 32768,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("native resolution UI"),
            source: wgpu::ShaderSource::Wgsl(include_str!("editor_ui.wgsl").into()),
        });
        let pipeline=device.create_render_pipeline(&wgpu::RenderPipelineDescriptor{label:Some("native resolution editor overlay"),layout:None,vertex:wgpu::VertexState{module:&shader,entry_point:Some("vertex"),compilation_options:Default::default(),buffers:&[Some(wgpu::VertexBufferLayout{array_stride:std::mem::size_of::<Quad>() as u64,step_mode:wgpu::VertexStepMode::Instance,attributes:&wgpu::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4]})]},primitive:Default::default(),depth_stencil:None,multisample:Default::default(),fragment:Some(wgpu::FragmentState{module:&shader,entry_point:Some("fragment"),compilation_options:Default::default(),targets:&[Some(wgpu::ColorTargetState{format,blend:Some(wgpu::BlendState::ALPHA_BLENDING),write_mask:wgpu::ColorWrites::ALL})]}),multiview_mask:None,cache:None});
        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("antialiased UI text"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let nearest = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("editor UI textures"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &font_texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&linear),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &preview.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&nearest),
                },
            ],
        });
        let mut result = Self {
            pipeline,
            bind,
            uniform,
            buffer,
            preview,
            font,
            glyphs: HashMap::new(),
            dpi: 0.0,
            count: 0,
            revision: 0,
            font_texture,
        };
        result.fonts(queue, 1.0);
        result
    }
    fn fonts(&mut self, queue: &wgpu::Queue, dpi: f32) {
        self.glyphs.clear();
        let mut pixels = vec![0u8; 2048 * 2048];
        let (mut x, mut y, mut row) = (1usize, 1usize, 0usize);
        let chars: Vec<_> = (32..=126)
            .chain(0x400..=0x45f)
            .chain([
                0x00d7, 0x2212, 0x21bb, 0x25b6, 0x25a0, 0x2026, 0x00b7, 0x2014,
            ])
            .filter_map(char::from_u32)
            .collect();
        for size in [12u8, 14, 18, 24] {
            let scaled = self.font.as_scaled(PxScale::from(size as f32 * dpi));
            for &ch in &chars {
                let id = self.font.glyph_id(ch);
                let glyph =
                    id.with_scale_and_position(size as f32 * dpi, point(0.0, scaled.ascent()));
                let advance = scaled.h_advance(id);
                if let Some(outline) = self.font.outline_glyph(glyph) {
                    let bounds = outline.px_bounds();
                    let w = bounds.width().ceil() as usize;
                    let h = bounds.height().ceil() as usize;
                    if x + w + 1 >= 2048 {
                        x = 1;
                        y += row + 2;
                        row = 0;
                    }
                    if y + h + 1 >= 2048 {
                        continue;
                    }
                    outline.draw(|xx, yy, coverage| {
                        pixels[(y + yy as usize) * 2048 + x + xx as usize] =
                            (coverage * 255.0) as u8
                    });
                    self.glyphs.insert(
                        (ch, size),
                        Glyph {
                            uv: [
                                x as f32 / 2048.0,
                                y as f32 / 2048.0,
                                (x + w) as f32 / 2048.0,
                                (y + h) as f32 / 2048.0,
                            ],
                            bounds: [bounds.min.x, bounds.min.y, w as f32, h as f32],
                            advance,
                        },
                    );
                    x += w + 2;
                    row = row.max(h);
                } else {
                    self.glyphs.insert(
                        (ch, size),
                        Glyph {
                            uv: [0.0; 4],
                            bounds: [0.0; 4],
                            advance,
                        },
                    );
                }
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.font_texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2048),
                rows_per_image: Some(2048),
            },
            wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1,
            },
        );
        self.dpi = dpi;
    }
    pub fn has_cyrillic(&self) -> bool {
        self.font.glyph_id('Я').0 != 0 && self.font.glyph_id('ж').0 != 0
    }
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        frame: &mut Frame,
        size: [u32; 2],
        raster: Option<&Raster>,
        revision: u64,
    ) {
        if (frame.dpi - self.dpi).abs() > 0.01 {
            self.fonts(queue, frame.dpi);
        }
        if revision != self.revision {
            let mut data = vec![0u8; 512 * 512 * 4];
            if let Some(r) = raster {
                for y in 0..r.height.min(512) {
                    for x in 0..r.width.min(512) {
                        let i = y * r.width + x;
                        if r.cells[i] == 0 {
                            continue;
                        }
                        let c = r.colors.get(i).copied().unwrap_or(0x7d8d83);
                        let j = (y * 512 + x) * 4;
                        data[j..j + 4].copy_from_slice(&[
                            (c >> 16) as u8,
                            (c >> 8) as u8,
                            c as u8,
                            255,
                        ]);
                    }
                }
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.preview,
                    mip_level: 0,
                    origin: Default::default(),
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(512 * 4),
                    rows_per_image: Some(512),
                },
                wgpu::Extent3d {
                    width: 512,
                    height: 512,
                    depth_or_array_layers: 1,
                },
            );
            self.revision = revision;
        }
        if let Some(r) = raster {
            for q in &mut frame.quads {
                if q.options[1] == 2.0 {
                    q.uv[0] *= r.width as f32 / 512.0;
                    q.uv[2] *= r.width as f32 / 512.0;
                    q.uv[1] *= r.height as f32 / 512.0;
                    q.uv[3] *= r.height as f32 / 512.0;
                }
            }
        }
        for text in &frame.texts {
            let mut x = text.p[0] * frame.dpi;
            let y = text.p[1] * frame.dpi;
            let glyphs = text.value.chars().filter_map(|ch| {
                self.glyphs
                    .get(&(ch, text.size))
                    .or_else(|| self.glyphs.get(&('?', text.size)))
            });
            let width = text.max_width.map_or(f32::INFINITY, |w| w * frame.dpi);
            let ellipsis = self.glyphs.get(&('…', text.size)).filter(|glyph| {
                glyph.advance <= width && glyphs.clone().map(|g| g.advance).sum::<f32>() > width
            });
            let text_width = width - ellipsis.map_or(0.0, |g| g.advance);
            let mut used = 0.0;
            let visible = glyphs.take_while(|glyph| {
                used += glyph.advance;
                used <= text_width
            });
            for g in visible.chain(ellipsis) {
                if g.bounds[2] > 0.0 {
                    frame.quads.push(Quad {
                        rect: [
                            (x + g.bounds[0]).round(),
                            (y + g.bounds[1]).round(),
                            g.bounds[2],
                            g.bounds[3],
                        ],
                        color: rgb(text.color),
                        uv: g.uv,
                        options: [0.0, 1.0, 0.0, 0.0],
                    });
                }
                x += g.advance;
            }
        }
        frame.quads.truncate(32768);
        self.count = frame.quads.len() as u32;
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&frame.quads));
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::cast_slice(&[size[0] as f32, size[1] as f32, 0.0, 0.0]),
        );
    }
    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        if self.count == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("full resolution editor interface"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..self.count);
    }
}
