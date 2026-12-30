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
            self.colors.iter().all(|c| *c <= 0xffffff) && self.cells.iter().all(|m| *m < 22),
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
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialVariant {
    pub version: u32,
    pub id: String,
    #[serde(default)]
    pub flame: bool,
    pub definition: MaterialDef,
}
impl MaterialVariant {
    pub fn save(&self, root: &Path) -> Result<()> {
        ensure!(
            self.version == 1 && valid_id(&self.id),
            "invalid material variant identity"
        );
        self.compiled_catalog(root)?;
        atomic_json(
            &root
                .join("library/materials")
                .join(format!("{}.json", self.id)),
            self,
        )
    }
    fn compiled_catalog(&self, root: &Path) -> Result<MaterialFile> {
        let mut file: MaterialFile = read_json(&root.join("catalog/materials.json"))?;
        let slot = file
            .materials
            .iter_mut()
            .find(|d| d.id == self.definition.id)
            .ok_or_else(|| anyhow::anyhow!("unknown material slot"))?;
        ensure!(
            slot.key == self.definition.key,
            "material behavior identity cannot change"
        );
        *slot = self.definition.clone();
        if slot.id == 255 {
            slot.water_color = Some(self.definition.color);
        }
        let objects = std::fs::read_to_string(root.join("catalog/objects.json"))?;
        Catalog::parse(&serde_json::to_string(&file)?, &objects)?;
        Ok(file)
    }
    pub fn apply(&self, root: &Path) -> Result<()> {
        if self.flame {
            self.compiled_catalog(root)?;
            let path = root.join("catalog/objects.json");
            let mut objects: crate::catalog::ObjectFile = read_json(&path)?;
            let mut glow = self.definition.glow;
            glow.color = self.definition.color;
            objects.fire_glow = glow;
            let materials = std::fs::read_to_string(root.join("catalog/materials.json"))?;
            Catalog::parse(&materials, &serde_json::to_string(&objects)?)?;
            return atomic_json(&path, &objects);
        }
        let file = self.compiled_catalog(root)?;
        atomic_json(&root.join("catalog/materials.json"), &file)
    }
}
