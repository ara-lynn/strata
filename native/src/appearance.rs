//! Game-authored visual values compiled once into numeric palettes.
use crate::fog::FogSettings;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    foliage: FoliageFile,
    grass: GrassFile,
    fog: FogSettings,
    #[serde(default)]
    cave_relief: CaveRelief,
    #[serde(default)]
    player_light: PlayerLight,
    #[serde(default)]
    terrain_cut: TerrainCut,
    #[serde(default = "stone_tones_default")]
    stone_tones: [[u16; 3]; 5],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FoliageFile {
    green: [String; 8],
    gold: [String; 8],
    bark: [String; 8],
    needles: [String; 8],
    gold_period: u32,
    #[serde(default)]
    needle_history: Vec<[String; 8]>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrassFile {
    dry: [String; 4],
    wet: [String; 4],
    #[serde(default)]
    algae: Option<[String; 4]>,
    #[serde(default = "algae_height_default")]
    algae_height: [u8; 2],
    #[serde(default = "algae_width_default")]
    algae_width: u8,
    #[serde(default = "algae_stride_default")]
    algae_stride: u8,
    charred: String,
    side_leaf: String,
    charred_side_leaf: String,
    flower_stem: String,
    petals: [String; 4],
    flower_center: String,
    charred_flower: String,
}
#[derive(Clone, Serialize, PartialEq)]
pub struct Foliage {
    pub green: [u32; 8],
    pub gold: [u32; 8],
    pub bark: [u32; 8],
    pub needles: [u32; 8],
    pub gold_period: u32,
}
#[derive(Clone, Serialize, PartialEq)]
pub struct GrassColors {
    pub dry: [u32; 4],
    pub wet: [u32; 4],
    pub algae: [u32; 4],
    pub algae_height: [u8; 2],
    pub algae_width: u8,
    pub algae_stride: u8,
    pub charred: u32,
    pub side_leaf: u32,
    pub charred_side_leaf: u32,
    pub flower_stem: u32,
    pub petals: [u32; 4],
    pub flower_center: u32,
    pub charred_flower: u32,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct CaveRelief {
    pub shoulder_width: f32,
    pub shoulder_height: f32,
    pub shoulder_power: f32,
    pub relief_amplitude: f32,
    pub relief_scale: f32,
}
impl Default for CaveRelief {
    fn default() -> Self {
        Self {
            shoulder_width: 18.0,
            shoulder_height: 9.0,
            shoulder_power: 1.0,
            relief_amplitude: 0.3,
            relief_scale: 0.035,
        }
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerLight {
    pub radius: f32,
    pub intensity: f32,
    pub color: [f32; 3],
}
impl Default for PlayerLight {
    fn default() -> Self {
        Self {
            radius: 180.0,
            intensity: 1.45,
            color: [1.0, 0.9, 0.73],
        }
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct TerrainCut {
    pub depth: f32,
    pub edge_gain: f32,
}
impl Default for TerrainCut {
    fn default() -> Self {
        Self {
            depth: 40.0,
            edge_gain: 0.95,
        }
    }
}
#[derive(Clone, Serialize, PartialEq)]
pub struct Appearance {
    pub foliage: Foliage,
    pub grass: GrassColors,
    pub fog: FogSettings,
    pub cave_relief: CaveRelief,
    pub player_light: PlayerLight,
    pub terrain_cut: TerrainCut,
    pub stone_tones: [[u16; 3]; 5],
    /// Current and historical colors; old saved foliage keeps its needle style.
    pub needle_colors: Vec<u32>,
}
fn stone_tones_default() -> [[u16; 3]; 5] {
    [
        [80, 85, 120],
        [150, 155, 185],
        [205, 205, 230],
        [256, 256, 256],
        [306, 300, 284],
    ]
}
fn rgb(value: &str) -> Result<u32> {
    ensure!(
        value.len() == 7 && value.starts_with('#'),
        "expected #RRGGBB color"
    );
    let value = u32::from_str_radix(&value[1..], 16)?;
    ensure!(value != 0, "black is reserved for unpainted raster cells");
    Ok(value)
}
fn palette<const N: usize>(values: &[String; N]) -> Result<[u32; N]> {
    let mut result = [0; N];
    for (out, value) in result.iter_mut().zip(values) {
        *out = rgb(value)?;
    }
    Ok(result)
}
fn raw_legacy() -> &'static File {
    static LEGACY: OnceLock<File> = OnceLock::new();
    LEGACY.get_or_init(|| {
        serde_json::from_str(include_str!("../../games/strata/compat/appearance-v1.json"))
            .expect("legacy appearance")
    })
}
fn algae_height_default() -> [u8; 2] {
    raw_legacy().grass.algae_height
}
fn algae_width_default() -> u8 {
    raw_legacy().grass.algae_width
}
fn algae_stride_default() -> u8 {
    raw_legacy().grass.algae_stride
}
pub fn legacy() -> &'static Appearance {
    static LEGACY: OnceLock<Appearance> = OnceLock::new();
    LEGACY.get_or_init(|| compile(raw_legacy()).expect("legacy appearance values"))
}
fn compile(file: &File) -> Result<Appearance> {
    ensure!(file.version == 1, "unsupported appearance version");
    let light = file.player_light;
    let cut = file.terrain_cut;
    ensure!(
        light.radius.is_finite()
            && (32.0..=320.0).contains(&light.radius)
            && light.intensity.is_finite()
            && (0.0..=4.0).contains(&light.intensity)
            && light
                .color
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
        "invalid player light"
    );
    ensure!(
        cut.depth.is_finite()
            && (8.0..=64.0).contains(&cut.depth)
            && cut.edge_gain.is_finite()
            && (0.1..=1.5).contains(&cut.edge_gain),
        "invalid terrain cut"
    );
    let r = file.cave_relief;
    ensure!(
        [
            r.shoulder_width,
            r.shoulder_height,
            r.shoulder_power,
            r.relief_amplitude,
            r.relief_scale
        ]
        .iter()
        .all(|x| x.is_finite())
            && (8.0..=28.0).contains(&r.shoulder_width)
            && (0.0..=20.0).contains(&r.shoulder_height)
            && (0.5..=4.0).contains(&r.shoulder_power)
            && (0.0..=2.0).contains(&r.relief_amplitude)
            && (0.005..=0.1).contains(&r.relief_scale),
        "invalid cave relief"
    );
    ensure!(
        file.stone_tones.iter().flatten().all(|v| *v <= 512),
        "invalid stone tone gains"
    );
    let f = &file.foliage;
    ensure!(
        f.gold_period <= 64 && f.needle_history.len() <= 6,
        "invalid foliage variants/history"
    );
    for fog in [&file.fog.forest, &file.fog.caves] {
        ensure!(
            [fog.rear, fog.front]
                .iter()
                .all(|v| v.is_finite() && (0.0..=0.95).contains(v)),
            "invalid fog density"
        );
    }
    let foliage = Foliage {
        green: palette(&f.green)?,
        gold: palette(&f.gold)?,
        bark: palette(&f.bark)?,
        needles: palette(&f.needles)?,
        gold_period: f.gold_period,
    };
    let mut needle_colors = foliage.needles.to_vec();
    needle_colors.extend(palette(&raw_legacy().foliage.needles)?);
    for p in &f.needle_history {
        needle_colors.extend(palette(p)?);
    }
    needle_colors.sort_unstable();
    needle_colors.dedup();
    // Color-based styles are a legacy particle format; prevent ambiguous new palettes.
    let old_green = palette(&raw_legacy().foliage.green)?;
    let old_gold = palette(&raw_legacy().foliage.gold)?;
    ensure!(
        needle_colors.iter().all(|c| !foliage.green.contains(c)
            && !foliage.gold.contains(c)
            && !old_green.contains(c)
            && !old_gold.contains(c)),
        "needle and broadleaf colors must remain distinct"
    );
    let g = &file.grass;
    ensure!(
        (8..=48).contains(&g.algae_height[0])
            && (g.algae_height[0]..=48).contains(&g.algae_height[1])
            && (17..=31).contains(&g.algae_width)
            && g.algae_width % 2 == 1
            && (1..=12).contains(&g.algae_stride),
        "invalid algae dimensions/density"
    );
    let grass = GrassColors {
        dry: palette(&g.dry)?,
        wet: palette(&g.wet)?,
        algae: palette(
            g.algae
                .as_ref()
                .or(raw_legacy().grass.algae.as_ref())
                .unwrap_or(&g.wet),
        )?,
        algae_height: g.algae_height,
        algae_width: g.algae_width,
        algae_stride: g.algae_stride,
        charred: rgb(&g.charred)?,
        side_leaf: rgb(&g.side_leaf)?,
        charred_side_leaf: rgb(&g.charred_side_leaf)?,
        flower_stem: rgb(&g.flower_stem)?,
        petals: palette(&g.petals)?,
        flower_center: rgb(&g.flower_center)?,
        charred_flower: rgb(&g.charred_flower)?,
    };
    Ok(Appearance {
        foliage,
        grass,
        fog: file.fog.clone(),
        cave_relief: file.cave_relief,
        player_light: file.player_light,
        terrain_cut: file.terrain_cut,
        stone_tones: file.stone_tones,
        needle_colors,
    })
}
impl Appearance {
    pub fn parse(json: &str) -> Result<Self> {
        compile(&serde_json::from_str::<File>(json)?)
    }
    pub fn shader_constants(&self) -> String {
        let predicate = self
            .needle_colors
            .iter()
            .map(|c| format!("rgb==0x{c:06x}u"))
            .collect::<Vec<_>>()
            .join("||");
        let mut out = format!(
            "fn catalog_is_needle(rgb:u32)->bool{{return {predicate};}}\nconst ALGAE_MIN_HEIGHT:f32={}.0;\nconst ALGAE_HEIGHT_COUNT:f32={}.0;\nconst ALGAE_WIDTH:f32={}.0;\nconst CAVE_RELIEF:vec4<f32>=vec4<f32>({:?},{:?},{:?},{:?});\nconst CAVE_SHOULDER_POWER:f32={:?};\n",
            self.grass.algae_height[0],
            self.grass.algae_height[1] - self.grass.algae_height[0] + 1,
            self.grass.algae_width,
            self.cave_relief.shoulder_width,
            self.cave_relief.shoulder_height,
            self.cave_relief.relief_amplitude,
            self.cave_relief.relief_scale,
            self.cave_relief.shoulder_power
        );
        out.push_str(&format!("const PLAYER_LIGHT:vec4<f32>=vec4<f32>({:?},{:?},{:?},{:?});\nconst PLAYER_LIGHT_INTENSITY:f32={:?};\nconst TERRAIN_CUT:vec2<f32>=vec2<f32>({:?},{:?});\n",
            self.player_light.color[0],self.player_light.color[1],self.player_light.color[2],self.player_light.radius,
            self.player_light.intensity,self.terrain_cut.depth,self.terrain_cut.edge_gain));
        let tones = self
            .stone_tones
            .iter()
            .map(|c| format!("vec3<u32>({}u,{}u,{}u)", c[0], c[1], c[2]))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!(
            "const STONE_TONES:array<vec3<u32>,5>=array<vec3<u32>,5>({tones});\n"
        ));
        out
    }
}
