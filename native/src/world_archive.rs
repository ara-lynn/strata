//! A bounded resident world cache; cold edits live in a private temporary archive.
use crate::{
    save::{Runs, SavedChunk},
    shared_map::SharedMap,
    terrain::{AREA, Chunk},
    world::Key,
};
use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};
pub(crate) struct Payload {
    pub key: Key,
    pub chunk: Arc<Chunk>,
    pub colors: Option<Arc<Vec<u32>>>,
    pub momentum: Option<Arc<Vec<u32>>>,
    pub thermal: Option<Arc<Vec<u32>>>,
}
impl Payload {
    pub fn pack(&self) -> SavedChunk {
        SavedChunk {
            key: self.key,
            cells: Runs::pack(self.chunk.cells.iter().map(|&v| v as u32)),
            background: Runs::pack(self.chunk.background.iter().map(|&v| v as u32)),
            anchors: Runs::pack(self.chunk.anchors.iter().map(|&v| v as u32)),
            water: Runs::pack(self.chunk.water.iter().map(|v| v.to_bits())),
            colors: self.colors.as_ref().map(|v| Runs::pack(v.iter().copied())),
            water_thermal: self.thermal.as_ref().map(|v| Runs::pack(v.iter().copied())),
            water_motion: self
                .momentum
                .as_ref()
                .map(|v| Runs::pack(v.iter().copied())),
        }
    }
}
pub(crate) fn unpack(saved: SavedChunk) -> Result<Payload> {
    let water: Vec<_> = saved
        .water
        .unpack(AREA, u32::MAX)?
        .into_iter()
        .map(f32::from_bits)
        .collect();
    ensure!(
        water
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0 && *v <= 8.0),
        "invalid archived water"
    );
    let colors = saved
        .colors
        .map(|v| v.unpack(AREA, 0xffffff).map(Arc::new))
        .transpose()?;
    let momentum = saved
        .water_motion
        .map(|v| v.unpack(AREA * 2, u32::MAX).map(Arc::new))
        .transpose()?;
    let thermal = saved
        .water_thermal
        .map(|v| v.unpack(AREA * 2, u32::MAX))
        .transpose()?;
    if let Some(v) = &thermal {
        crate::thermal::validate_checkpoint(v)?;
    }
    let thermal = thermal.map(Arc::new);
    let bytes = |v: Runs| -> Result<Vec<u8>> {
        let values = v.unpack(AREA, 254)?;
        anyhow::ensure!(
            values
                .iter()
                .all(|v| crate::catalog::get().contains(*v as u8)),
            "unknown archived material"
        );
        Ok(values.into_iter().map(|v| v as u8).collect())
    };
    let cells = bytes(saved.cells)?;
    let may_have_lava = cells
        .iter()
        .any(|m| crate::catalog::get().behavior(*m) == crate::reactive_liquids::LAVA);
    Ok(Payload {
        key: saved.key,
        chunk: Arc::new(Chunk {
            cells,
            may_have_lava,
            background: bytes(saved.background)?,
            anchors: bytes(saved.anchors)?,
            water,
            dirty: true,
            modified: true,
            water_on_gpu: false,
            collision_revision: [1; 16],
        }),
        colors,
        momentum,
        thermal,
    })
}
#[derive(Clone)]
pub(crate) struct ArchiveFile(Arc<tempfile::TempPath>);
impl ArchiveFile {
    pub fn path(&self) -> &Path {
        self.0.as_ref().as_ref()
    }
}
fn write_payload(root: &Path, payload: &Payload) -> Result<ArchiveFile> {
    use std::io::Write;
    let file = tempfile::NamedTempFile::new_in(root)?;
    let mut writer = std::io::BufWriter::new(file.as_file());
    serde_json::to_writer(&mut writer, &payload.pack())?;
    writer.flush()?;
    drop(writer);
    Ok(ArchiveFile(Arc::new(file.into_temp_path())))
}
pub(crate) enum Reply {
    Stored(Payload, Result<ArchiveFile>),
    Loaded(Key, Result<Payload>),
}
enum Job {
    Store(Payload),
    Load(Key, PathBuf),
}
pub(crate) struct Archive {
    pub files: SharedMap<Key, ArchiveFile>,
    pub directory: Arc<tempfile::TempDir>,
    storing: std::collections::HashSet<Key>,
    sender: Option<mpsc::Sender<Job>>,
    ready: mpsc::Receiver<Reply>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Archive {
    pub fn new() -> Self {
        let directory = Arc::new(
            tempfile::Builder::new()
                .prefix("strata-world-")
                .tempdir()
                .expect("world archive directory"),
        );
        let root = directory.clone();
        let (tx, rx) = mpsc::channel();
        let (done, ready) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("strata-world-archive".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let reply = match job {
                        Job::Store(payload) => {
                            let result = write_payload(root.path(), &payload);
                            Reply::Stored(payload, result)
                        }
                        Job::Load(key, path) => Reply::Loaded(
                            key,
                            (|| {
                                let saved: SavedChunk = serde_json::from_reader(
                                    std::io::BufReader::new(std::fs::File::open(path)?),
                                )?;
                                ensure!(saved.key == key, "archived chunk key mismatch");
                                unpack(saved)
                            })(),
                        ),
                    };
                    if done.send(reply).is_err() {
                        break;
                    }
                }
            })
            .expect("world archive worker");
        Self {
            files: SharedMap::new(),
            directory,
            storing: Default::default(),
            sender: Some(tx),
            ready,
            worker: Some(worker),
        }
    }
    pub fn store_now(&mut self, payload: Payload) -> Result<()> {
        let file = write_payload(self.directory.path(), &payload)?;
        self.files.insert(payload.key, file);
        Ok(())
    }
    pub fn store(&mut self, p: Payload) {
        if self.storing.len() < 8 && self.storing.insert(p.key) {
            let _ = self.sender.as_ref().unwrap().send(Job::Store(p));
        }
    }
    pub fn loading(&self, key: Key) -> bool {
        if let Some(path) = self.files.get(&key) {
            self.sender
                .as_ref()
                .unwrap()
                .send(Job::Load(key, path.path().to_path_buf()))
                .is_ok()
        } else {
            false
        }
    }
    pub fn collect(&mut self) -> Vec<Reply> {
        let mut out = Vec::new();
        for _ in 0..4 {
            match self.ready.try_recv() {
                Ok(r) => {
                    if let Reply::Stored(p, _) = &r {
                        self.storing.remove(&p.key);
                    }
                    out.push(r)
                }
                Err(_) => break,
            }
        }
        out
    }
    pub fn read(&self, key: Key) -> Result<Option<Payload>> {
        self.files
            .get(&key)
            .map(|path| {
                let saved: SavedChunk = serde_json::from_reader(std::io::BufReader::new(
                    std::fs::File::open(path.path())?,
                ))?;
                ensure!(saved.key == key, "archived chunk key mismatch");
                unpack(saved)
            })
            .transpose()
    }
}
impl Drop for Archive {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
