//! Validated content revisions. Simulation uses dense immutable leases; no JSON in a tick.
use crate::{editor::Asset, physics::BodyKind};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock, RwLock,
        atomic::{AtomicU16, AtomicU64, Ordering},
    },
};

pub const MATERIALS_JSON: &str = include_str!("../../games/strata/catalog/materials.json");
pub const OBJECTS_JSON: &str = include_str!("../../games/strata/catalog/objects.json");
static CATALOG: OnceLock<Catalog> = OnceLock::new();
fn default_friction() -> f32 {
    crate::engine::material::SurfaceProperties::default().friction
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plasma_palette: Option<[[u8; 3]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "base")]
    pub simulation_profile: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle_flutter: Option<crate::particle_flutter_data::Definition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle_blast_response: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle_motion: Option<crate::engine::particle_motion::DampingProfile>,
    #[serde(default = "default_friction")]
    pub friction: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substance: Option<String>,
    #[serde(default)]
    pub flow_response: crate::engine::flows::FlowResponse,
    #[serde(default)]
    pub phase: Option<crate::engine::material::Phase>,
    #[serde(default)]
    pub field_response: crate::engine::material::FieldResponse,
    #[serde(default)]
    pub cut_texture: crate::cut_texture::CutTexture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stone_structure: Option<crate::stone_structure::Profile>,
    #[serde(default)]
    pub liquid: Option<crate::reactive_liquids::LiquidParams>,
    #[serde(default)]
    pub spark_contact: Option<crate::spark_physics::SparkContact>,
    pub id: u8,
    pub key: String,
    pub name: String,
    pub color: [u8; 3],
    pub editor_color: u32,
    pub density: f32,
    pub cohesive: bool,
    pub debris: u8,
    pub loose: bool,
    pub slump_depth: u8,
    pub blast_resistance: f32,
    #[serde(default)]
    pub blast_residue: crate::blast_residue::Ratio,
    pub foot_scatter: f32,
    pub burn_seconds: f32,
    pub acceleration: [f32; 2],
    pub terminal_speed: [f32; 2],
    pub absorption: f32,
    pub shadow_opacity: f32,
    pub sun_opacity: f32,
    #[serde(default)]
    pub glow: crate::glow::Glow,
}
#[derive(Clone, Copy, Debug)]
pub struct MaterialParams {
    pub friction: f32,
    pub collision_class: u8,
    pub structured_stone: bool,
    pub liquid: Option<crate::reactive_liquids::LiquidParams>,
    pub spark_contact: crate::spark_physics::SparkContact,
    pub density: f32,
    pub cohesive: bool,
    pub debris: u8,
    pub loose: bool,
    pub slump_depth: u8,
    pub blast_resistance: f32,
    pub blast_residue: crate::blast_residue::Ratio,
    pub foot_scatter: f32,
    pub burn_seconds: f32,
    pub acceleration: [f32; 2],
    pub terminal_speed: [f32; 2],
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BodyDef {
    #[serde(default)]
    pub material: Option<u8>,
    pub kind: BodyKind,
    pub size: [f32; 2],
    pub density: f32,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectPreset {
    pub id: String,
    pub name: String,
    pub generator: Asset,
    pub size: [u32; 2],
    pub width_range: [f32; 2],
    pub height_range: [f32; 2],
    pub plane: i8,
    pub physics_enabled: bool,
    pub destructible: bool,
    pub bare: bool,
    pub moss: bool,
    pub shape: u8,
    #[serde(default)]
    pub glow: crate::glow::Glow,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub substances: Vec<crate::engine::material_library::SubstanceDef>,
    pub version: u32,
    pub materials: Vec<MaterialDef>,
    pub editor_palette: Vec<u8>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectFile {
    #[serde(default)]
    pub object_impact: crate::prop_impacts::Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_water: Option<crate::engine::surface_float::Profile>,
    #[serde(default)]
    pub tree_passage: crate::tree_passage::Settings,
    #[serde(default)]
    pub kikimora: crate::kikimora::Settings,
    #[serde(default = "crate::leshy::settings")]
    pub leshy: crate::kikimora::Settings,
    #[serde(default = "crate::fox::settings")]
    pub fox: crate::kikimora::Settings,
    #[serde(default = "crate::poludnitsa::settings")]
    pub poludnitsa: crate::kikimora::Settings,
    #[serde(default = "crate::hare::settings")]
    pub hare: crate::kikimora::Settings,
    #[serde(default = "crate::wolf::settings")]
    pub wolf: crate::kikimora::Settings,
    #[serde(default = "crate::raven::settings")]
    pub raven: crate::kikimora::Settings,
    #[serde(default = "crate::magpie::settings")]
    pub magpie: crate::kikimora::Settings,

    #[serde(default)]
    pub insects: crate::insects::Settings,
    pub version: u32,
    pub bodies: Vec<BodyDef>,
    pub presets: Vec<ObjectPreset>,
    #[serde(default = "crate::glow::Glow::fire")]
    pub fire_glow: crate::glow::Glow,
}
pub struct Catalog {
    pub object_impact: crate::prop_impacts::Settings,
    pub leaf_water: crate::leaf_water_data::CompiledProfile,
    pub tree_passage: crate::tree_passage::Settings,
    pub kikimora: crate::kikimora::Settings,
    pub leshy: crate::kikimora::Settings,
    pub fox: crate::kikimora::Settings,
    pub poludnitsa: crate::kikimora::Settings,
    pub hare: crate::kikimora::Settings,
    pub wolf: crate::kikimora::Settings,
    pub raven: crate::kikimora::Settings,
    pub magpie: crate::kikimora::Settings,

    pub insects: crate::insects::Settings,
    pub materials: Vec<MaterialDef>,
    pub palette: Vec<u8>,
    pub presets: Vec<ObjectPreset>,
    params: [MaterialParams; 256],
    particle_motion: [crate::engine::particle_motion::DampingProfile; 256],
    stone_patterns: [Option<crate::stone_structure::Compiled>; 256],
    particle_blast_responses: [f32; 256],
    particle_flutter: [Option<crate::engine::flutter::FlutterProfile>; 256],
    profiles: [crate::engine::material::MaterialProfile; 256],
    material_library: crate::engine::material_library::MaterialLibrary,
    material_indices: [Option<crate::engine::material_library::MaterialIndex>; 256],
    definitions: [Option<usize>; 256],
    behaviors: [u8; 256],
    bodies: Vec<BodyDef>,
    pub fire_glow: crate::glow::Glow,
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}
fn positive(v: f32, max: f32) -> bool {
    v.is_finite() && v > 0.0 && v <= max
}
impl Catalog {
    pub fn parse(materials: &str, objects: &str) -> Result<Self> {
        let mut m: MaterialFile = serde_json::from_str(materials).context("materials.json")?;
        let legacy_library =
            m.substances.is_empty() && m.materials.iter().all(|d| d.substance.is_none());
        ensure!(
            legacy_library || !m.substances.is_empty(),
            "material substance references require substance definitions"
        );
        let mut o: ObjectFile = serde_json::from_str(objects).context("objects.json")?;
        let raw: serde_json::Value = serde_json::from_str(materials)?;
        if let Some(fire) = m.materials.iter_mut().find(|d| d.id == 22) {
            if raw["materials"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["id"] == 22))
                .is_some_and(|v| v.get("glow").is_none())
            {
                fire.glow = o.fire_glow;
            }
        }
        let shipped: ObjectFile = serde_json::from_str(OBJECTS_JSON)?;
        for body in &mut o.bodies {
            if body.material.is_none() {
                body.material = shipped
                    .bodies
                    .iter()
                    .find(|b| b.kind == body.kind)
                    .and_then(|b| b.material);
            }
            ensure!(
                body.material.is_some_and(|id| id != 0
                    && id != 255
                    && m.materials.iter().any(|v| v.id == id)),
                "invalid body material"
            );
        }
        ensure!(
            m.version == 1 && o.version == 1,
            "unsupported catalog version"
        );
        ensure!(o.object_impact.valid(), "invalid object impact settings");
        ensure!(o.fire_glow.valid(), "invalid fire glow");
        let leaf_water = crate::leaf_water_data::compile(
            o.leaf_water.unwrap_or_else(crate::leaf_water_data::legacy),
        )?;
        ensure!(o.tree_passage.valid(), "invalid tree passage settings");
        ensure!(o.kikimora.valid(), "invalid kikimora settings");
        ensure!(
            o.hare.valid() && o.hare.damage == 0.0,
            "invalid peaceful hare settings"
        );
        ensure!(
            o.raven.valid() && o.raven.damage == 0.0,
            "invalid peaceful raven settings"
        );
        ensure!(
            o.magpie.valid() && o.magpie.damage == 0.0,
            "invalid peaceful magpie settings"
        );
        ensure!(
            o.wolf.valid() && o.wolf.lunge_speed > 0.0,
            "invalid wolf settings"
        );
        ensure!(o.leshy.valid(), "invalid leshy settings");
        ensure!(
            o.poludnitsa.valid() && o.poludnitsa.lunge_speed > 0.0,
            "invalid poludnitsa settings"
        );
        ensure!(
            o.fox.valid() && o.fox.damage == 0.0,
            "invalid peaceful fox settings"
        );
        ensure!(
            o.insects.fly.valid() && o.insects.firefly.valid(),
            "invalid insect settings"
        );
        let builtins: MaterialFile = serde_json::from_str(MATERIALS_JSON)?;
        for d in builtins
            .materials
            .iter()
            .filter(|d| matches!(d.id, 18..=22))
        {
            if !m.materials.iter().any(|v| v.id == d.id) {
                let mut migrated = d.clone();
                if d.id == 22 {
                    migrated.glow = o.fire_glow;
                    migrated.color = o.fire_glow.color;
                    if !m.substances.is_empty() && !m.substances.iter().any(|s| s.id == "fire") {
                        if let Some(substance) = builtins.substances.iter().find(|s| s.id == "fire")
                        {
                            m.substances.push(substance.clone());
                        }
                    }
                }
                m.materials.push(migrated);
            }
        }
        for d in &mut m.materials {
            if d.id == 255 && d.simulation_profile.is_none() {
                d.color = d.water_color.unwrap_or([31, 107, 145]);
                d.water_color = Some(d.color);
            }
            if d.simulation_profile == Some(255) {
                d.water_color = Some(d.color);
            }
            if d.simulation_profile.is_none() {
                d.simulation_profile = Some(if d.id == 22 { 254 } else { d.id });
            }
            if d.phase.is_none() {
                d.phase = Some(match d.simulation_profile.unwrap() {
                    0 => crate::engine::material::Phase::Gas,
                    18 | 19 | 255 => crate::engine::material::Phase::Liquid,
                    254 => crate::engine::material::Phase::Plasma,
                    _ => crate::engine::material::Phase::Solid,
                });
            }
            d.particle_motion = Some(
                d.particle_motion
                    .unwrap_or(crate::particle_motion_data::legacy()[d.id as usize]),
            );
            d.particle_flutter = Some(
                d.particle_flutter
                    .unwrap_or_else(|| crate::particle_flutter_data::legacy(d.id)),
            );
            d.particle_blast_response = Some(
                d.particle_blast_response
                    .unwrap_or(crate::particle_blast_data::legacy()[d.id as usize]),
            );
            d.spark_contact = Some(
                d.spark_contact
                    .unwrap_or_else(|| crate::spark_physics::SparkContact::for_material(d.id)),
            );
        }
        let ids: HashSet<_> = m.materials.iter().map(|v| v.id).collect();
        let keys: HashSet<_> = m.materials.iter().map(|v| &v.key).collect();
        ensure!(
            m.materials.len() <= 215
                && ids.len() == m.materials.len()
                && keys.len() == m.materials.len()
                && ids
                    .iter()
                    .all(|id| *id <= 22 || (64..=254).contains(id) || *id == 255)
                && (0..22).all(|id| ids.contains(&id))
                && ids.contains(&255),
            "material IDs 0..21 and water tool 255 must remain stable and unique"
        );
        let mut params = std::array::from_fn(|i| MaterialParams {
            friction: default_friction(),
            collision_class: 1,
            structured_stone: false,
            liquid: None,
            spark_contact: crate::spark_physics::SparkContact::for_material(i as u8),
            density: 45.0,
            cohesive: false,
            debris: i as u8,
            loose: false,
            slump_depth: 0,
            blast_resistance: 0.02,
            blast_residue: Default::default(),
            foot_scatter: 0.55,
            burn_seconds: 4.0,
            acceleration: [1150.0, 0.0],
            terminal_speed: [600.0, 0.0],
        });
        let mut particle_flutter = [None; 256];
        let mut particle_blast_responses = *crate::particle_blast_data::legacy();
        let mut particle_motion = *crate::particle_motion_data::legacy();
        let mut profiles = [crate::engine::material::MaterialProfile::default(); 256];
        // Keys also form part of the save-format contract; reordering JSON is safe.
        let original: MaterialFile = serde_json::from_str(MATERIALS_JSON)?;
        for d in &m.materials {
            ensure!(
                d.water_color.is_none() || d.id == 255 || d.simulation_profile == Some(255),
                "water color belongs to water profile"
            );
            particle_flutter[d.id as usize] = d
                .particle_flutter
                .unwrap_or_else(|| crate::particle_flutter_data::legacy(d.id))
                .compile()
                .with_context(|| format!("particle flutter for {}", d.key))?;
            let response = d
                .particle_blast_response
                .unwrap_or(particle_blast_responses[d.id as usize]);
            ensure!(
                crate::particle_blast_data::valid(response),
                "invalid particle blast response for {}",
                d.key
            );
            particle_blast_responses[d.id as usize] = response;
            let motion = d.particle_motion.unwrap_or(particle_motion[d.id as usize]);
            ensure!(
                crate::particle_motion_data::valid(motion),
                "invalid particle motion for {}",
                d.key
            );
            particle_motion[d.id as usize] = motion;
            ensure!(
                d.flow_response.valid(),
                "invalid flow response for {}",
                d.key
            );
            ensure!(
                d.field_response.valid(),
                "invalid field response for {}",
                d.key
            );
            // The profile is a solver-family tag, not a reference to another material.
            let phase = d
                .phase
                .unwrap_or_else(|| match d.simulation_profile.unwrap_or(d.id) {
                    0 => crate::engine::material::Phase::Gas,
                    18 | 19 | 255 => crate::engine::material::Phase::Liquid,
                    254 => crate::engine::material::Phase::Plasma,
                    _ => crate::engine::material::Phase::Solid,
                });
            ensure!(
                d.stone_structure
                    .is_none_or(|p| p.valid() && phase == crate::engine::material::Phase::Solid),
                "invalid stone structure for {}",
                d.key
            );
            ensure!(
                d.cut_texture.valid()
                    && (!d.cut_texture.active() || phase == crate::engine::material::Phase::Solid),
                "invalid cut texture for {}",
                d.key
            );
            ensure!(
                d.blast_residue.valid(),
                "invalid blast residue for {}",
                d.key
            );
            ensure!(
                original
                    .materials
                    .iter()
                    .any(|v| v.id == d.id && v.key == d.key)
                    || ((64..=254).contains(&d.id)
                        && (original
                            .materials
                            .iter()
                            .any(|v| Some(v.id) == d.simulation_profile && v.id != 0)
                            || d.simulation_profile == Some(254)
                                && phase == crate::engine::material::Phase::Plasma)),
                "material ID/key remapping: {}",
                d.key
            );
            ensure!(
                key(&d.key) && !d.name.trim().is_empty() && d.name.len() <= 160,
                "invalid material name/key"
            );
            ensure!(
                d.editor_color <= 0xffffff
                    && ids.contains(&d.debris)
                    && (d.debris != 255 || d.id == 255 || d.simulation_profile == Some(255)),
                "invalid debris or editor color for {}",
                d.key
            );
            ensure!(
                d.density.is_finite()
                    && d.friction.is_finite()
                    && (0.0..=2.0).contains(&d.friction)
                    && (0.0..=1000.0).contains(&d.density)
                    && d.slump_depth <= 8
                    && (!d.loose || d.slump_depth > 0)
                    && d.blast_resistance.is_finite()
                    && (0.0..=1.0).contains(&d.blast_resistance)
                    && positive(d.burn_seconds, 60.0)
                    && d.foot_scatter.is_finite()
                    && (0.0..=8.0).contains(&d.foot_scatter)
                    && d.acceleration
                        .into_iter()
                        .chain(d.terminal_speed)
                        .all(|v| v.is_finite() && (0.0..=10000.0).contains(&v))
                    && d.absorption.is_finite()
                    && (0.0..=2.0).contains(&d.absorption)
                    && d.sun_opacity.is_finite()
                    && (0.0..=1.0).contains(&d.sun_opacity)
                    && d.shadow_opacity.is_finite()
                    && (0.0..=1.0).contains(&d.shadow_opacity),
                "invalid material parameters for {}",
                d.key
            );
            ensure!(
                d.spark_contact.is_none_or(|c| c.valid()),
                "invalid spark contact for {}",
                d.key
            );
            ensure!(d.glow.valid(), "invalid material glow for {}", d.key);
            ensure!(
                d.liquid.is_none_or(|l| l.valid())
                    && (matches!(d.simulation_profile.unwrap_or(d.id), 18 | 19)
                        == d.liquid.is_some()),
                "invalid liquid parameters for {}",
                d.key
            );
            profiles[d.id as usize] = crate::engine::material::MaterialProfile {
                surface: crate::engine::material::SurfaceProperties {
                    friction: d.friction,
                },
                flow_response: d.flow_response,
                phase,
                field_response: d.field_response,
            };
            params[d.id as usize] = MaterialParams {
                structured_stone: d.stone_structure.is_some_and(|p| p.fracture_enabled),
                friction: d.friction,
                collision_class: 1,
                liquid: d.liquid,
                spark_contact: d
                    .spark_contact
                    .unwrap_or_else(|| crate::spark_physics::SparkContact::for_material(d.id)),
                density: d.density,
                cohesive: d.cohesive,
                debris: d.debris,
                loose: d.loose,
                slump_depth: d.slump_depth,
                blast_resistance: d.blast_resistance,
                blast_residue: d.blast_residue,
                foot_scatter: d.foot_scatter,
                burn_seconds: d.burn_seconds,
                acceleration: d.acceleration,
                terminal_speed: d.terminal_speed,
            };
        }
        let classes: std::collections::BTreeSet<_> = params
            .iter()
            .map(|m| (m.loose, m.friction.to_bits()))
            .collect();
        ensure!(
            classes.len() < 256,
            "too many distinct surface collision classes"
        );
        let classes: std::collections::BTreeMap<_, _> = classes
            .into_iter()
            .enumerate()
            .map(|(i, k)| (k, (i + 1) as u8))
            .collect();
        for p in &mut params {
            p.collision_class = classes[&(p.loose, p.friction.to_bits())];
        }
        ensure!(
            m.editor_palette.len() <= 214
                && !m.editor_palette.is_empty()
                && m.editor_palette.iter().all(|id| ids.contains(id))
                && m.editor_palette
                    .iter()
                    .copied()
                    .collect::<HashSet<_>>()
                    .len()
                    == m.editor_palette.len(),
            "invalid editor palette"
        );
        ensure!(o.bodies.len() == 9, "all nine body kinds are required");
        o.bodies.sort_by_key(|b| b.kind.code() as usize);
        for (i, b) in o.bodies.iter().enumerate() {
            ensure!(
                b.kind.code() as usize == i
                    && b.size.into_iter().all(|v| positive(v, 512.0))
                    && positive(b.density, 1000.0),
                "invalid or duplicate body definition"
            );
            if b.kind == BodyKind::Rock {
                ensure!(
                    b.size[0] == b.size[1],
                    "round rock must have equal dimensions"
                );
            }
        }
        ensure!(
            !o.presets.is_empty() && o.presets.len() <= 256,
            "invalid preset count"
        );
        let mut preset_ids = HashSet::new();
        for p in &o.presets {
            ensure!(p.glow.valid(), "invalid object glow for {}", p.id);
            ensure!(
                key(&p.id)
                    && preset_ids.insert(&p.id)
                    && !p.name.trim().is_empty()
                    && p.name.len() <= 160,
                "invalid or duplicate preset ID/name"
            );
            let hard = match p.generator {
                Asset::Lamp => [[3.0, 3.0], [7.0, 7.0]],
                Asset::Crate => [[1.0, 256.0], [1.0, 256.0]],
                Asset::Beam => [[1.0, 256.0], [1.0, 256.0]],
                Asset::Shrub => [[16.0, 320.0], [16.0, 120.0]],
                a if a.plant() => [[16.0, 320.0], [40.0, 440.0]],
                _ => [[16.0, 240.0], [12.0, 220.0]],
            };
            for axis in 0..2 {
                let range = [p.width_range, p.height_range][axis];
                ensure!(
                    range.into_iter().all(f32::is_finite)
                        && range[0] >= hard[axis][0]
                        && range[1] <= hard[axis][1]
                        && range[0] <= range[1]
                        && (range[0]..=range[1]).contains(&(p.size[axis] as f32)),
                    "invalid size/range for preset {}",
                    p.id
                );
            }
            ensure!(
                (-1..=1).contains(&p.plane) && p.shape <= 3,
                "invalid plane/shape for {}",
                p.id
            );
        }
        for asset in [
            Asset::Boulder,
            Asset::Cliff,
            Asset::Tree,
            Asset::Spruce,
            Asset::Shrub,
            Asset::Crate,
            Asset::Beam,
            Asset::Lamp,
        ] {
            ensure!(
                o.presets.iter().any(|p| p.generator == asset),
                "missing preset for {asset:?}"
            );
        }
        let library_defs = m
            .materials
            .iter()
            .map(|d| {
                let substance = d
                    .substance
                    .clone()
                    .or_else(|| {
                        legacy_library
                            .then(|| {
                                original
                                    .materials
                                    .iter()
                                    .find(|v| v.id == d.id)
                                    .and_then(|v| v.substance.clone())
                            })
                            .flatten()
                    })
                    .with_context(|| format!("missing substance for {}", d.key))?;
                Ok(crate::engine::material_library::MaterialDef {
                    id: d.key.clone(),
                    substance,
                    phase: profiles[d.id as usize].phase,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let substance_defs = if legacy_library {
            original.substances.clone()
        } else {
            m.substances
        };
        let material_library = crate::engine::material_library::MaterialLibrary::compile(
            substance_defs,
            library_defs,
        )?;
        let mut definitions = [None; 256];
        let mut behaviors = [0u8; 256];
        for (index, d) in m.materials.iter().enumerate() {
            definitions[d.id as usize] = Some(index);
            behaviors[d.id as usize] = d.simulation_profile.unwrap_or(d.id);
        }
        if let Some(fire) = m.materials.iter().find(|d| d.key == "fire") {
            o.fire_glow = fire.glow;
            o.fire_glow.color = fire.color;
        }
        let mut material_indices = [None; 256];
        for d in &m.materials {
            material_indices[d.id as usize] = material_library.find_material(&d.key);
        }
        let stone_patterns = std::array::from_fn(|i| {
            definitions[i].and_then(|index| {
                m.materials[index]
                    .stone_structure
                    .filter(|p| p.enabled || p.fracture_enabled)
                    .map(|p| p.compile())
            })
        });
        Ok(Self {
            stone_patterns,
            object_impact: o.object_impact,
            leaf_water,
            materials: m.materials,
            palette: m.editor_palette,
            presets: o.presets,
            params,
            particle_motion,
            particle_blast_responses,
            particle_flutter,
            profiles,
            material_library,
            material_indices,
            definitions,
            behaviors,
            bodies: o.bodies,
            fire_glow: o.fire_glow,
            tree_passage: o.tree_passage,
            insects: o.insects,
            kikimora: o.kikimora,
            leshy: o.leshy,
            fox: o.fox,
            poludnitsa: o.poludnitsa,
            hare: o.hare,
            wolf: o.wolf,
            raven: o.raven,
            magpie: o.magpie,
        })
    }
    pub fn load(dir: &Path) -> Result<Self> {
        let mut file: MaterialFile = crate::editor_assets::read_json(&dir.join("materials.json"))?;
        if let Some(root) = dir.parent() {
            if root.join("library/materials").is_dir() {
                crate::editor_assets::merge_material_library(root, &mut file)?;
            }
        }
        Self::parse(
            &serde_json::to_string(&file)?,
            &std::fs::read_to_string(dir.join("objects.json"))?,
        )
        .with_context(|| format!("catalog {}", dir.display()))
    }
    #[inline]
    pub fn plasma_material(&self, id: u8) -> bool {
        (id == 22 || id >= 64)
            && self.profiles[id as usize].phase == crate::engine::material::Phase::Plasma
    }
    pub fn contains(&self, id: u8) -> bool {
        self.definitions[id as usize].is_some()
    }
    #[inline]
    pub fn behavior(&self, id: u8) -> u8 {
        self.behaviors[id as usize]
    }
    #[inline]
    pub fn is_water(&self, id: u8) -> bool {
        id == 255 || self.behaviors[id as usize] == 255
    }
    pub fn material_library(&self) -> &crate::engine::material_library::MaterialLibrary {
        &self.material_library
    }
    #[inline]
    pub fn material_index(&self, id: u8) -> Option<crate::engine::material_library::MaterialIndex> {
        self.material_indices[id as usize]
    }
    #[inline]
    pub fn material_profile(&self, id: u8) -> &crate::engine::material::MaterialProfile {
        &self.profiles[id as usize]
    }
    #[inline]
    pub fn material_profiles(&self) -> &[crate::engine::material::MaterialProfile; 256] {
        &self.profiles
    }
    #[inline]
    pub fn material(&self, id: u8) -> &MaterialParams {
        &self.params[id as usize]
    }
    pub fn particle_flutter_table(&self) -> &[Option<crate::engine::flutter::FlutterProfile>; 256] {
        &self.particle_flutter
    }
    pub fn particle_blast_responses(&self) -> &[f32; 256] {
        &self.particle_blast_responses
    }
    pub fn particle_motion_table(&self) -> &[crate::engine::particle_motion::DampingProfile; 256] {
        &self.particle_motion
    }
    pub fn stone_pattern(&self, id: u8) -> Option<crate::stone_structure::Compiled> {
        self.stone_patterns[id as usize]
    }
    pub fn material_table(&self) -> &[MaterialParams; 256] {
        &self.params
    }
    pub fn definition(&self, id: u8) -> &MaterialDef {
        &self.materials[self.definitions[id as usize].expect("validated material ID")]
    }
    pub fn body(&self, kind: BodyKind) -> &BodyDef {
        &self.bodies[kind.code() as usize]
    }
    pub fn preset(&self, asset: Asset, id: Option<&str>) -> &ObjectPreset {
        self.presets
            .iter()
            .find(|p| p.generator == asset && Some(p.id.as_str()) == id)
            .unwrap_or_else(|| {
                self.presets
                    .iter()
                    .find(|p| p.generator == asset)
                    .expect("validated asset")
            })
    }
    /// Base constants stay compiled; authored IDs address the live GPU uniform table.
    pub fn shader_constants(&self) -> String {
        let count = 22;
        let compiled = initial();
        let def = |id: u8| {
            if compiled.contains(id) {
                compiled.definition(id)
            } else {
                compiled.definition(0)
            }
        };
        let water_tint = compiled
            .definition(255)
            .water_color
            .map(|c| c.map(|v| v as f32 / 255.0))
            .unwrap_or([0.12, 0.42, 0.57]);
        let mut out =
            String::from("const catalog_visual:array<vec4<f32>,22> = array<vec4<f32>,22>(\n");
        for id in 0..count {
            let id = id as u8;
            let m = def(id);
            out.push_str(&format!(
                "vec4<f32>({}.0,{}.0,{}.0,{:?}),\n",
                m.color[0], m.color[1], m.color[2], m.absorption
            ));
        }
        out.push_str(");\nconst catalog_shadow:array<f32,22> = array<f32,22>(");
        for id in 0..count {
            let id = id as u8;
            out.push_str(&format!("{:?},", def(id).shadow_opacity));
        }
        out.push_str(");\nconst catalog_sun_shadow:array<f32,22> = array<f32,22>(");
        for id in 0..count {
            let id = id as u8;
            out.push_str(&format!("{:?},", def(id).sun_opacity));
        }
        out.push_str(");\n");
        out.push_str("const catalog_glow:array<vec4<f32>,22> = array<vec4<f32>,22>(");
        for id in 0..count {
            let id = id as u8;
            let g = def(id).glow;
            let c = g.radiance();
            out.push_str(&format!(
                "vec4<f32>({:?},{:?},{:?},{:?}),",
                c[0], c[1], c[2], g.radius
            ));
        }
        out.push_str(");\n");
        out.push_str("const catalog_cut_texture:array<vec4<f32>,22> = array<vec4<f32>,22>(");
        for id in 0..count {
            let id = id as u8;
            let t = def(id).cut_texture;
            out.push_str(&format!(
                "vec4<f32>({:?},{:?},{:?},{:?}),",
                t.gpu_contrast(),
                t.scale,
                t.coverage,
                f32::from(t.max_size)
            ));
        }
        out.push_str(");\n");
        out.push_str("const catalog_cut_cluster:array<f32,22> = array<f32,22>(");
        for id in 0..count {
            let id = id as u8;
            out.push_str(&format!("{:?},", def(id).cut_texture.cluster_threshold));
        }
        out.push_str(");\n");
        let g = compiled.fire_glow;
        let c = g.gpu();
        out.push_str(&format!(
            "const fire_glow=vec4<f32>({:?},{:?},{:?},{:?});\nconst fire_glow_radius:f32={:?};\n",
            c[0], c[1], c[2], c[3], g.radius
        ));
        out.push_str("fn catalog_terrain_cut(m:u32)->bool {let k=catalog_kind(m);return k>0u&&k<254u&&k!=13u&&k!=18u&&k!=19u;}\n");
        out.push_str(&crate::game_data::shader_constants());
        out.push_str(&format!(
            "const catalog_water_tint=vec3<f32>({:?},{:?},{:?});\n",
            water_tint[0], water_tint[1], water_tint[2]
        ));
        let water_glow = compiled.definition(255).glow;
        let g = water_glow.gpu();
        out.push_str(&format!("const catalog_water_glow=vec4<f32>({:?},{:?},{:?},{:?});\nconst catalog_water_glow_radius:f32={:?};\n",g[0],g[1],g[2],g[3],water_glow.radius));
        out = out.replace(",22>", &format!(",{count}>"));
        out.push_str(&format!("const catalog_count:u32=256u;\nconst catalog_base:array<u32,{count}> = array<u32,{count}>("));
        for id in 0..count {
            out.push_str(&format!("{}u,", self.behaviors[id]));
        }
        out.push_str(");\nfn catalog_kind(m:u32)->u32 {if m<22u {return catalog_base[m];}if m<255u {return u32(material_catalog.entries[m].properties.w);}return m;}\nfn catalog_known(m:u32)->bool {return m<=22u||(m>=64u&&m<255u&&catalog_kind(m)!=0u); }\n");
        out.push_str(&format!(
            "const catalog_density:array<f32,{count}> = array<f32,{count}>("
        ));
        for id in 0..count {
            out.push_str(&format!("{:?},", def(id as u8).density));
        }
        out.push_str(");\n");
        out.push_str(&format!(
            "const catalog_water_density:f32={:?};\n",
            compiled.definition(255).density.max(0.001)
        ));
        out.push_str("struct LiveMaterial {visual:vec4<f32>,properties:vec4<f32>,glow:vec4<f32>,cut:vec4<f32>,cluster:vec4<f32>,pattern_transform:vec4<f32>,pattern_shape:vec4<f32>};\nstruct LiveCatalog {fire:vec4<f32>,water_tint:vec4<f32>,water_glow:vec4<f32>,options:vec4<f32>,entries:array<LiveMaterial,256>};\n@group(1) @binding(0) var<uniform> material_catalog:LiveCatalog;\n");
        for (name, ty, field) in [
            ("visual", "vec4<f32>", "visual"),
            ("shadow", "f32", "properties.x"),
            ("sun_shadow", "f32", "properties.y"),
            ("glow", "vec4<f32>", "glow"),
            ("cut_texture", "vec4<f32>", "cut"),
            ("cut_cluster", "f32", "cluster.x"),
            ("density", "f32", "properties.z"),
        ] {
            out.push_str(&format!("fn catalog_{name}_at(m:u32)->{ty} {{if m<22u && ((u32(material_catalog.options.w)>>m)&1u)==0u {{return catalog_{name}[m];}}return material_catalog.entries[min(m,255u)].{field};}}\n"));
        }
        out
    }
}
/// A lease keeps a catalogue revision alive while a system uses its dense tables.
/// Before the first edit the original zero-allocation static fast path is retained.
pub enum CatalogRead {
    Initial(&'static Catalog),
    Updated(Arc<Catalog>),
}
impl std::ops::Deref for CatalogRead {
    type Target = Catalog;
    fn deref(&self) -> &Catalog {
        match self {
            Self::Initial(c) => c,
            Self::Updated(c) => c,
        }
    }
}
static REVISION: AtomicU64 = AtomicU64::new(0);
static UPDATED: OnceLock<RwLock<Option<Arc<Catalog>>>> = OnceLock::new();
thread_local! { static CACHE: std::cell::RefCell<Option<(u64, Arc<Catalog>)>> = const { std::cell::RefCell::new(None) }; }
pub fn initial() -> &'static Catalog {
    CATALOG.get_or_init(|| Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).expect("embedded catalog"))
}
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}
pub fn get() -> CatalogRead {
    let revision = revision();
    if revision == 0 {
        return CatalogRead::Initial(CATALOG.get_or_init(|| {
            Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).expect("embedded catalog")
        }));
    }
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|(r, _)| *r != revision) {
            let value = UPDATED
                .get()
                .unwrap()
                .read()
                .unwrap()
                .as_ref()
                .unwrap()
                .clone();
            *cache = Some((revision, value));
        }
        CatalogRead::Updated(cache.as_ref().unwrap().1.clone())
    })
}
pub fn reload_library(root: &Path) -> Result<()> {
    let next = Catalog::load(&root.join("catalog"))?;
    validate_update(&next)?;
    install(next);
    Ok(())
}
pub fn validate_update(next: &Catalog) -> Result<()> {
    let old = get();
    for d in &old.materials {
        ensure!(
            next.contains(d.id)
                && next.definition(d.id).key == d.key
                && next.material_profile(d.id).phase == old.material_profile(d.id).phase
                && next.behavior(d.id) == old.behavior(d.id),
            "cannot remove or remap a live material"
        );
    }
    Ok(())
}
// Small stable classifications are read per terrain pixel. Keep these lookups
// independent of snapshot leases/refcounts; named properties still use a lease.
static CLASSIFICATIONS: OnceLock<[AtomicU16; 256]> = OnceLock::new();
fn classification(c: &Catalog, i: usize) -> u16 {
    let m = &c.params[i];
    let supported = c.particle_flutter[i].is_none()
        && m.acceleration[1] == 0.0
        && m.terminal_speed[1] == 0.0
        && c.contains(i as u8)
        && c.definition(i as u8).glow.intensity == 0.0;
    u16::from(c.behaviors[i])
        | ((c.profiles[i].phase as u16) << 8)
        | (u16::from(supported) << 10)
        | (u16::from(m.loose && m.slump_depth <= 16) << 11)
}
fn classifications() -> &'static [AtomicU16; 256] {
    CLASSIFICATIONS.get_or_init(|| {
        let c = initial();
        std::array::from_fn(|i| AtomicU16::new(classification(c, i)))
    })
}
pub(crate) fn gpu_profile_supported(id: u8) -> bool {
    classifications()[id as usize].load(Ordering::Relaxed) & 1024 != 0
}
pub(crate) fn gpu_cell_supported(id: u8) -> bool {
    classifications()[id as usize].load(Ordering::Relaxed) & 3072 == 3072
}
#[inline]
pub fn behavior(id: u8) -> u8 {
    if id < 22 {
        id
    } else {
        classifications()[id as usize].load(Ordering::Relaxed) as u8
    }
}
#[inline]
pub fn phase(id: u8) -> crate::engine::material::Phase {
    use crate::engine::material::Phase;
    if id < 22 {
        return match id {
            0 => Phase::Gas,
            18 | 19 => Phase::Liquid,
            _ => Phase::Solid,
        };
    }
    match (classifications()[id as usize].load(Ordering::Relaxed) >> 8) & 3 {
        1 => Phase::Liquid,
        2 => Phase::Gas,
        3 => Phase::Plasma,
        _ => Phase::Solid,
    }
}
#[inline]
pub fn plasma_material(id: u8) -> bool {
    (id == 22 || id >= 64) && phase(id) == crate::engine::material::Phase::Plasma
}
pub fn install(updated: Catalog) {
    for (i, value) in classifications().iter().enumerate() {
        value.store(classification(&updated, i), Ordering::Relaxed);
    }
    *UPDATED.get_or_init(|| RwLock::new(None)).write().unwrap() = Some(Arc::new(updated));
    REVISION.fetch_add(1, Ordering::Release);
}
/// Explicit startup initialization; failed parsing never replaces a working catalog.
pub fn initialize(dir: Option<&Path>) -> Result<()> {
    let loaded = match dir {
        Some(dir) => Catalog::load(dir)?,
        None => {
            let game = crate::game_data::initial();
            let mut file: MaterialFile = serde_json::from_str(&game.materials)?;
            if let Some(root) = &game.root {
                crate::editor_assets::merge_material_library(root, &mut file)?;
            }
            Catalog::parse(&serde_json::to_string(&file)?, &game.objects)?
        }
    };
    CATALOG
        .set(loaded)
        .map_err(|_| anyhow::anyhow!("catalog already initialized"))
}
pub fn discover() -> Result<Option<PathBuf>> {
    discover_for_project(None)
}
pub fn discover_for_project(project: Option<&Path>) -> Result<Option<PathBuf>> {
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(i) = args.iter().position(|v| v == "--config-dir") {
        return Ok(Some(
            args.get(i + 1)
                .context("--config-dir requires a directory")?
                .into(),
        ));
    }
    if let Some(dir) = std::env::var_os("STRATA_CONFIG_DIR") {
        return Ok(Some(dir.into()));
    }
    // Legacy catalog overlays are explicit or user-owned. Package defaults live in game.json.
    if project.is_some()
        || args.iter().any(|v| v == "--game-dir" || v == "--project")
        || std::env::var_os("STRATA_GAME_DIR").is_some()
    {
        return Ok(None);
    }
    Ok(dirs::data_dir()
        .map(|p| p.join("STRATA/config"))
        .filter(|p| p.is_dir()))
}
