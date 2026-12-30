//! Read-only editor overview. Generation/archive IO run off the simulation thread.
use crate::{
    shared_map::SharedMap,
    terrain::{CHUNK, Chunk, HEIGHT, Terrain, WIDTH},
    world::{Key, World},
    world_archive::{self, ArchiveFile},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

pub const STEP: usize = 8;
pub const SIZE: [usize; 2] = [WIDTH as usize / STEP, HEIGHT as usize / STEP];
struct Snapshot {
    terrain: Terrain,
    chunks: SharedMap<Key, Chunk>,
    colors: SharedMap<Key, Vec<u32>>,
    files: SharedMap<Key, ArchiveFile>,
    // Archive paths remain valid even if the document is replaced while baking.
    _directory: Arc<tempfile::TempDir>,
    palette: [[u8; 3]; 256],
}
impl Snapshot {
    fn new(world: &World) -> anyhow::Result<Self> {
        anyhow::ensure!(
            world.chunks.values().all(|c| !c.water_on_gpu),
            "Дождитесь синхронизации воды для обзора"
        );
        let catalog = crate::catalog::get();
        let mut palette = [[0; 3]; 256];
        for d in &catalog.materials {
            palette[d.id as usize] = if d.id == 255 {
                d.water_color.unwrap_or([31, 107, 145])
            } else {
                d.color
            };
        }
        Ok(Self {
            terrain: world.terrain.clone(),
            chunks: world.chunks.clone(),
            colors: world.colors.clone(),
            files: world.archive.files.clone(),
            _directory: world.archive.directory.clone(),
            palette,
        })
    }
    fn chunk(&self, key: Key) -> anyhow::Result<(Arc<Chunk>, Option<Arc<Vec<u32>>>)> {
        if let Some(c) = self.chunks.shared(&key) {
            return Ok((c, self.colors.shared(&key)));
        }
        if let Some(file) = self.files.get(&key) {
            let saved: crate::save::SavedChunk = serde_json::from_reader(std::io::BufReader::new(
                std::fs::File::open(file.path())?,
            ))?;
            anyhow::ensure!(saved.key == key, "Неверная координата архивного чанка");
            let p = world_archive::unpack(saved)?;
            return Ok((p.chunk, p.colors));
        }
        Ok((Arc::new(self.terrain.generate(key.0, key.1)), None))
    }
    fn bake(&self, cancel: &AtomicBool, progress: &AtomicUsize) -> anyhow::Result<Option<Vec<u8>>> {
        let mut pixels = vec![0; SIZE[0] * SIZE[1] * 4];
        for cy in 0..HEIGHT / CHUNK {
            for cx in 0..WIDTH / CHUNK {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                let (chunk, colors) = self.chunk((cx, cy))?;
                paint_chunk(
                    &mut pixels,
                    (cx, cy),
                    &chunk,
                    colors.as_deref().map(Vec::as_slice),
                    &self.palette,
                    &self.terrain,
                );
                progress.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(Some(pixels))
    }
}
fn paint_chunk(
    pixels: &mut [u8],
    key: Key,
    chunk: &Chunk,
    colors: Option<&[u32]>,
    palette: &[[u8; 3]; 256],
    terrain: &Terrain,
) {
    for y in (0..CHUNK as usize).step_by(STEP) {
        for x in (0..CHUNK as usize).step_by(STEP) {
            let i = (y + STEP / 2) * CHUNK as usize + x + STEP / 2;
            let mat = chunk.cells[i] as usize;
            let color = if mat != 0 {
                match colors.map_or(0, |c| c[i]) {
                    0 => palette[mat],
                    c => [(c >> 16) as u8, (c >> 8) as u8, c as u8],
                }
            } else if chunk.water[i] > 0.05 {
                palette[255]
            } else if chunk.background[i] != 0 {
                palette[chunk.background[i] as usize].map(|v| (v as f32 * 0.28) as u8)
            } else if key.1 * CHUNK + y as i32 > terrain.surface(key.0 * CHUNK + x as i32) {
                [11, 15, 22]
            } else {
                [42, 65, 79]
            };
            let px = (key.0 as usize * CHUNK as usize + x) / STEP;
            let py = (key.1 as usize * CHUNK as usize + y) / STEP;
            let dst = (py * SIZE[0] + px) * 4;
            pixels[dst..dst + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
}

/// One bounded job/result; no live world, GPU or Rapier access on the worker.
pub struct Overview {
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    ready: mpsc::Receiver<anyhow::Result<Option<Vec<u8>>>>,
}
impl Overview {
    pub fn start(world: &World) -> anyhow::Result<Self> {
        let snapshot = Snapshot::new(world)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let (send, ready) = mpsc::sync_channel(1);
        let (c, p) = (cancel.clone(), progress.clone());
        std::thread::Builder::new()
            .name("editor-overview".into())
            .spawn(move || {
                let _ = send.send(snapshot.bake(&c, &p));
            })?;
        Ok(Self {
            cancel,
            progress,
            ready,
        })
    }
    pub fn poll(&self) -> Option<anyhow::Result<Option<Vec<u8>>>> {
        match self.ready.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!(
                "Поток построения обзора завершился без результата"
            ))),
        }
    }
    pub fn progress(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / ((WIDTH / CHUNK) * (HEIGHT / CHUNK)) as f32
    }
}
impl Drop for Overview {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunk_sampling_keeps_edits_water_and_custom_colors() {
        let terrain = Terrain::new(137);
        let mut c = terrain.generate(0, 0);
        c.cells.fill(0);
        c.background.fill(0);
        c.water.fill(0.0);
        let i = STEP / 2 * CHUNK as usize + STEP / 2;
        c.cells[i] = 2;
        let mut colors = vec![0; crate::terrain::AREA];
        colors[i] = 0xabcdef;
        c.water[i + STEP] = 1.0;
        let mut palette = [[20, 30, 40]; 256];
        palette[255] = [1, 2, 3];
        let mut image = vec![0; SIZE[0] * SIZE[1] * 4];
        paint_chunk(&mut image, (0, 0), &c, Some(&colors), &palette, &terrain);
        assert_eq!(&image[..8], &[171, 205, 239, 255, 1, 2, 3, 255]);
        paint_chunk(
            &mut image,
            (WIDTH / CHUNK - 1, HEIGHT / CHUNK - 1),
            &c,
            None,
            &palette,
            &terrain,
        );
        assert_eq!(image.len(), 5_242_880);
    }
    #[test]
    fn snapshot_does_not_stream_or_mutate_world_and_rejects_live_water() {
        let mut world = World::new(137);
        let before = world.chunks.len();
        let s = Snapshot::new(&world).unwrap();
        let key = (WIDTH / CHUNK - 1, HEIGHT / CHUNK - 1);
        s.chunk(key).unwrap();
        assert_eq!(world.chunks.len(), before);
        let mut chunk = world.terrain.generate(0, 0);
        chunk.water_on_gpu = true;
        world.chunks.insert((0, 0), chunk);
        assert!(Snapshot::new(&world).is_err());
    }
    #[test]
    fn archived_edits_are_read_and_corruption_is_reported() {
        let mut world = World::new(137);
        let key = (10, 20);
        let mut c = world.terrain.generate(key.0, key.1);
        c.cells.fill(8);
        world
            .archive
            .store_now(world_archive::Payload {
                key,
                chunk: Arc::new(c),
                colors: Some(Arc::new(vec![0x123456; crate::terrain::AREA])),
                momentum: None,
                thermal: None,
            })
            .unwrap();
        let s = Snapshot::new(&world).unwrap();
        assert_eq!(s.chunk(key).unwrap().0.cells[0], 8);
        assert_eq!(s.chunk(key).unwrap().1.unwrap()[0], 0x123456);
        // A newer resident edit takes precedence over the archive.
        let mut current = world.terrain.generate(key.0, key.1);
        current.cells.fill(3);
        world.chunks.insert(key, current);
        assert_eq!(
            Snapshot::new(&world).unwrap().chunk(key).unwrap().0.cells[0],
            3
        );
        std::fs::write(world.archive.files.get(&key).unwrap().path(), b"broken").unwrap();
        assert!(s.chunk(key).is_err());
        assert_eq!(world.chunks.len(), 1);
    }
    #[test]
    fn cancellation_does_not_generate_the_world() {
        let world = World::new(137);
        let snapshot = Snapshot::new(&world).unwrap();
        let progress = AtomicUsize::new(0);
        assert!(
            snapshot
                .bake(&AtomicBool::new(true), &progress)
                .unwrap()
                .is_none()
        );
        assert_eq!(progress.load(Ordering::Relaxed), 0);
    }
}
