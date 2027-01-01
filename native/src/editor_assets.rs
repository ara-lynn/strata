//! Editable game resources. JSON is read on project open / explicit commands only.
use crate::{
    catalog::{Catalog, MaterialDef, MaterialFile},
    fracture::Raster,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}
pub fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("resource has no parent"))?;
    std::fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(value)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(2_000_001)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 2_000_000, "resource too large");
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn files(root: &Path, category: &str) -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(root.join("library").join(category))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .take(1024)
        .collect();
    paths.sort();
    paths
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectAsset {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub cells: Vec<u8>,
    pub colors: Vec<u32>,
    pub physics: bool,
    pub destructible: bool,
    pub plane: i8,
}
impl Default for ObjectAsset {
    fn default() -> Self {
        Self {
            version: 1,
            id: "new_object".into(),
            name: "Новый объект".into(),
            width: 32,
            height: 32,
            cells: vec![0; 1024],
            colors: vec![0; 1024],
            physics: true,
            destructible: true,
            plane: 0,
        }
    }
}
impl ObjectAsset {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && valid_id(&self.id)
                && !self.name.trim().is_empty()
                && self.name.len() <= 160,
            "invalid object identity"
        );
        ensure!(
            (1..=128).contains(&self.width) && (1..=128).contains(&self.height),
            "object dimensions must be 1..128"
        );
        ensure!(
            self.cells.len() == self.width * self.height
                && self.colors.len() == self.cells.len()
                && (-1..=1).contains(&self.plane),
            "invalid object buffers"
        );
        ensure!(
            self.colors.iter().all(|c| *c <= 0xffffff)
                && self
                    .cells
                    .iter()
                    .all(|m| *m != 255 && crate::catalog::get().contains(*m)),
            "invalid pixel color/material"
        );
        Ok(())
    }
    pub fn raster(&self, base: [i32; 2]) -> Result<Raster> {
        self.validate()?;
        ensure!(self.cells.iter().any(|m| *m != 0), "object is empty");
        Ok(Raster {
            width: self.width,
            height: self.height,
            origin: [
                base[0] - self.width as i32 / 2,
                base[1] - self.height as i32,
            ],
            cells: self.cells.clone(),
            colors: self.colors.clone(),
            trunk: Vec::new(),
        })
    }
    pub fn resize(&mut self, w: usize, h: usize) {
        let w = w.clamp(1, 128);
        let h = h.clamp(1, 128);
        let mut cells = vec![0; w * h];
        let mut colors = vec![0; w * h];
        for y in 0..h.min(self.height) {
            for x in 0..w.min(self.width) {
                cells[y * w + x] = self.cells[y * self.width + x];
                colors[y * w + x] = self.colors[y * self.width + x];
            }
        }
        self.width = w;
        self.height = h;
        self.cells = cells;
        self.colors = colors;
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        self.validate()?;
        atomic_json(
            &root
                .join("library/objects")
                .join(format!("{}.json", self.id)),
            self,
        )
    }
}
#[derive(Clone, Serialize)]
pub struct MaterialAsset {
    pub version: u32,
    pub id: String,
    pub definition: MaterialDef,
}
impl<'de> Deserialize<'de> for MaterialAsset {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            version: u32,
            id: String,
            definition: MaterialDef,
            #[serde(default)]
            runtime_id: Option<u8>,
            #[serde(default)]
            flame: bool,
        }
        let w = Wire::deserialize(d)?;
        if w.version == 2 {
            return Ok(Self {
                version: 2,
                id: w.id,
                definition: w.definition,
            });
        }
        if w.version != 1 {
            return Err(serde::de::Error::custom(
                "unsupported material resource version",
            ));
        }
        let mut definition = w.definition;
        let profile = definition.id;
        definition.particle_motion = Some(
            definition
                .particle_motion
                .unwrap_or(crate::particle_motion_data::legacy()[profile as usize]),
        );
        definition.particle_flutter = Some(
            definition
                .particle_flutter
                .unwrap_or_else(|| crate::particle_flutter_data::legacy(profile)),
        );
        definition.particle_blast_response = Some(
            definition
                .particle_blast_response
                .unwrap_or(crate::particle_blast_data::legacy()[profile as usize]),
        );
        definition.spark_contact = Some(
            definition
                .spark_contact
                .unwrap_or_else(|| crate::spark_physics::SparkContact::for_material(profile)),
        );
        let id = w.runtime_id.ok_or_else(|| {
            serde::de::Error::custom("legacy material needs its persistent runtime_id")
        })?;
        definition.id = id;
        definition.key = format!("library_{}", w.id);
        definition.simulation_profile = Some(if w.flame { 254 } else { profile });
        if w.flame {
            definition.phase = Some(crate::engine::material::Phase::Plasma);
            definition.substance = Some(definition.key.clone());
            definition.debris = 0;
            definition.loose = false;
            definition.cohesive = false;
            definition.liquid = None;
            definition.glow.color = definition.color;
        }
        if profile == 255 {
            definition.water_color = Some(definition.color);
        }
        if definition.debris == profile {
            definition.debris = id;
        }
        Ok(Self {
            version: 2,
            id: w.id,
            definition,
        })
    }
}
impl MaterialAsset {
    pub fn from_definition(d: &MaterialDef) -> Self {
        Self {
            version: 2,
            id: d.key.clone(),
            definition: d.clone(),
        }
    }
    pub fn duplicate(&self, root: Option<&Path>) -> Result<Self> {
        let mut used: std::collections::HashSet<u8> = crate::catalog::get()
            .materials
            .iter()
            .map(|d| d.id)
            .collect();
        let assets = if let Some(root) = root {
            load_materials(root)?
        } else {
            Vec::new()
        };
        used.extend(assets.iter().map(|a| a.definition.id));
        let id = (96..=254)
            .find(|id| !used.contains(id))
            .ok_or_else(|| anyhow::anyhow!("material ID capacity exhausted"))?;
        let mut n = assets.len() + 1;
        while assets.iter().any(|a| a.id == format!("material_{n}"))
            || crate::catalog::get()
                .materials
                .iter()
                .any(|d| d.key == format!("material_{n}"))
        {
            n += 1;
        }
        let mut result = self.clone();
        result.id = format!("material_{n}");
        result.definition.id = id;
        result.definition.key = result.id.clone();
        if result.definition.debris == self.definition.id {
            result.definition.debris = id;
        }
        result.definition.name = format!("{} — копия", self.definition.name);
        Ok(result)
    }
    pub fn validate(&self, root: &Path) -> Result<()> {
        self.compiled(root)?;
        Ok(())
    }
    fn compiled(&self, root: &Path) -> Result<Catalog> {
        ensure!(
            self.version == 2 && valid_id(&self.id),
            "invalid material identity"
        );
        let mut file: MaterialFile = read_json(&root.join("catalog/materials.json"))?;
        let mut assets = load_materials(root)?;
        if let Some(old) = assets.iter_mut().find(|v| v.id == self.id) {
            *old = self.clone();
        } else {
            assets.push(self.clone());
        }
        merge_assets(&mut file, assets)?;
        Catalog::parse(
            &serde_json::to_string(&file)?,
            &std::fs::read_to_string(root.join("catalog/objects.json"))?,
        )
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        self.compiled(root)?;
        atomic_json(
            &root
                .join("library/materials")
                .join(format!("{}.json", self.id)),
            self,
        )
    }
    pub fn save_live(&self, root: &Path) -> Result<()> {
        let next = self.compiled(root)?;
        crate::catalog::validate_update(&next)?;
        atomic_json(
            &root
                .join("library/materials")
                .join(format!("{}.json", self.id)),
            self,
        )?;
        crate::catalog::install(next);
        Ok(())
    }
}
pub fn load_materials(root: &Path) -> Result<Vec<MaterialAsset>> {
    let mut wires = files(root, "materials")
        .into_iter()
        .map(|path| Ok((path.clone(), read_json::<serde_json::Value>(&path)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut used: std::collections::HashSet<u8> =
        read_json::<MaterialFile>(&root.join("catalog/materials.json"))?
            .materials
            .iter()
            .map(|d| d.id)
            .collect();
    used.insert(95);
    for (_, v) in &wires {
        if let Some(id) = if v["version"] == 1 {
            v.get("runtime_id")
        } else {
            v["definition"].get("id")
        }
        .and_then(|v| v.as_u64())
        {
            used.insert(id as u8);
        }
    }
    let mut assigned = Vec::new();
    let mut assets = Vec::new();
    for (path, v) in &mut wires {
        if v["version"] == 1 && v.get("runtime_id").is_none_or(|v| v.is_null()) {
            let id = (96..=254)
                .find(|id| !used.contains(id))
                .ok_or_else(|| anyhow::anyhow!("material ID capacity exhausted"))?;
            used.insert(id);
            v["runtime_id"] = serde_json::json!(id);
            assigned.push((path.clone(), v.clone()));
        }
        assets.push(serde_json::from_value(v.clone())?);
    }
    for (path, v) in assigned {
        atomic_json(&path, &v)?;
    }
    Ok(assets)
}
fn merge_assets(file: &mut MaterialFile, assets: Vec<MaterialAsset>) -> Result<()> {
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for asset in assets {
        ensure!(
            asset.version == 2
                && valid_id(&asset.id)
                && ids.insert(asset.definition.id)
                && names.insert(asset.id),
            "duplicate or invalid material resource"
        );
        let mut d = asset.definition;
        if d.simulation_profile == Some(255) {
            d.water_color = Some(d.color);
        }
        if let Some(old) = file.materials.iter_mut().find(|v| v.id == d.id) {
            ensure!(old.key == d.key, "material identity cannot be replaced");
            *old = d;
        } else {
            file.editor_palette.push(d.id);
            file.materials.push(d);
        }
    }
    // Legacy plasma resources used a private substance; keep their identities.
    for d in &file.materials {
        if let Some(substance) = &d.substance {
            if !file.substances.iter().any(|s| s.id == *substance)
                && d.phase == Some(crate::engine::material::Phase::Plasma)
            {
                file.substances
                    .push(crate::engine::material_library::SubstanceDef {
                        id: substance.clone(),
                        phases: vec![crate::engine::material_library::PhaseTarget {
                            phase: crate::engine::material::Phase::Plasma,
                            material: d.key.clone(),
                        }],
                        thermal: None,
                    });
            }
        }
    }
    Ok(())
}
pub fn merge_material_library(root: &Path, file: &mut MaterialFile) -> Result<()> {
    merge_assets(file, load_materials(root)?)
}

pub fn material_catalog(root: Option<&Path>) -> Result<Vec<MaterialAsset>> {
    let authored = if let Some(root) = root {
        load_materials(root)?
    } else {
        Vec::new()
    };
    let catalog = crate::catalog::get();
    let mut entries: Vec<_> = catalog
        .materials
        .iter()
        .filter(|d| d.id != 0)
        .map(|d| {
            let mut asset = MaterialAsset::from_definition(d);
            if let Some(saved) = authored.iter().find(|v| v.definition.id == d.id) {
                asset.id = saved.id.clone();
            }
            asset
        })
        .collect();
    entries.sort_by(|a, b| {
        a.definition
            .name
            .to_lowercase()
            .cmp(&b.definition.name.to_lowercase())
            .then(a.definition.id.cmp(&b.definition.id))
    });
    Ok(entries)
}
