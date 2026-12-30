//! STRATA's game-content adapter. Engine algorithms do not depend on this module.
//! The initial physical catalog stays immutable; live presentation uses an Arc snapshot.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
};
pub const SPRITES: [&str; 9] = [
    "guide",
    "kikimora",
    "leshy",
    "fox",
    "poludnitsa",
    "hare",
    "wolf",
    "raven",
    "magpie",
];
const MANIFEST: &str = include_str!("../../games/strata/game.json");
static INITIAL: OnceLock<GamePack> = OnceLock::new();
static LIVE: OnceLock<RwLock<Arc<LiveData>>> = OnceLock::new();

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<String>,
    pub version: u32,
    pub id: String,
    pub name: String,
    pub materials: String,
    pub objects: String,
    pub actors: String,
    pub weapons: String,
    pub world: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActorDef {
    /// Voluntary ground navigation avoids deep water; impulses remain physical.
    #[serde(default)]
    pub avoid_water: bool,
    #[serde(default)]
    pub physics: Option<ActorPhysics>,
    pub id: String,
    pub path: String,
    pub frame: [usize; 2],
    pub frames: usize,
    pub rows: usize,
    pub body: [f32; 2],
    pub horizontal: bool,
    pub draw_offset: [f32; 2],
    pub corpse_half: f32,
    pub foot_adjust: Vec<u8>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActorPhysics {
    /// Aggregate linear resistance of the whole actor, in mass units / second.
    #[serde(default)]
    pub flow_resistance: f32,
    #[serde(default)]
    pub water_resistance: f32,
    pub mass: f32,
    pub gravity_scale: f32,
    pub field_response: crate::engine::material::FieldResponse,
    pub field_decay: f32,
}
impl ActorPhysics {
    fn valid(self) -> bool {
        self.flow_resistance.is_finite()
            && (0.0..=10000.0).contains(&self.flow_resistance)
            && self.water_resistance.is_finite()
            && (0.0..=10000.0).contains(&self.water_resistance)
            && self.mass.is_finite()
            && (0.01..=10000.0).contains(&self.mass)
            && self.gravity_scale.is_finite()
            && (0.0..=8.0).contains(&self.gravity_scale)
            && self.field_response.valid()
            && self.field_decay.is_finite()
            && (0.0..=60.0).contains(&self.field_decay)
    }
}
impl ActorDef {
    #[inline]
    pub fn physics(&self) -> &ActorPhysics {
        self.physics.as_ref().expect("validated actor physics")
    }
}
fn legacy_actor_physics() -> &'static [ActorPhysics; 9] {
    static DEFAULTS: OnceLock<[ActorPhysics; 9]> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../games/strata/compat/actor-physics-v1.json"
        ))
        .expect("legacy actor physics")
    })
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Actors {
    version: u32,
    actors: Vec<ActorDef>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WeaponDef {
    pub id: crate::weapons::Weapon,
    pub name: String,
    pub cooldown: f32,
    pub blast_radius: f32,
    pub projectile_speed: f32,
    pub projectile_lifetime: f32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weapons {
    #[serde(default)]
    gravity_gun: crate::gravity_gun::Settings,
    #[serde(default)]
    blast_impulse: crate::weapon_data::BlastImpulseProfile,
    version: u32,
    weapons: Vec<WeaponDef>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StarterObject {
    pub kind: crate::physics::BodyKind,
    pub x: i32,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NoiseTerm {
    pub scale: f64,
    pub y: f64,
    pub amplitude: f64,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SurfaceDef {
    pub base_height: f64,
    pub biome_scale: f64,
    pub blend_start: f64,
    pub blend_width: f64,
    pub forest_fbm: NoiseTerm,
    pub forest_detail: NoiseTerm,
    pub forest_micro: NoiseTerm,
    pub clearing: NoiseTerm,
}
impl SurfaceDef {
    pub fn valid(self) -> bool {
        self.base_height.is_finite()
            && (32.0..=512.0).contains(&self.base_height)
            && self.forest_fbm.amplitude
                + self.forest_detail.amplitude
                + self.forest_micro.amplitude
                <= 384.0
            && self.biome_scale.is_finite()
            && (0.00001..=0.1).contains(&self.biome_scale)
            && self.blend_start.is_finite()
            && (-1.0..=1.0).contains(&self.blend_start)
            && self.blend_width.is_finite()
            && (0.001..=2.0).contains(&self.blend_width)
            && [
                self.forest_fbm,
                self.forest_detail,
                self.forest_micro,
                self.clearing,
            ]
            .iter()
            .all(|n| {
                n.scale.is_finite()
                    && (0.00001..=0.5).contains(&n.scale)
                    && n.y.is_finite()
                    && n.y.abs() <= 10000.0
                    && n.amplitude.is_finite()
                    && (0.0..=256.0).contains(&n.amplitude)
            })
    }
}
pub fn legacy_surface() -> &'static SurfaceDef {
    static LEGACY: OnceLock<SurfaceDef> = OnceLock::new();
    LEGACY.get_or_init(|| {
        serde_json::from_slice(include_bytes!(
            "../../games/strata/compat/surface-v2-v4.json"
        ))
        .expect("legacy surface")
    })
}
pub fn default_surface() -> SurfaceDef {
    *legacy_surface()
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GasFlow {
    pub smoke: crate::engine::flows::FlowResponse,
    pub flame: crate::engine::flows::FlowResponse,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct GasFields {
    pub smoke: crate::engine::material::FieldResponse,
    pub flame: crate::engine::material::FieldResponse,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WorldDef {
    #[serde(default)]
    pub landscape: crate::landscape::Profile,
    #[serde(default)]
    pub weather: crate::weather_data::WeatherProfile,
    #[serde(default)]
    pub thermal: crate::thermal::Settings,
    #[serde(default)]
    pub gas_flow: GasFlow,
    #[serde(default)]
    pub gas_fields: GasFields,
    #[serde(default)]
    pub lakes: crate::water_bodies::LakeProfile,
    #[serde(default)]
    pub flow_sources: Vec<crate::engine::flows::FlowSource>,
    #[serde(default)]
    pub field_sources: Vec<crate::engine::fields::RadialSource>,
    pub version: u32,
    pub generator: String,
    pub default_seed: u32,
    pub surface: SurfaceDef,
    pub spawn_x: i32,
    pub snow_region: [i32; 2],
    pub starter_objects: Vec<StarterObject>,
}
#[derive(PartialEq)]
pub struct LiveData {
    pub gravity_gun: crate::gravity_gun::Settings,
    pub blast_impulse: crate::weapon_data::CompiledBlastImpulse,
    pub effects: crate::effect_data::CompiledEffects,
    pub atlases: Vec<Vec<u32>>,
    pub atlas: Vec<u32>,
    pub weapons: Vec<WeaponDef>,
}
pub struct GamePack {
    pub manifest: Manifest,
    pub actors: Vec<ActorDef>,
    pub world: WorldDef,
    pub weather: crate::weather_data::CompiledWeather,
    pub appearance: crate::appearance::Appearance,
    pub materials: String,
    pub objects: String,
    pub root: Option<PathBuf>,
    pub catalog_override: Option<PathBuf>,
    pub watch_paths: Vec<PathBuf>,
    pub live: Arc<LiveData>,
    frozen: serde_json::Value,
}
fn embedded(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        "game.json" => MANIFEST.as_bytes(),
        "catalog/materials.json" => crate::catalog::MATERIALS_JSON.as_bytes(),
        "catalog/objects.json" => crate::catalog::OBJECTS_JSON.as_bytes(),
        "actors.json" => include_bytes!("../../games/strata/actors.json"),
        "weapons.json" => include_bytes!("../../games/strata/weapons.json"),
        "world.json" => include_bytes!("../../games/strata/world.json"),
        "appearance.json" => include_bytes!("../../games/strata/appearance.json"),
        "effects.json" => include_bytes!("../../games/strata/effects.json"),
        "assets/guide.rgba" => include_bytes!("../../games/strata/assets/guide.rgba"),
        "assets/kikimora.rgba" => include_bytes!("../../games/strata/assets/kikimora.rgba"),
        "assets/leshy.rgba" => include_bytes!("../../games/strata/assets/leshy.rgba"),
        "assets/fox.rgba" => include_bytes!("../../games/strata/assets/fox.rgba"),
        "assets/poludnitsa.rgba" => include_bytes!("../../games/strata/assets/poludnitsa.rgba"),
        "assets/hare.rgba" => include_bytes!("../../games/strata/assets/hare.rgba"),
        "assets/wolf.rgba" => include_bytes!("../../games/strata/assets/wolf.rgba"),
        "assets/raven.rgba" => include_bytes!("../../games/strata/assets/raven.rgba"),
        "assets/magpie.rgba" => include_bytes!("../../games/strata/assets/magpie.rgba"),
        _ => return None,
    })
}
fn safe_path(root: &Path, relative: &str) -> Result<PathBuf> {
    ensure!(
        !relative.is_empty()
            && Path::new(relative)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        "game resource must be a relative path: {relative}"
    );
    let path = root
        .join(relative)
        .canonicalize()
        .with_context(|| format!("game resource {relative}"))?;
    ensure!(
        path.starts_with(root.canonicalize()?),
        "game resource escapes its package: {relative}"
    );
    Ok(path)
}
fn bounded_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "game resource is too large: {}",
        path.display()
    );
    Ok(bytes)
}
fn read(root: Option<&Path>, relative: &str, watch: &mut Vec<PathBuf>) -> Result<Vec<u8>> {
    if let Some(root) = root {
        let path = safe_path(root, relative)?;
        ensure!(
            std::fs::metadata(&path)?.len() <= 16 * 1024 * 1024,
            "game resource is too large: {relative}"
        );
        watch.push(path.clone());
        bounded_file(&path, 16 * 1024 * 1024)
            .with_context(|| format!("read game resource {relative}"))
    } else {
        Ok(embedded(relative)
            .context("missing embedded game resource")?
            .to_vec())
    }
}
impl GamePack {
    pub fn load(root: Option<&Path>, catalog_override: Option<&Path>) -> Result<Self> {
        let root_dir = root.map(Path::canonicalize).transpose()?;
        let root = root_dir.as_deref();
        let overlay_dir = catalog_override.map(Path::canonicalize).transpose()?;
        let catalog_override = overlay_dir.as_deref();
        let mut watch_paths = Vec::new();
        let manifest: Manifest =
            serde_json::from_slice(&read(root, "game.json", &mut watch_paths)?)?;
        ensure!(manifest.version == 1, "unsupported game manifest version");
        ensure!(
            !manifest.id.is_empty()
                && manifest.id.len() <= 64
                && manifest.id.bytes().all(|c| c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || c == b'_'
                    || c == b'-'),
            "invalid game id"
        );
        ensure!(
            !manifest.name.is_empty() && manifest.name.len() <= 128,
            "invalid game name"
        );
        let mut catalog_text = |name: &str, relative: &str| -> Result<String> {
            let bytes = if let Some(dir) = catalog_override {
                let path = dir.join(name);
                ensure!(
                    std::fs::metadata(&path)?.len() <= 4 * 1024 * 1024,
                    "catalog too large"
                );
                watch_paths.push(path.clone());
                bounded_file(&path, 4 * 1024 * 1024)?
            } else {
                read(root, relative, &mut watch_paths)?
            };
            Ok(String::from_utf8(bytes)?)
        };
        let materials = catalog_text("materials.json", &manifest.materials)?;
        let objects = catalog_text("objects.json", &manifest.objects)?;
        let material_catalog = crate::catalog::Catalog::parse(&materials, &objects)?;
        let mut actor_file: Actors =
            serde_json::from_slice(&read(root, &manifest.actors, &mut watch_paths)?)?;
        ensure!(
            actor_file.version == 1 && actor_file.actors.len() == SPRITES.len(),
            "unsupported actor library"
        );
        let unique: HashSet<_> = actor_file.actors.iter().map(|a| &a.id).collect();
        ensure!(
            unique.len() == SPRITES.len()
                && SPRITES.iter().all(|id| unique.contains(&id.to_string())),
            "duplicate or missing actor resource"
        );
        actor_file
            .actors
            .sort_by_key(|a| SPRITES.iter().position(|id| *id == a.id).unwrap());
        let mut atlases = Vec::new();
        for (index, a) in actor_file.actors.iter_mut().enumerate() {
            let physics = a.physics.get_or_insert(legacy_actor_physics()[index]);
            ensure!(physics.valid(), "invalid actor physics: {}", a.id);
            ensure!(
                a.frame.iter().all(|v| (1..=128).contains(v))
                    && a.frames == if index == 0 { 26 } else { 28 }
                    && a.rows == if index == 0 { 2 } else { 1 },
                "invalid atlas geometry: {}",
                a.id
            );
            ensure!(
                a.body
                    .iter()
                    .all(|v| v.is_finite() && *v > 0.0 && *v <= 128.0)
                    && a.corpse_half.is_finite()
                    && (0.5..=32.0).contains(&a.corpse_half),
                "invalid actor body: {}",
                a.id
            );
            ensure!(
                if a.horizontal {
                    a.body[0] >= a.body[1]
                } else {
                    a.body[1] >= a.body[0]
                },
                "actor capsule orientation does not match its body: {}",
                a.id
            );
            ensure!(
                a.foot_adjust.len() == a.frames
                    && a.foot_adjust.iter().all(|v| usize::from(*v) <= a.frame[1]),
                "invalid foot offsets: {}",
                a.id
            );
            ensure!(
                a.draw_offset
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 128.0),
                "invalid draw offset"
            );
            if index == 0 {
                ensure!(
                    a.body == [8.0, 19.0],
                    "player collision model requires 8x19"
                );
            }
            let bytes = read(root, &a.path, &mut watch_paths)?;
            ensure!(
                bytes.len() == a.frame[0] * a.frame[1] * a.frames * a.rows * 4,
                "RGBA atlas size mismatch: {}",
                a.id
            );
            atlases.push(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| {
                        (u32::from(p[3]) << 24)
                            | (u32::from(p[0]) << 16)
                            | (u32::from(p[1]) << 8)
                            | u32::from(p[2])
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let mut weapons: Weapons =
            serde_json::from_slice(&read(root, &manifest.weapons, &mut watch_paths)?)?;
        // Old eight-weapon packs gain the new optional tool from bundled game data.
        if weapons.weapons.len() == 8
            && !weapons
                .weapons
                .iter()
                .any(|w| w.id == crate::weapons::Weapon::GravityGun)
        {
            let defaults: Weapons =
                serde_json::from_slice(include_bytes!("../../games/strata/weapons.json"))?;
            weapons.weapons.push(
                defaults
                    .weapons
                    .into_iter()
                    .find(|w| w.id == crate::weapons::Weapon::GravityGun)
                    .unwrap(),
            );
        }
        ensure!(weapons.gravity_gun.valid(), "invalid gravity gun settings");
        ensure!(
            weapons.version == 1 && weapons.weapons.len() == crate::weapons::Weapon::ALL.len(),
            "invalid weapon library"
        );
        for weapon in crate::weapons::Weapon::ALL {
            ensure!(
                weapons.weapons.iter().filter(|w| w.id == weapon).count() == 1,
                "duplicate or missing weapon"
            );
        }
        let blast_impulse = weapons.blast_impulse.compile()?;
        weapons.weapons.sort_by_key(|w| w.id as usize);
        for w in &weapons.weapons {
            ensure!(
                !w.name.is_empty()
                    && w.name.len() <= 128
                    && w.cooldown.is_finite()
                    && (0.001..=60.0).contains(&w.cooldown),
                "invalid weapon: {:?}",
                w.id
            );
            ensure!(
                w.blast_radius.is_finite()
                    && (0.0..=128.0).contains(&w.blast_radius)
                    && w.projectile_speed.is_finite()
                    && (0.0..=2000.0).contains(&w.projectile_speed)
                    && w.projectile_lifetime.is_finite()
                    && (0.0..=60.0).contains(&w.projectile_lifetime),
                "invalid weapon projectile"
            );
        }
        let world: WorldDef =
            serde_json::from_slice(&read(root, &manifest.world, &mut watch_paths)?)?;
        ensure!(
            world.version == 1
                && matches!(
                    world.generator.as_str(),
                    "strata_v4" | "strata_v5" | "strata_v6"
                )
                && (4..crate::terrain::WIDTH - 4).contains(&world.spawn_x),
            "invalid world recipe"
        );
        let weather = world
            .weather
            .compile(|id| material_catalog.materials.iter().any(|m| m.id == id))?;
        crate::thermal::compiled_curve(&material_catalog, &world.thermal)?;
        ensure!(world.surface.valid(), "invalid biome surface profile");
        ensure!(world.lakes.valid(), "invalid lake generation profile");
        ensure!(world.landscape.valid(), "invalid landscape profile");
        crate::engine::fields::Fields::default().replace(world.field_sources.clone())?;
        crate::engine::flows::Flows::default().replace(world.flow_sources.clone())?;
        ensure!(
            world.gas_flow.smoke.valid() && world.gas_flow.flame.valid(),
            "invalid GPU gas flow response"
        );
        ensure!(
            world.gas_fields.smoke.valid() && world.gas_fields.flame.valid(),
            "invalid GPU gas field response"
        );
        ensure!(
            world.snow_region[0] >= 0
                && world.snow_region[0] < world.snow_region[1]
                && world.snow_region[1] <= crate::terrain::WIDTH,
            "invalid snow region"
        );
        ensure!(
            world.starter_objects.len() <= 64
                && world
                    .starter_objects
                    .iter()
                    .all(|o| (0..crate::terrain::WIDTH).contains(&o.x)),
            "invalid starter scene"
        );
        let appearance = if let Some(path) = &manifest.appearance {
            crate::appearance::Appearance::parse(std::str::from_utf8(&read(
                root,
                path,
                &mut watch_paths,
            )?)?)?
        } else {
            crate::appearance::legacy().clone()
        };
        let effects = if let Some(path) = &manifest.effects {
            crate::effect_data::EffectPresets::parse(std::str::from_utf8(&read(
                root,
                path,
                &mut watch_paths,
            )?)?)?
        } else {
            crate::effect_data::legacy()
        };
        let frozen = serde_json::json!({
            "manifest": manifest, "actors": actor_file.actors, "world": world, "appearance":appearance,
            "materials": serde_json::from_str::<serde_json::Value>(&materials)?,
            "objects": serde_json::from_str::<serde_json::Value>(&objects)?,
        });
        let atlas = atlases.iter().flatten().copied().collect();
        Ok(Self {
            manifest,
            actors: actor_file.actors,
            world,
            weather,
            appearance,
            materials,
            objects,
            root: root.map(Path::to_path_buf),
            catalog_override: catalog_override.map(Path::to_path_buf),
            watch_paths,
            frozen,
            live: Arc::new(LiveData {
                gravity_gun: weapons.gravity_gun,
                blast_impulse,
                effects,
                atlases,
                atlas,
                weapons: weapons.weapons,
            }),
        })
    }
    pub fn live_compatible(&self, next: &Self) -> bool {
        self.frozen == next.frozen
    }
    pub(crate) fn frozen_clone(&self) -> serde_json::Value {
        self.frozen.clone()
    }
}
pub fn initial() -> &'static GamePack {
    INITIAL.get_or_init(|| GamePack::load(None, None).expect("embedded game package"))
}
pub fn initialize(root: Option<&Path>, catalog_override: Option<&Path>) -> Result<()> {
    let pack = GamePack::load(root, catalog_override)?;
    let data = pack.live.clone();
    INITIAL
        .set(pack)
        .map_err(|_| anyhow::anyhow!("game already initialized"))?;
    LIVE.set(RwLock::new(data))
        .map_err(|_| anyhow::anyhow!("live game already initialized"))
}
pub fn live() -> Arc<LiveData> {
    LIVE.get_or_init(|| RwLock::new(initial().live.clone()))
        .read()
        .expect("game data lock")
        .clone()
}
pub fn install_live(data: Arc<LiveData>) {
    *LIVE
        .get_or_init(|| RwLock::new(initial().live.clone()))
        .write()
        .expect("game data lock") = data;
}
pub fn atlas(index: usize) -> Vec<u32> {
    live().atlases[index].clone()
}
pub fn discover() -> Result<Option<PathBuf>> {
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(i) = args.iter().position(|a| a == "--game-dir") {
        return Ok(Some(
            args.get(i + 1)
                .context("--game-dir requires a directory")?
                .into(),
        ));
    }
    if let Some(dir) = std::env::var_os("STRATA_GAME_DIR") {
        return Ok(Some(dir.into()));
    }
    let cwd = std::env::current_dir()?;
    let mut paths = vec![cwd.join("games/strata"), cwd.join("../games/strata")];
    if let Some(exe) = std::env::current_exe()?.parent().and_then(Path::parent) {
        paths.push(exe.join("Resources/games/strata"));
    }
    Ok(paths.into_iter().find(|p| p.is_dir()))
}

/// Constant-folded sprite layout, compiled once with the physical material shader.
pub fn shader_constants() -> String {
    let actors = &initial().actors;
    let mut out =
        String::from("const catalog_actor_geometry:array<vec4<u32>,9> = array<vec4<u32>,9>(");
    let mut offset = 0;
    for a in actors {
        out.push_str(&format!(
            "vec4<u32>({}u,{}u,{}u,{}u),",
            a.frame[0], a.frame[1], a.frames, offset
        ));
        offset += a.frame[0] * a.frame[1] * a.frames * a.rows;
    }
    out.push_str(");\nconst catalog_actor_body:array<vec4<f32>,9> = array<vec4<f32>,9>(");
    for a in actors {
        out.push_str(&format!(
            "vec4<f32>({:?},{:?},{:?},{:?}),",
            a.body[0], a.body[1], a.draw_offset[0], a.draw_offset[1]
        ));
    }
    out.push_str(");\n");
    out.push_str(&initial().appearance.shader_constants());
    out
}

fn legacy_actor_data() -> &'static serde_json::Value {
    static DATA: OnceLock<serde_json::Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_slice(include_bytes!(
            "../../games/strata/compat/actor-defaults-v1.json"
        ))
        .expect("legacy actor profiles")
    })
}
pub fn actor_defaults(id: &str) -> crate::kikimora::Settings {
    let v = &legacy_actor_data()["actors"][id];
    let n = |name: &str| v[name].as_f64().expect("legacy actor field") as f32;
    crate::kikimora::Settings {
        health: n("health"),
        speed: n("speed"),
        notice_radius: n("notice_radius"),
        damage: n("damage"),
        attack_cooldown: n("attack_cooldown"),
        jump_speed: n("jump_speed"),
        attack_range: n("attack_range"),
        lunge_speed: n("lunge_speed"),
    }
}
pub fn insect_defaults(id: &str) -> crate::insects::Species {
    let v = &legacy_actor_data()["insects"][id];
    let n = |name: &str| v[name].as_f64().expect("legacy insect field") as f32;
    crate::insects::Species {
        speed: n("speed"),
        roam_speed: n("roam_speed"),
        reaction_radius: n("reaction_radius"),
        slow_player_speed: n("slow_player_speed"),
        memory_seconds: n("memory_seconds"),
        burn_seconds: n("burn_seconds"),
        shelter_radius: n("shelter_radius"),
        flow_response: Default::default(),
        field_response: Default::default(),
        glow: serde_json::from_value(v["glow"].clone()).expect("legacy insect glow"),
    }
}
