use crate::shared_map::SharedMap;
use crate::terrain::{CHUNK, Chunk, HEIGHT, Terrain, WIDTH};
use std::sync::Arc;
use std::{collections::HashSet, sync::mpsc, thread};
pub type Key = (i32, i32);
pub struct World {
    pub material_emitters: std::collections::VecDeque<(i32, i32, u8)>,
    pub phase_revision: u64,
    pub liquid_changes: Vec<(i32, i32)>,
    pub terrain: Terrain,
    pub(crate) archive: crate::world_archive::Archive,
    pub archive_error: Option<String>,
    pub chunks: SharedMap<Key, Chunk>,
    pub water_momentum: SharedMap<Key, Vec<u32>>,
    pub water_thermal: SharedMap<Key, Vec<u32>>,
    pub colors: SharedMap<Key, Vec<u32>>,
    pub structural_changes: Vec<(i32, i32)>,
    pending: HashSet<Key>,
    request: Option<mpsc::Sender<Key>>,
    ready: mpsc::Receiver<(Key, Chunk)>,
    worker: Option<thread::JoinHandle<()>>,
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl World {
    pub fn new(seed: u32) -> Self {
        Self::with_terrain(Terrain::new(seed))
    }
    pub fn with_terrain(terrain: Terrain) -> Self {
        let worker_terrain = terrain.clone();
        let (tx, rx) = mpsc::channel::<Key>();
        let (result, ready) = mpsc::channel();
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancelled = stopped.clone();
        let worker = thread::Builder::new()
            .name("strata-terrain".into())
            .spawn(move || {
                while let Ok(key) = rx.recv() {
                    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    if result
                        .send((key, worker_terrain.generate(key.0, key.1)))
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .expect("terrain worker");
        Self {
            material_emitters: Default::default(),
            phase_revision: 0,
            terrain,
            liquid_changes: Vec::new(),
            archive: crate::world_archive::Archive::new(),
            archive_error: None,
            chunks: SharedMap::new(),
            water_momentum: SharedMap::new(),
            water_thermal: SharedMap::new(),
            colors: SharedMap::new(),
            structural_changes: Vec::new(),
            pending: HashSet::new(),
            request: Some(tx),
            ready,
            worker: Some(worker),
            stopped,
        }
    }
    fn queue_emitters(&mut self, key: Key, chunk: &Chunk) {
        if !crate::catalog::get()
            .materials
            .iter()
            .any(|d| crate::catalog::get().plasma_material(d.id))
        {
            return;
        }
        for (i, &m) in chunk.cells.iter().enumerate() {
            if crate::catalog::get().plasma_material(m) {
                self.material_emitters.push_back((
                    key.0 * 128 + (i % 128) as i32,
                    key.1 * 128 + (i / 128) as i32,
                    m,
                ));
            }
        }
    }
    fn install_archived(&mut self, p: crate::world_archive::Payload) {
        if self.chunks.contains_key(&p.key) {
            return;
        }
        self.queue_emitters(p.key, &p.chunk);
        if let Some(colors) = p.colors {
            self.colors.insert(
                p.key,
                Arc::try_unwrap(colors).unwrap_or_else(|v| (*v).clone()),
            );
        }
        if let Some(thermal) = p.thermal {
            self.water_thermal.insert(
                p.key,
                Arc::try_unwrap(thermal).unwrap_or_else(|v| (*v).clone()),
            );
        }
        if let Some(momentum) = p.momentum {
            self.water_momentum.insert(
                p.key,
                Arc::try_unwrap(momentum).unwrap_or_else(|v| (*v).clone()),
            );
        }
        self.chunks.insert(
            p.key,
            Arc::try_unwrap(p.chunk).unwrap_or_else(|v| (*v).clone()),
        );
    }
    pub(crate) fn restore_chunk(
        &mut self,
        key: Key,
        chunk: Chunk,
        camera: [f32; 2],
    ) -> anyhow::Result<()> {
        let centre = (
            (camera[0] as i32 + 200) / CHUNK,
            (camera[1] as i32 + 150) / CHUNK,
        );
        if (key.0 - centre.0).abs() <= 5 && (key.1 - centre.1).abs() <= 5 {
            self.queue_emitters(key, &chunk);
            self.chunks.insert(key, chunk);
            return Ok(());
        }
        let p = crate::world_archive::Payload {
            key,
            chunk: Arc::new(chunk),
            colors: self.colors.remove(&key).map(Arc::new),
            momentum: self.water_momentum.remove(&key).map(Arc::new),
            thermal: self.water_thermal.remove(&key).map(Arc::new),
        };
        self.archive.store_now(p)
    }
    pub fn bootstrap(&mut self, x: i32, y: i32) {
        for cy in (y - 24).div_euclid(CHUNK)..=(y + 24).div_euclid(CHUNK) {
            for cx in (x - 24).div_euclid(CHUNK)..=(x + 24).div_euclid(CHUNK) {
                let key = (cx, cy);
                if !self.chunks.contains_key(&key) {
                    match self.archive.read(key) {
                        Ok(Some(p)) => {
                            self.install_archived(p);
                            continue;
                        }
                        Err(error) => {
                            self.archive_error = Some(error.to_string());
                            continue;
                        }
                        _ => {}
                    }
                }
                let terrain = &self.terrain;
                self.chunks
                    .entry((cx, cy))
                    .or_insert_with(|| terrain.generate(cx, cy));
            }
        }
    }
    pub fn stream(&mut self, camera: [f32; 2]) {
        for reply in self.archive.collect() {
            match reply {
                crate::world_archive::Reply::Stored(p, Ok(path)) => {
                    if self.chunks.is_current(&p.key, &p.chunk) && !p.chunk.water_on_gpu {
                        self.archive.files.insert(p.key, path);
                        if (p.key.0 - (camera[0] as i32 + 200) / CHUNK).abs() > 5
                            || (p.key.1 - (camera[1] as i32 + 150) / CHUNK).abs() > 5
                        {
                            self.chunks.remove(&p.key);
                            self.colors.remove(&p.key);
                            self.water_momentum.remove(&p.key);
                            self.water_thermal.remove(&p.key);
                        }
                    }
                }
                crate::world_archive::Reply::Stored(_, Err(error)) => {
                    self.archive_error = Some(error.to_string())
                }
                crate::world_archive::Reply::Loaded(key, result) => {
                    self.pending.remove(&key);
                    match result {
                        Ok(p) => self.install_archived(p),
                        Err(error) => self.archive_error = Some(error.to_string()),
                    }
                }
            }
        }
        // Only a bounded number of completed jobs are integrated per frame.
        for _ in 0..4 {
            match self.ready.try_recv() {
                Ok((key, chunk)) => {
                    self.pending.remove(&key);
                    self.chunks.entry(key).or_insert(chunk);
                }
                Err(_) => break,
            }
        }
        let centre = (
            ((camera[0] + 200.0) as i32).div_euclid(CHUNK),
            ((camera[1] + 150.0) as i32).div_euclid(CHUNK),
        );
        // Near cells before the prefetch ring. No generation on the render thread.
        for radius in 0i32..=3 {
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if dx.abs().max(dy.abs()) != radius {
                        continue;
                    }
                    let key = (centre.0 + dx, centre.1 + dy);
                    if key.0 < 0 || key.1 < 0 || key.0 >= WIDTH / CHUNK || key.1 >= HEIGHT / CHUNK {
                        continue;
                    }
                    if self.pending.len() < 96
                        && !self.chunks.contains_key(&key)
                        && self.pending.insert(key)
                        && !self.archive.loading(key)
                    {
                        let _ = self.request.as_ref().unwrap().send(key);
                    }
                }
            }
        }
        let cold: Vec<_> = self
            .chunks
            .iter()
            .filter(|(key, c)| {
                c.modified
                    && !c.water_on_gpu
                    && ((key.0 - centre.0).abs() > 5 || (key.1 - centre.1).abs() > 5)
            })
            .map(|(&key, _)| key)
            .take(2)
            .collect();
        for key in cold {
            self.archive.store(crate::world_archive::Payload {
                key,
                chunk: self.chunks.shared(&key).unwrap(),
                colors: self.colors.shared(&key),
                momentum: self.water_momentum.shared(&key),
                thermal: self.water_thermal.shared(&key),
            });
        }
        // Unmodified terrain is reproducible; edits are evicted after archive acknowledgement.
        if self.chunks.len() > 160 {
            self.chunks.retain(|&(x, y), c| {
                c.modified
                    || c.water_on_gpu
                    || (x - centre.0).abs() <= 5 && (y - centre.1).abs() <= 5
            });
        }
    }
    pub fn location(x: i32, y: i32) -> (Key, usize) {
        (
            (x.div_euclid(CHUNK), y.div_euclid(CHUNK)),
            (y.rem_euclid(CHUNK) * CHUNK + x.rem_euclid(CHUNK)) as usize,
        )
    }
    pub fn get(&self, x: i32, y: i32) -> Option<u8> {
        if !(0..WIDTH).contains(&x) || y >= HEIGHT {
            return Some(2);
        }
        if y < 0 {
            return Some(0);
        }
        let (key, i) = Self::location(x, y);
        self.chunks.get(&key).map(|c| c.cells[i])
    }
    /// Material and four-neighbour equality in one chunk lookup for interior
    /// cells. The halo uses ordinary world reads, including unloaded boundaries.
    pub fn material_cross(&self, x: i32, y: i32) -> Option<(u8, bool)> {
        if !(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) {
            return None;
        }
        let (key, i) = Self::location(x, y);
        let chunk = self.chunks.get(&key)?;
        let value = chunk.cells[i];
        let uniform =
            crate::engine::cell_neighborhood::uniform_cross(&chunk.cells, i, CHUNK as usize)
                .unwrap_or_else(|| {
                    [(-1, 0), (1, 0), (0, -1), (0, 1)]
                        .into_iter()
                        .all(|(dx, dy)| self.get(x + dx, y + dy) == Some(value))
                });
        Some((value, uniform))
    }
    /// Read contiguous cells with one chunk lookup per span. `missing` lets
    /// collision treat unloaded terrain as solid and settling ignore it.
    pub fn material_row(&self, x: i32, y: i32, out: &mut [u8], missing: u8) {
        let mut i = 0;
        while i < out.len() {
            let xx = x + i as i32;
            let n = ((CHUNK - xx.rem_euclid(CHUNK)) as usize).min(out.len() - i);
            let span = &mut out[i..i + n];
            if !(0..WIDTH).contains(&xx) || y >= HEIGHT {
                span.fill(2);
            } else if y < 0 {
                span.fill(0);
            } else {
                let (key, offset) = Self::location(xx, y);
                if let Some(chunk) = self.chunks.get(&key) {
                    span.copy_from_slice(&chunk.cells[offset..offset + n]);
                } else {
                    span.fill(missing);
                }
            }
            i += n;
        }
    }
    pub fn color(&self, x: i32, y: i32) -> u32 {
        let (key, i) = Self::location(x, y);
        self.colors.get(&key).map_or(0, |c| c[i])
    }
    pub fn set_colored(&mut self, x: i32, y: i32, mat: u8, color: u32) -> bool {
        if !self.set(x, y, mat) {
            return false;
        }
        let (key, i) = Self::location(x, y);
        if color != 0 || self.colors.contains_key(&key) {
            let colors = self
                .colors
                .entry(key)
                .or_insert_with(|| vec![0; crate::terrain::AREA]);
            if colors[i] != color {
                colors[i] = color;
                if let Some(c) = self.chunks.get_mut(&key) {
                    c.dirty = true;
                    c.modified = true;
                }
            }
        }
        true
    }
    pub fn solid(&self, x: i32, y: i32) -> bool {
        self.get(x, y)
            .is_none_or(crate::reactive_liquids::solid_material)
    }
    pub fn anchored(&self, x: i32, y: i32) -> bool {
        let (k, i) = Self::location(x, y);
        self.chunks
            .get(&k)
            .is_some_and(|c| c.anchors[i] != 0 && c.anchors[i] == c.cells[i])
    }
    pub fn set(&mut self, x: i32, y: i32, mat: u8) -> bool {
        if !(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) {
            return false;
        }
        let (key, i) = Self::location(x, y);
        if let Some(c) = self.chunks.get_mut(&key) {
            if c.cells[i] == mat {
                return true;
            }
            if mat == crate::game_data::initial().world.thermal.solid
                || c.cells[i] == crate::game_data::initial().world.thermal.solid
            {
                self.phase_revision = self.phase_revision.wrapping_add(1);
            }
            if mat == 0
                && crate::fracture::cohesive(c.cells[i])
                && self.structural_changes.len() < 4096
            {
                self.structural_changes.push((x, y));
            }
            if crate::reactive_liquids::is_liquid(mat)
                || crate::reactive_liquids::is_liquid(c.cells[i])
            {
                self.liquid_changes.push((x, y));
            }
            let collision_changed = (!crate::reactive_liquids::is_liquid(mat)
                && !crate::reactive_liquids::is_liquid(c.cells[i]))
                || crate::reactive_liquids::solid_material(mat)
                    != crate::reactive_liquids::solid_material(c.cells[i]);
            c.may_have_lava |= mat == crate::reactive_liquids::LAVA
                || mat >= 96
                    && crate::catalog::get().behavior(mat) == crate::reactive_liquids::LAVA;
            c.cells[i] = mat;
            if crate::catalog::get().plasma_material(mat) {
                self.material_emitters.push_back((x, y, mat));
            }
            if let Some(colors) = self.colors.get_mut(&key) {
                colors[i] = 0;
            }
            let tile = (y.rem_euclid(CHUNK) / 32 * 4 + x.rem_euclid(CHUNK) / 32) as usize;
            if collision_changed {
                c.collision_revision[tile] = c.collision_revision[tile].wrapping_add(1);
            }
            c.dirty = true;
            c.modified = true;
            true
        } else {
            false
        }
    }
}
impl Drop for World {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.request.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
