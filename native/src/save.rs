//! Versioned chunk deltas and rigid bodies. GPU water must be checkpointed before capture.
use crate::{
    fire::{Fuel, Jet},
    fracture::{Raster, ReleasedPixel},
    physics::{MAX_STORED_BODIES, Physics, SavedProp},
    simulation::{Grain, Simulation},
    terrain::{AREA, CHUNK, Chunk, HEIGHT, WIDTH},
    vegetation::Root,
    weapons::{Charge, Shot, Weapon},
    world::World,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
fn legacy_game_id() -> String {
    "strata".into()
}
const MAGIC: &[u8; 12] = b"STRATA-SAVE\0";
const MAX_FILE: u64 = 512 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct Runs(Vec<(u32, u32)>);
impl Runs {
    pub(crate) fn pack(values: impl IntoIterator<Item = u32>) -> Self {
        let mut runs = Vec::<(u32, u32)>::new();
        for v in values {
            if let Some((last, n)) = runs.last_mut()
                && *last == v
            {
                *n += 1;
                continue;
            }
            runs.push((v, 1));
        }
        Self(runs)
    }
    pub(crate) fn unpack(&self, length: usize, max: u32) -> Result<Vec<u32>> {
        let mut out = Vec::with_capacity(length);
        for &(v, n) in &self.0 {
            ensure!(
                v <= max && n > 0 && n as usize <= length - out.len(),
                "invalid run length"
            );
            out.resize(out.len() + n as usize, v);
        }
        ensure!(out.len() == length, "truncated chunk");
        Ok(out)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PackedRaster {
    width: usize,
    height: usize,
    origin: [i32; 2],
    cells: Runs,
    #[serde(default)]
    colors: Option<Runs>,
    #[serde(default)]
    trunk: Option<Runs>,
}
impl PackedRaster {
    pub fn pack(r: &Raster) -> Self {
        Self {
            width: r.width,
            height: r.height,
            origin: r.origin,
            cells: Runs::pack(r.cells.iter().map(|&v| v as u32)),
            colors: (!r.colors.is_empty()).then(|| Runs::pack(r.colors.iter().copied())),
            trunk: (!r.trunk.is_empty()).then(|| Runs::pack(r.trunk.iter().map(|&v| v as u32))),
        }
    }
    pub fn unpack(self) -> Result<Raster> {
        ensure!(
            self.width > 0 && self.width <= 512 && self.height > 0 && self.height <= 512,
            "invalid raster size"
        );
        let colors = self
            .colors
            .map(|c| c.unpack(self.width * self.height, 0xffffff))
            .transpose()?
            .unwrap_or_default();
        let cells = self.cells.unpack(self.width * self.height, 254)?;
        ensure!(
            cells
                .iter()
                .all(|m| crate::catalog::get().contains(*m as u8)),
            "unknown raster material"
        );
        Ok(Raster {
            trunk: self
                .trunk
                .map(|t| t.unpack(self.width * self.height, 1))
                .transpose()?
                .unwrap_or_default()
                .into_iter()
                .map(|v| v as u8)
                .collect(),
            colors,
            width: self.width,
            height: self.height,
            origin: self.origin,
            cells: cells.into_iter().map(|v| v as u8).collect(),
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedChunk {
    pub(crate) key: (i32, i32),
    pub(crate) cells: Runs,
    pub(crate) background: Runs,
    pub(crate) anchors: Runs,
    pub(crate) water: Runs,
    #[serde(default)]
    pub(crate) water_motion: Option<Runs>,
    #[serde(default)]
    pub(crate) water_thermal: Option<Runs>,
    #[serde(default)]
    pub(crate) colors: Option<Runs>,
}
#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    material_bindings: Vec<(u8, String)>,
    #[serde(default)]
    welds: Vec<crate::engine::welds::WeldSpec>,
    #[serde(default)]
    thermal_curve: Option<[f32; 4]>,
    #[serde(default)]
    thermal_mass_per_cell: Option<f32>,
    #[serde(default)]
    flow_sources: Vec<crate::engine::flows::FlowSource>,
    #[serde(default)]
    field_sources: Vec<crate::engine::fields::RadialSource>,
    #[serde(default = "legacy_game_id")]
    game_id: String,
    #[serde(default = "crate::game_data::default_surface")]
    surface_profile: crate::game_data::SurfaceDef,
    #[serde(default)]
    lake_profile: crate::water_bodies::LakeProfile,
    #[serde(default)]
    landscape_profile: crate::landscape::Profile,
    #[serde(default)]
    enemies: crate::kikimora::Kikimoras,
    #[serde(default)]
    insects: crate::insects::Insects,
    #[serde(default)]
    map_metadata: crate::editor::MapMetadata,
    #[serde(default)]
    buildings: crate::buildings::Buildings,
    #[serde(default)]
    scenery: crate::scenery::Scenery,
    vegetation: crate::flexible::Vegetation,
    weather: crate::weather::Weather,
    #[serde(default)]
    snow: crate::snow::Snow,
    #[serde(default)]
    island_profile: crate::island::Profile,
    generator: u32,
    seed: u32,
    tick: u64,
    player: [f32; 4],
    #[serde(default)]
    player_field_drive: crate::engine::drive::DrivenAxis,
    #[serde(default)]
    facing: crate::actor::Facing,
    camera: [f32; 2],
    hp: f32,
    breath: f32,
    night: bool,
    wind: f32,
    weapon: Weapon,
    chunks: Vec<SavedChunk>,
    props: Vec<SavedProp>,
    #[serde(default)]
    sleeping_rocks: Vec<PackedRaster>,
    #[serde(default)]
    sleeping_grains: Vec<Grain>,
    grains: Vec<Grain>,
    released: Vec<ReleasedPixel>,
    shots: Vec<Shot>,
    charges: Vec<Charge>,
    planted: Vec<i32>,
    roots: Vec<Root>,
    burning: Vec<(Fuel, f32)>,
    #[serde(default)]
    fire_chain_ages: Vec<(Fuel, f32)>,
    #[serde(default)]
    fire_energy: Vec<(Fuel, f32)>,
    #[serde(default)]
    coal_fraction: usize,
    jets: Vec<Jet>,
    burned: usize,
    ash: usize,
    ash_fraction: usize,
    pours: Vec<[i32; 4]>,
}
/// Immutable chunk versions can be packed and written without the game thread.
pub struct PendingSnapshot {
    header: Snapshot,
    chunks: crate::shared_map::SharedMap<crate::world::Key, Chunk>,
    colors: crate::shared_map::SharedMap<crate::world::Key, Vec<u32>>,
    momentum: crate::shared_map::SharedMap<crate::world::Key, Vec<u32>>,
    thermal: crate::shared_map::SharedMap<crate::world::Key, Vec<u32>>,
    archive: crate::shared_map::SharedMap<crate::world::Key, crate::world_archive::ArchiveFile>,
    _archive_directory: std::sync::Arc<tempfile::TempDir>,
}
impl PendingSnapshot {
    pub fn finish(mut self) -> Result<Snapshot> {
        self.header.chunks = self
            .chunks
            .iter()
            .filter(|(_, c)| c.modified)
            .map(|(&key, c)| SavedChunk {
                key,
                cells: Runs::pack(c.cells.iter().map(|&v| v as u32)),
                background: Runs::pack(c.background.iter().map(|&v| v as u32)),
                anchors: Runs::pack(c.anchors.iter().map(|&v| v as u32)),
                water: Runs::pack(c.water.iter().map(|v| v.to_bits())),
                colors: self.colors.get(&key).map(|v| Runs::pack(v.iter().copied())),
                water_thermal: self
                    .thermal
                    .get(&key)
                    .map(|v| Runs::pack(v.iter().copied())),
                water_motion: self
                    .momentum
                    .get(&key)
                    .map(|v| Runs::pack(v.iter().copied())),
            })
            .collect();
        for (&key, file) in self.archive.iter() {
            if self.chunks.contains_key(&key) {
                continue;
            }
            let saved: SavedChunk = serde_json::from_reader(std::io::BufReader::new(
                std::fs::File::open(file.path())?,
            ))?;
            ensure!(saved.key == key, "archived chunk key mismatch");
            self.header.chunks.push(saved);
        }
        Ok(self.header)
    }
}
impl Snapshot {
    pub fn capture(s: &Simulation) -> Result<Self> {
        Self::capture_deferred(s)?.finish()
    }
    pub fn capture_deferred(s: &Simulation) -> Result<PendingSnapshot> {
        ensure!(
            s.gpu_grains.leases.is_empty(),
            "GPU particle checkpoint is not complete"
        );
        ensure!(
            s.world.chunks.values().all(|c| !c.water_on_gpu),
            "water checkpoint is not complete"
        );
        let header = Self {
            material_bindings: crate::catalog::get()
                .materials
                .iter()
                .filter(|d| d.base.is_some())
                .map(|d| (d.id, d.key.clone()))
                .collect(),
            welds: s.physics.welds.specs(),
            thermal_curve: Some(crate::thermal::curve()?),
            thermal_mass_per_cell: Some(
                crate::game_data::initial()
                    .world
                    .thermal
                    .reference_mass_per_cell,
            ),
            game_id: crate::game_data::initial().manifest.id.clone(),
            surface_profile: s.world.terrain.surface_profile(),
            lake_profile: crate::game_data::initial().world.lakes,
            landscape_profile: crate::game_data::initial().world.landscape,
            enemies: s.enemies.clone(),
            insects: s.insects.clone(),
            map_metadata: s.map_metadata.clone(),
            buildings: s.buildings.clone(),
            scenery: s.scenery.clone(),
            vegetation: s.vegetation.clone(),
            weather: s.weather.clone(),
            snow: s.snow.clone(),
            island_profile: if s.world.terrain.generation_version() >= 7 {
                crate::game_data::initial().world.island
            } else {
                Default::default()
            },
            generator: s.world.terrain.generation_version(),
            seed: s.world.terrain.seed,
            tick: s.tick,
            player: [s.player.x, s.player.y, s.player.vx, s.player.vy],
            player_field_drive: s.physics.player_field_drive,
            facing: s.facing,
            camera: s.camera,
            hp: s.hp,
            breath: s.breath,
            night: s.night,
            field_sources: s.physics.fields.sources().to_vec(),
            flow_sources: s.physics.flows.sources().to_vec(),
            wind: s.wind,
            weapon: s.weapon,
            chunks: Vec::new(),
            props: s.physics.saved_props_for_snapshot(&s.world),
            sleeping_rocks: s
                .physics
                .debris_store
                .rocks
                .values()
                .flatten()
                .map(PackedRaster::pack)
                .collect(),
            sleeping_grains: s
                .physics
                .debris_store
                .grains
                .values()
                .flatten()
                .cloned()
                .collect(),
            grains: s.grains.clone(),
            released: s.physics.released_pixels.clone(),
            shots: s.shots.clone(),
            charges: s.charges.clone(),
            planted: s.forest.planted.iter().copied().collect(),
            roots: s.forest.roots.clone(),
            burning: s.fire.saved_sites(),
            fire_chain_ages: s.fire.saved_chain_ages(),
            fire_energy: s.fire.saved_energy(),
            coal_fraction: s.fire.coal_fraction,
            jets: s.fire.jets.clone(),
            burned: s.fire.burned_units,
            ash: s.fire.ash_units,
            ash_fraction: s.fire.ash_fraction,
            pours: s.water_pours.clone(),
        };
        Ok(PendingSnapshot {
            header,
            chunks: s.world.chunks.clone(),
            colors: s.world.colors.clone(),
            momentum: s.world.water_momentum.clone(),
            thermal: s.world.water_thermal.clone(),
            archive: s.world.archive.files.clone(),
            _archive_directory: s.world.archive.directory.clone(),
        })
    }
    pub fn restore(self) -> Result<Simulation> {
        self.restore_with_contacts(true)
    }
    fn restore_with_contacts(mut self, initialize_contacts: bool) -> Result<Simulation> {
        ensure!(
            self.material_bindings
                .iter()
                .all(|(id, key)| crate::catalog::get().contains(*id)
                    && crate::catalog::get().definition(*id).key == *key),
            "save requires its original material library IDs"
        );
        ensure!(
            self.game_id == crate::game_data::initial().manifest.id,
            "save belongs to a different game: {}",
            self.game_id
        );
        ensure!(
            self.surface_profile == crate::game_data::initial().world.surface,
            "world biome profile differs from the save; use its original game package or create a new map"
        );
        ensure!(
            self.generator < 5 || self.lake_profile == crate::game_data::initial().world.lakes,
            "world lake profile differs from the save; use its original game package or create a new map"
        );
        ensure!(
            self.generator < 6
                || self.landscape_profile == crate::game_data::initial().world.landscape,
            "world landscape profile differs from save; use its original game package or create a new map"
        );
        ensure!(
            self.generator < 7 || self.island_profile == crate::game_data::initial().world.island,
            "world island profile differs from save"
        );
        if let Some(mass) = self.thermal_mass_per_cell {
            ensure!(
                mass == crate::game_data::initial()
                    .world
                    .thermal
                    .reference_mass_per_cell,
                "save thermal mass calibration differs from game resources"
            );
        }
        if let Some(curve) = self.thermal_curve {
            ensure!(
                curve == crate::thermal::curve()?,
                "save thermal profile differs from game resources"
            );
        }
        ensure!(self.snow.valid(), "invalid snow state");
        ensure!(self.vegetation.valid(), "invalid flexible vegetation state");
        ensure!(self.insects.valid(), "invalid insect state");
        ensure!(self.enemies.valid(), "invalid enemy state");
        self.enemies.clear_runtime();
        let previous_terrain = crate::terrain::Terrain::with_version(self.seed, self.generator)
            .context("unsupported terrain generator")?;
        ensure!(
            self.player
                .into_iter()
                .chain(self.camera)
                .chain([self.hp, self.breath, self.wind])
                .all(f32::is_finite),
            "invalid player state"
        );
        ensure!(
            self.props.len() <= MAX_STORED_BODIES
                && self.grains.len() <= 100000
                && self.chunks.len() <= 5120,
            "save exceeds world limits"
        );
        // Existing v6+ maps keep their generation recipe. Regeneration is explicit.
        let target_terrain = if self.generator >= 6 {
            previous_terrain.clone()
        } else {
            crate::terrain::Terrain::new(self.seed)
        };
        let target_version = target_terrain.generation_version();
        let mut s = Simulation::from_terrain(target_terrain.clone());
        s.world = World::with_terrain(target_terrain);
        for c in self.chunks {
            ensure!(
                c.key.0 >= 0 && c.key.0 < WIDTH / CHUNK && c.key.1 >= 0 && c.key.1 < HEIGHT / CHUNK,
                "invalid chunk coordinate"
            );
            let water: Vec<_> = c
                .water
                .unpack(AREA, u32::MAX)?
                .into_iter()
                .map(f32::from_bits)
                .collect();
            ensure!(
                water
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.0 && *v <= 8.0),
                "invalid water volume"
            );
            if let Some(thermal) = c.water_thermal {
                let data = thermal.unpack(AREA * 2, u32::MAX)?;
                crate::thermal::validate_checkpoint(&data)?;
                s.world.water_thermal.insert(c.key, data);
            }
            if let Some(motion) = c.water_motion {
                let data = motion.unpack(AREA * 2, u32::MAX)?;
                ensure!(
                    data.iter().all(|&v| f32::from_bits(v).is_finite()),
                    "invalid fluid momentum"
                );
                s.world.water_momentum.insert(c.key, data);
            }
            let bytes = |r: Runs| -> Result<Vec<u8>> {
                let values = r.unpack(AREA, 254)?;
                ensure!(
                    values
                        .iter()
                        .all(|v| crate::catalog::get().contains(*v as u8)),
                    "unknown saved material ID"
                );
                Ok(values.into_iter().map(|v| v as u8).collect())
            };
            ensure!(
                !s.world.chunks.contains_key(&c.key) && !s.world.archive.files.contains_key(&c.key),
                "duplicate chunk"
            );
            if let Some(colors) = c.colors {
                s.world.colors.insert(c.key, colors.unpack(AREA, 0xffffff)?);
            }
            let mut chunk = Chunk {
                may_have_lava: false,
                cells: bytes(c.cells)?,
                background: bytes(c.background)?,
                anchors: bytes(c.anchors)?,
                water,
                modified: true,
                dirty: true,
                water_on_gpu: false,
                collision_revision: [1; 16],
            };
            if self.generator != target_version {
                let old = previous_terrain.generate(c.key.0, c.key.1);
                let new = s.world.terrain.generate(c.key.0, c.key.1);
                for i in 0..AREA {
                    // Rebase generated cells, never a dug hole, placed material,
                    // coloured/scorched pixel or an edited pool of water.
                    let colored = s
                        .world
                        .colors
                        .get(&c.key)
                        .is_some_and(|colors| colors[i] != 0);
                    let edited_water = chunk.water[i] != old.water[i];
                    if chunk.cells[i] == old.cells[i]
                        && !colored
                        && !(edited_water && chunk.water[i] > 0.0)
                    {
                        chunk.cells[i] = new.cells[i];
                        if !edited_water {
                            chunk.water[i] = new.water[i];
                        }
                        if chunk.anchors[i] == old.anchors[i] {
                            chunk.anchors[i] = new.anchors[i];
                        }
                    }
                    if chunk.background[i] == old.background[i] {
                        chunk.background[i] = new.background[i];
                    }
                }
            }
            chunk.may_have_lava = chunk
                .cells
                .iter()
                .any(|m| crate::catalog::get().behavior(*m) == crate::reactive_liquids::LAVA);
            s.world.restore_chunk(c.key, chunk, self.camera)?;
        }
        if self.generator != target_version {
            let old = &previous_terrain;
            for root in &mut self.roots {
                let x = root.x as i32;
                if (root.y - old.surface(x) as f32).abs() < 0.5
                    && let Some(p) = self.props.iter_mut().find(|p| {
                        p.id == root.id
                            && p.passable
                            && p.fixed
                            && p.kind == crate::physics::BodyKind::Tree
                    })
                {
                    let delta = s.world.terrain.surface(x) - old.surface(x);
                    root.y += delta as f32;
                    p.position[1] += delta as f32;
                    if let Some(r) = &mut p.raster {
                        r.origin[1] += delta;
                    }
                }
            }
            let x = self.player[0] as i32;
            if (self.player[1] + 19.0 - old.surface(x) as f32).abs() < 2.0 {
                self.player[1] += (s.world.terrain.surface(x) - old.surface(x)) as f32;
            }
        }
        s.physics = Physics::new(self.player[0], self.player[1]);
        let legacy_lamps: Vec<_> = self
            .props
            .iter()
            .filter(|p| p.glow.is_none() && self.scenery.lamps.contains(&p.id))
            .map(|p| p.id)
            .collect();
        for p in self.props {
            s.physics.restore_for_view(p, self.camera)?;
        }
        for id in legacy_lamps {
            s.physics.configure_glow(
                id,
                crate::catalog::get()
                    .preset(crate::editor::Asset::Lamp, None)
                    .glow,
            );
        }
        for packed in self.sleeping_rocks {
            let r = packed.unpack()?;
            let key = World::location(r.origin[0], r.origin[1]).0;
            s.physics.debris_store.rocks.entry(key).or_default().push(r);
        }
        for grain in self.sleeping_grains {
            let key = World::location(grain.x.floor() as i32, grain.y.floor() as i32).0;
            s.physics
                .debris_store
                .grains
                .entry(key)
                .or_default()
                .push(grain);
        }
        s.physics.welds.restore(self.welds)?;
        s.teleport(self.player[0], self.player[1]);
        s.facing = self.facing;
        s.facing.aiming = false;
        s.player.vx = self.player[2];
        s.player.vy = self.player[3];
        s.physics
            .restore_player_velocity(self.player[2], self.player[3]);
        s.camera = self.camera;
        s.world.bootstrap(s.player.x as i32, s.player.y as i32);
        if let Some(error) = &s.world.archive_error {
            anyhow::bail!("failed to restore player region: {error}");
        }
        // Generation during loading runs on the loader thread, never on the render thread.
        for cy in
            (s.camera[1] as i32).div_euclid(CHUNK)..=(s.camera[1] as i32 + 300).div_euclid(CHUNK)
        {
            for cx in (s.camera[0] as i32).div_euclid(CHUNK)
                ..=(s.camera[0] as i32 + 400).div_euclid(CHUNK)
            {
                if cx >= 0 && cy >= 0 && cx < WIDTH / CHUNK && cy < HEIGHT / CHUNK {
                    s.world
                        .chunks
                        .entry((cx, cy))
                        .or_insert_with(|| s.world.terrain.generate(cx, cy));
                }
            }
        }
        s.insects = self.insects;
        s.enemies = self.enemies;
        ensure!(
            self.map_metadata
                .environment
                .valid(crate::environment_regions::COLUMNS * crate::environment_regions::ROWS),
            "invalid environment regions"
        );
        s.map_metadata = self.map_metadata;
        s.buildings = self.buildings;
        s.scenery = self.scenery;
        s.vegetation = self.vegetation;
        s.weather = self.weather;
        s.snow = self.snow;
        s.weather.reset_transient();
        s.tick = self.tick;
        s.hp = self.hp;
        s.breath = self.breath;
        s.night = self.night;
        ensure!(
            self.player_field_drive.0.is_finite(),
            "invalid player field momentum"
        );
        s.physics.restore_field_sources(self.field_sources)?;
        s.physics.restore_flow_sources(self.flow_sources)?;
        s.physics.player_field_drive = self.player_field_drive;
        s.wind = self.wind;
        s.weapon = self.weapon;
        s.grains = self.grains;
        s.physics.released_pixels = self.released;
        s.shots = self.shots;
        s.charges = self.charges;
        s.forest.planted = self.planted.into_iter().collect();
        s.forest.roots = self.roots;
        s.fire.restore_sites(self.burning);
        ensure!(
            self.fire_chain_ages
                .iter()
                .all(|(_, age)| age.is_finite() && *age >= 0.0),
            "invalid fire chain age"
        );
        s.fire.restore_chain_ages(self.fire_chain_ages);
        s.fire.restore_energy(self.fire_energy);
        s.fire.coal_fraction = self.coal_fraction;
        s.fire.jets = self.jets;
        s.fire.burned_units = self.burned;
        s.fire.ash_units = self.ash;
        s.fire.ash_fraction = self.ash_fraction;
        s.water_pours = self.pours;
        if initialize_contacts && self.generator == target_version {
            s.snow.sync_physics(&mut s.physics);
            s.physics.initialize_restored_contacts(&s.world, s.camera);
        }
        Ok(s)
    }
    pub fn write(&self, path: &Path) -> Result<()> {
        let data = serde_json::to_vec(self)?;
        ensure!(data.len() as u64 <= MAX_FILE, "save too large");
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;
        let mut f = tempfile::NamedTempFile::new_in(parent)?;
        f.write_all(MAGIC)?;
        f.write_all(&1u32.to_le_bytes())?;
        f.write_all(&(data.len() as u64).to_le_bytes())?;
        f.write_all(&checksum(&data).to_le_bytes())?;
        f.write_all(&data)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        Ok(())
    }
    pub fn read(path: &Path) -> Result<Self> {
        let mut f = std::fs::File::open(path).context("cannot open saved world")?;
        ensure!(f.metadata()?.len() <= MAX_FILE + 28, "save too large");
        let mut header = [0u8; 28];
        f.read_exact(&mut header)?;
        ensure!(
            &header[..12] == MAGIC && u32::from_le_bytes(header[12..16].try_into()?) == 1,
            "unsupported save format"
        );
        let length = u64::from_le_bytes(header[16..24].try_into()?);
        ensure!(
            length <= MAX_FILE && f.metadata()?.len() == length + 28,
            "invalid save length"
        );
        let mut bytes = vec![0; length as usize];
        f.read_exact(&mut bytes)?;
        ensure!(
            checksum(&bytes) == u32::from_le_bytes(header[24..28].try_into()?),
            "damaged save checksum"
        );
        Ok(serde_json::from_slice(&bytes)?)
    }
}

#[cfg(test)]
#[path = "restore_bench_checks.rs"]
mod restore_bench_checks;
fn checksum(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(2166136261, |h, b| (h ^ *b as u32).wrapping_mul(16777619))
}
pub fn default_path() -> PathBuf {
    let base = dirs::data_dir()
        .map(|dir| dir.join("STRATA"))
        .unwrap_or_else(|| PathBuf::from("saves"));
    let id = &crate::game_data::initial().manifest.id;
    if id == "strata" {
        base.join("world.strata")
    } else {
        base.join("games").join(id).join("world.strata")
    }
}

pub fn legacy_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("saves/world.strata")
}
