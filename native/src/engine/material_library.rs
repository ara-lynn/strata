//! Startup compiler for game-independent substance/phase identities.
//! Dense handles belong to one immutable library; stable strings are never tick lookups.
use super::{
    material::Phase,
    thermal::{ThermalCurve, ThermalDef},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::ops::Range;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubstanceDef {
    pub id: String,
    pub phases: Vec<PhaseTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<ThermalDef>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseTarget {
    pub phase: Phase,
    pub material: String,
}
#[derive(Clone, Debug)]
pub struct MaterialDef {
    pub id: String,
    pub substance: String,
    pub phase: Phase,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaterialIndex(u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SubstanceIndex(u16);
impl MaterialIndex {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}
impl SubstanceIndex {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}
#[derive(Debug)]
pub struct CompiledMaterial {
    pub id: Box<str>,
    pub substance: SubstanceIndex,
    pub phase: Phase,
}
#[derive(Debug)]
pub struct CompiledSubstance {
    pub id: Box<str>,
    targets: [Option<MaterialIndex>; 4],
    variants: [Range<usize>; 4],
    pub thermal: Option<ThermalCurve>,
}
impl CompiledSubstance {
    pub fn phase_target(&self, phase: Phase) -> Option<MaterialIndex> {
        self.targets[phase.slot()]
    }
}
#[derive(Debug)]
pub struct MaterialLibrary {
    materials: Vec<CompiledMaterial>,
    substances: Vec<CompiledSubstance>,
    variants: Vec<MaterialIndex>,
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.as_bytes()[0].is_ascii_alphabetic()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:.-".contains(&b))
}
impl MaterialLibrary {
    pub fn compile(
        mut substances: Vec<SubstanceDef>,
        mut materials: Vec<MaterialDef>,
    ) -> Result<Self> {
        ensure!(
            substances.len() <= usize::from(u16::MAX) && materials.len() <= usize::from(u16::MAX),
            "material library exceeds index capacity"
        );
        substances.sort_by(|a, b| a.id.cmp(&b.id));
        materials.sort_by(|a, b| a.id.cmp(&b.id));
        ensure!(
            substances.iter().all(|s| valid_id(&s.id)) && materials.iter().all(|m| valid_id(&m.id)),
            "invalid stable material/substance ID"
        );
        ensure!(
            substances.windows(2).all(|v| v[0].id != v[1].id)
                && materials.windows(2).all(|v| v[0].id != v[1].id),
            "duplicate stable material/substance ID"
        );
        let compiled_materials: Vec<_> = materials
            .iter()
            .map(|m| {
                let i = substances
                    .binary_search_by(|s| s.id.cmp(&m.substance))
                    .map_err(|_| {
                        anyhow::anyhow!("unknown substance {} in {}", m.substance, m.id)
                    })?;
                Ok(CompiledMaterial {
                    id: m.id.clone().into_boxed_str(),
                    substance: SubstanceIndex(i as u16),
                    phase: m.phase,
                })
            })
            .collect::<Result<_>>()?;
        let mut compiled_substances = Vec::with_capacity(substances.len());
        for (i, s) in substances.iter().enumerate() {
            ensure!(
                !s.phases.is_empty() && s.phases.len() <= 4,
                "invalid phase count in {}",
                s.id
            );
            let mut targets = [None; 4];
            for p in &s.phases {
                ensure!(
                    targets[p.phase.slot()].is_none(),
                    "duplicate phase target in {}",
                    s.id
                );
                let at = materials
                    .binary_search_by(|m| m.id.cmp(&p.material))
                    .map_err(|_| {
                        anyhow::anyhow!("unknown phase target {} in {}", p.material, s.id)
                    })?;
                let m = &compiled_materials[at];
                ensure!(
                    m.substance.index() == i && m.phase == p.phase,
                    "phase target belongs to another substance/phase: {}",
                    p.material
                );
                targets[p.phase.slot()] = Some(MaterialIndex(at as u16));
            }
            let thermal = s
                .thermal
                .as_ref()
                .map(|model| {
                    model
                        .compile()
                        .with_context(|| format!("thermal model {}", s.id))
                })
                .transpose()?;
            if let Some(curve) = &thermal {
                ensure!(
                    curve.phases().len() == s.phases.len()
                        && curve.phases().all(|p| targets[p.slot()].is_some()),
                    "thermal phases do not match substance {}",
                    s.id
                );
            }
            compiled_substances.push(CompiledSubstance {
                id: s.id.clone().into_boxed_str(),
                targets,
                variants: std::array::from_fn(|_| 0..0),
                thermal,
            });
        }
        for m in &compiled_materials {
            ensure!(
                compiled_substances[m.substance.index()].targets[m.phase.slot()].is_some(),
                "material {} uses undeclared phase",
                m.id
            );
        }
        let mut variants: Vec<_> = (0..materials.len())
            .map(|i| MaterialIndex(i as u16))
            .collect();
        variants.sort_by_key(|i| {
            let m = &compiled_materials[i.index()];
            (m.substance, m.phase.slot(), *i)
        });
        let mut offset = 0;
        for (si, s) in compiled_substances.iter_mut().enumerate() {
            for (phase, range) in s.variants.iter_mut().enumerate() {
                let start = offset;
                while offset < variants.len() {
                    let m = &compiled_materials[variants[offset].index()];
                    if m.substance.index() != si || m.phase.slot() != phase {
                        break;
                    }
                    offset += 1;
                }
                *range = start..offset;
            }
        }
        Ok(Self {
            materials: compiled_materials,
            substances: compiled_substances,
            variants,
        })
    }
    /// Authoring/startup only. Runtime systems retain the resolved typed handle.
    pub fn find_material(&self, id: &str) -> Option<MaterialIndex> {
        self.materials
            .binary_search_by(|m| m.id.as_ref().cmp(id))
            .ok()
            .map(|i| MaterialIndex(i as u16))
    }
    pub fn find_substance(&self, id: &str) -> Option<SubstanceIndex> {
        self.substances
            .binary_search_by(|s| s.id.as_ref().cmp(id))
            .ok()
            .map(|i| SubstanceIndex(i as u16))
    }
    pub fn material(&self, index: MaterialIndex) -> Option<&CompiledMaterial> {
        self.materials.get(index.index())
    }
    pub fn substance(&self, index: SubstanceIndex) -> Option<&CompiledSubstance> {
        self.substances.get(index.index())
    }
    pub fn phase_variants(&self, index: SubstanceIndex, phase: Phase) -> Option<&[MaterialIndex]> {
        self.substance(index)
            .map(|s| &self.variants[s.variants[phase.slot()].clone()])
    }
    pub fn materials(&self) -> &[CompiledMaterial] {
        &self.materials
    }
    pub fn substances(&self) -> &[CompiledSubstance] {
        &self.substances
    }
}
