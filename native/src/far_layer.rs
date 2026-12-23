//! Bounded asynchronous far-plane tile streaming, independent of physics.
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
};
use strata_native::{
    far_plan::{Baker, PARALLAX},
    simulation::Simulation,
};
struct Tile {
    key: [i32; 2],
    pixels: Vec<u32>,
}
struct Worker {
    request: Sender<Vec<[i32; 2]>>,
    result: Receiver<Tile>,
}
pub struct FarLayer {
    pub atlas: wgpu::Texture,
    pub tags: [[i32; 4]; 64],
    worker: Option<Worker>,
    revision: u64,
    window: Option<[i32; 2]>,
    wanted: HashSet<[i32; 2]>,
}
impl FarLayer {
    pub fn new(device: &wgpu::Device) -> Self {
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("far scenery object atlas"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            atlas,
            tags: [[0; 4]; 64],
            worker: None,
            revision: 0,
            window: None,
            wanted: HashSet::new(),
        }
    }
    pub fn reset(&mut self) {
        self.worker = None;
        self.window = None;
        self.tags = [[0; 4]; 64];
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, sim: &mut Simulation) {
        sim.map_metadata.far_plan.ensure(sim.world.terrain);
        let plan = &sim.map_metadata.far_plan;
        if self.worker.is_none() || self.revision != plan.revision {
            self.reset();
            self.revision = plan.revision;
            let plan = plan.clone();
            let (request, rx) = mpsc::channel::<Vec<[i32; 2]>>();
            let (tx, result) = mpsc::sync_channel(64);
            std::thread::Builder::new()
                .name("far scenery baker".into())
                .spawn(move || {
                    let mut baker = Baker::default();
                    let mut tiles = HashMap::new();
                    let mut keys = Vec::new();
                    loop {
                        if keys.is_empty() {
                            match rx.recv() {
                                Ok(k) => keys = k,
                                Err(_) => break,
                            }
                        }
                        while let Ok(latest) = rx.try_recv() {
                            keys = latest;
                        }
                        let Some(key) = keys.pop() else {
                            continue;
                        };
                        let pixels = tiles
                            .entry(key)
                            .or_insert_with(|| baker.tile(&plan, key))
                            .clone();
                        if tx.send(Tile { key, pixels }).is_err() {
                            break;
                        }
                        if tiles.len() > 128 {
                            tiles.clear();
                        }
                    }
                })
                .expect("far scenery worker");
            self.worker = Some(Worker { request, result });
        }
        let center = sim.camera.map(|v| (v * PARALLAX).floor() as i32 / 128);
        if self.window != Some(center) {
            self.window = Some(center);
            let mut keys = Vec::new();
            self.wanted.clear();
            for y in center[1] - 2..=center[1] + 4 {
                for x in center[0] - 2..=center[0] + 5 {
                    if x < 0 || y < 0 {
                        continue;
                    }
                    let k = [x, y];
                    self.wanted.insert(k);
                    let slot = (y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize;
                    if self.tags[slot] != [x, y, 1, 0] {
                        keys.push(k);
                    }
                }
            }
            // pop() processes the currently visible tiles before the prefetch margin.
            keys.sort_by_key(|k| -((k[0] - center[0] - 1).pow(2) + (k[1] - center[1] - 1).pow(2)));
            let _ = self.worker.as_ref().unwrap().request.send(keys);
        }
        for _ in 0..4 {
            let Ok(tile) = self.worker.as_ref().unwrap().result.try_recv() else {
                break;
            };
            if !self.wanted.contains(&tile.key) {
                continue;
            }
            let [x, y] = tile.key;
            let slot = (y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: x.rem_euclid(8) as u32 * 128,
                        y: y.rem_euclid(8) as u32 * 128,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&tile.pixels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(512),
                    rows_per_image: Some(128),
                },
                wgpu::Extent3d {
                    width: 128,
                    height: 128,
                    depth_or_array_layers: 1,
                },
            );
            self.tags[slot] = [x, y, 1, 0];
        }
    }
}
