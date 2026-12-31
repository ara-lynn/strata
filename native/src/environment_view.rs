//! Bounded background work for a coarse, world-aligned environment blend mask.
use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use strata_native::{
    environment_regions::{CELL, COLUMNS, Region},
    simulation::Simulation,
    terrain::{Chunk, Terrain},
    world::Key,
};
const N: usize = 48;
pub const SIDE: usize = 40;
type CacheKey = ([i32; 2], u32, u32, u64, u16, Vec<(Key, [u64; 16])>);
struct Job {
    id: u64,
    origin: [i32; 2],
    terrain: Terrain,
    chunks: HashMap<Key, Arc<Chunk>>,
    manual: Vec<Region>,
    feather: u16,
}
struct Done {
    elapsed_ms: f64,
    id: u64,
    origin: [i32; 2],
    values: [u8; SIDE * SIDE],
}
fn bake(job: Job) -> Done {
    let started = Instant::now();
    let mut solid = vec![false; N * N];
    let mut sky = vec![false; N * N];
    for x in 0..N {
        let wx = job.origin[0] + x as i32 * CELL;
        let surface = job.terrain.surface(wx + 8);
        let start = (job.origin[1] - 512).max(0);
        let mut open = start <= surface;
        for wy in start..job.origin[1] {
            if !open {
                break;
            }
            let key = (wx.div_euclid(128), wy.div_euclid(128));
            if let Some(c) = job.chunks.get(&key) {
                let i = (wy.rem_euclid(128) * 128 + (wx + 8).rem_euclid(128)) as usize;
                if strata_native::environment_regions::terrain(c.cells[i]) {
                    open = false;
                }
            } else if wy >= surface {
                open = false;
            }
        }
        for y in 0..N {
            let wy = job.origin[1] + y as i32 * CELL;
            let i = y * N + x;
            solid[i] = if let Some(c) = job.chunks.get(&(wx.div_euclid(128), wy.div_euclid(128))) {
                let mut count = 0;
                let base = (wy.rem_euclid(128) * 128 + wx.rem_euclid(128)) as usize;
                for yy in 0..16 {
                    for xx in 0..16 {
                        count += usize::from(strata_native::environment_regions::terrain(
                            c.cells[base + yy * 128 + xx],
                        ));
                    }
                }
                count >= 16
            } else {
                wy + 8 >= surface
            };
            if wx < 0 || wx >= strata_native::terrain::WIDTH {
                solid[i] = true;
            }
            if wy < 0 {
                solid[i] = false;
            }
            open &= !solid[i];
            sky[i] = open;
        }
    }
    let mut values = strata_native::engine::environment::classify(N, N, &solid, &sky);
    for (v, m) in values.iter_mut().zip(job.manual) {
        match m {
            Region::Auto => {}
            Region::Outside => *v = 0,
            Region::Cave => *v = 255,
        }
    }
    strata_native::engine::environment::smooth(
        N,
        N,
        &mut values,
        (job.feather as usize).div_ceil(32).clamp(1, 3),
    );
    let result = std::array::from_fn(|i| values[(i / SIDE + 4) * N + i % SIDE + 4]);
    Done {
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        id: job.id,
        origin: job.origin.map(|v| v + 64),
        values: result,
    }
}
pub struct EnvironmentView {
    request: Option<mpsc::SyncSender<Job>>,
    result: mpsc::Receiver<Done>,
    worker: Option<std::thread::JoinHandle<()>>,
    pending: Option<(u64, CacheKey)>,
    applied: Option<CacheKey>,
    sequence: u64,
    last: Instant,
    pub last_bake_ms: f64,
    pub origin: [i32; 2],
    pub values: [u8; SIDE * SIDE],
    pub valid: bool,
    pub settled: bool,
}
impl EnvironmentView {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let (done, result) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("strata-environment".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    if done.send(bake(job)).is_err() {
                        break;
                    }
                }
            })
            .expect("environment worker");
        Self {
            request: Some(tx),
            result,
            worker: Some(worker),
            pending: None,
            applied: None,
            sequence: 0,
            last: Instant::now() - Duration::from_secs(1),
            last_bake_ms: 0.0,
            origin: [0; 2],
            values: [0; SIDE * SIDE],
            valid: false,
            settled: false,
        }
    }
    /// Offscreen diagnostics may wait for current data; the interactive loop never does.
    pub fn expedite_diagnostic(&mut self) {
        self.last = Instant::now() - Duration::from_secs(1);
    }
    pub fn reset(&mut self) {
        self.pending = None;
        self.applied = None;
        self.valid = false;
        self.settled = false;
    }
    pub fn prepare(&mut self, sim: &Simulation, editing: bool) -> bool {
        let origin = sim
            .camera
            .map(|v| (v.floor() as i32).div_euclid(64) * 64 - 192);
        let mut revisions: Vec<_> = sim
            .world
            .chunks
            .iter()
            .filter(|&(&(x, y), _)| {
                x * 128 < origin[0] + 768
                    && x * 128 + 128 > origin[0]
                    && y * 128 < origin[1] + 768
                    && y * 128 + 128 > origin[1] - 512
            })
            .map(|(&k, c)| (k, c.collision_revision))
            .collect();
        revisions.sort_unstable_by_key(|v| v.0);
        let regions = &sim.map_metadata.environment;
        let key = (
            origin,
            sim.world.terrain.seed,
            sim.world.terrain.generation_version(),
            regions.revision,
            regions.feather,
            revisions,
        );
        let mut changed = false;
        while let Ok(done) = self.result.try_recv() {
            if self.pending.as_ref().is_some_and(|(id, _)| *id == done.id) {
                let (_, sent) = self.pending.take().unwrap();
                let same_document =
                    sent.1 == key.1 && sent.2 == key.2 && sent.3 == key.3 && sent.4 == key.4;
                let covers_view = (0..2).all(|a| {
                    sim.camera[a] >= done.origin[a] as f32
                        && sim.camera[a] + [400.0, 300.0][a] <= done.origin[a] as f32 + 640.0
                });
                if sent == key || !editing && same_document && covers_view {
                    self.last_bake_ms = done.elapsed_ms;
                    self.values = done.values;
                    self.origin = done.origin;
                    self.valid = true;
                    self.applied = Some(sent);
                    changed = true;
                }
            }
        }
        self.settled = self.applied.as_ref() == Some(&key);
        if !self.settled
            && self.pending.is_none()
            && (editing || !self.valid || self.last.elapsed() >= Duration::from_millis(250))
        {
            let chunks = sim
                .world
                .chunks
                .iter()
                .filter(|&(&(x, y), _)| {
                    x * 128 < origin[0] + 768
                        && x * 128 + 128 > origin[0]
                        && y * 128 < origin[1] + 768
                        && y * 128 + 128 > origin[1] - 512
                })
                .filter_map(|(&k, _)| sim.world.chunks.shared(&k).map(|c| (k, c)))
                .collect();
            let mut manual = vec![Region::Auto; N * N];
            for y in 0..N {
                let gy = origin[1].div_euclid(16) + y as i32;
                if !(0..strata_native::environment_regions::ROWS as i32).contains(&gy) {
                    continue;
                }
                let x0 = origin[0].div_euclid(16).max(0) as u32;
                let x1 = (origin[0].div_euclid(16) + N as i32).clamp(0, COLUMNS as i32) as u32;
                for (&k, &v) in regions
                    .cells
                    .range((gy as u32 * COLUMNS + x0)..(gy as u32 * COLUMNS + x1))
                {
                    let x = k % COLUMNS;
                    let local = x as i32 - origin[0].div_euclid(16);
                    if (0..N as i32).contains(&local) {
                        manual[y * N + local as usize] = v;
                    }
                }
            }
            self.sequence = self.sequence.wrapping_add(1);
            let id = self.sequence;
            let job = Job {
                id,
                origin,
                terrain: sim.world.terrain.clone(),
                chunks,
                manual,
                feather: regions.feather,
            };
            if self.request.as_ref().unwrap().try_send(job).is_ok() {
                self.pending = Some((id, key));
                self.last = Instant::now();
            }
        }
        changed
    }
    pub fn sample(&self, p: [f32; 2]) -> Option<f32> {
        if !self.valid {
            return None;
        }
        let q = std::array::from_fn::<_, 2, _>(|i| (p[i] - self.origin[i] as f32) / 16.0 - 0.5);
        if q.iter().any(|v| *v < 0.0 || *v >= 39.0) {
            return None;
        }
        let ix = q[0].floor() as usize;
        let iy = q[1].floor() as usize;
        let t = q.map(|v| {
            let f = v.fract();
            f * f * (3.0 - 2.0 * f)
        });
        let a = self.values[iy * SIDE + ix] as f32 * (1.0 - t[0])
            + self.values[iy * SIDE + ix + 1] as f32 * t[0];
        let b = self.values[(iy + 1) * SIDE + ix] as f32 * (1.0 - t[0])
            + self.values[(iy + 1) * SIDE + ix + 1] as f32 * t[0];
        Some((a * (1.0 - t[1]) + b * t[1]) / 255.0)
    }
    pub fn packed(&self) -> [u32; 512] {
        std::array::from_fn(|i| {
            let base = i * 4;
            if base >= self.values.len() {
                return 0;
            }
            u32::from_le_bytes(self.values[base..base + 4].try_into().unwrap())
        })
    }
}
impl Drop for EnvironmentView {
    fn drop(&mut self) {
        self.request.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
