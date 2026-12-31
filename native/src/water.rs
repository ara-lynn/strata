//! GPU-authoritative liquid, exact integer volume and asynchronous chunk checkpoints.
use anyhow::{Context, Result};
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU64,
    sync::mpsc,
    time::Duration,
};
use strata_native::{
    physics::{BodyInstance, FluidSample, MAX_BODIES},
    terrain::AREA,
    world::{Key, World},
};
#[derive(Debug)]
pub(crate) struct CheckpointReadError(pub String);
impl std::fmt::Display for CheckpointReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for CheckpointReadError {}
pub const UNIT: u32 = 4096;
pub const SPLASH_BASE: usize = MAX_BODIES * 2 + 1;
pub const SPLASH_COUNT: usize = (MAX_BODIES + 1) * 24;
const SLOTS: usize = 64;
const THERMAL_CAP: usize = 4096;
const THERMAL_BYTES: u64 = (1 + THERMAL_CAP as u64 * 4) * 4;
const HEAT_BASE: usize = 64 + strata_native::water_tiles::GPU_WORDS / 4;
const HEAT_WORDS: usize = 256 + 768 + 2048;
const ACK_BASE: usize = HEAT_BASE + HEAT_WORDS;
const ACK_CAP: usize = THERMAL_CAP * 2;
const SURFACE_COLUMNS: u32 = 512;
const TILE_BYTES: u64 = AREA as u64 * 4;
const PHASES: usize = 10;
const SCHEDULE: [[u32; 3]; PHASES] = [
    [0, 1, 0],
    [0, 1, 1],
    [1, 1, 0],
    [1, 1, 1],
    [1, 4, 0],
    [1, 4, 1],
    [1, 16, 0],
    [1, 16, 1],
    [1, 32, 0],
    [1, 32, 1],
];
type Snapshot = (Key, std::result::Result<Vec<u32>, String>);
type ThermalResult = (u64, std::result::Result<Vec<[u32; 4]>, String>);
type HydroResult = (u64, std::result::Result<Vec<FluidSample>, String>);
pub struct WaterForcing {
    pub player: Option<[f32; 4]>,
    pub flow_origin: [i32; 2],
    pub flow_drag: f32,
    /// None disables basis sampling; Some(0) still responds to ordinary acceleration.
    pub radial: Option<f32>,
}
pub struct GpuWater {
    materials: crate::material_gpu::GpuCatalog,
    thermal_pipeline: wgpu::ComputePipeline,
    thermal_curve: [f32; 4],
    thermal_contact_pipeline: wgpu::ComputePipeline,
    thermal_refs: Vec<u32>,
    thermal_acks: Vec<[i32; 3]>,
    thermal_ack_upload: Vec<[i32; 4]>,
    thermal_ack_pipeline: wgpu::ComputePipeline,
    thermal_active: bool,
    variants_active: bool,
    emissive_slots: u64,
    thermal_slots: u64,
    thermal_sources: Vec<[f32; 8]>,
    thermal_bins: Vec<Vec<u32>>,
    thermal_upload: Vec<[u32; 4]>,
    thermal_tx: mpsc::Sender<ThermalResult>,
    thermal_rx: mpsc::Receiver<ThermalResult>,
    thermal_pending: usize,
    thermal_ticks: std::collections::BTreeSet<u64>,
    thermal_reads: std::collections::BTreeMap<u64, wgpu::Buffer>,
    thermal_failed: std::collections::BTreeSet<u64>,
    thermal_ready: bool,
    snapshot_slots: [u64; 3],
    snapshot_rect: Option<[i32; 4]>,
    pub(crate) reference_full_snapshots: bool,
    pub(crate) reference_wave_reads: bool,
    pub(crate) snapshot_bytes_copied: u64,
    surface_cache_pipeline: wgpu::ComputePipeline,
    parallel_surface_cache_pipeline: wgpu::ComputePipeline,
    pub(crate) reference_serial_surface_search: bool,
    surface_cache_active: bool,
    pub(crate) reference_column_water_steps: bool,
    activity: strata_native::engine::gpu_activity::GpuActivity,
    pub(crate) reference_region_water_steps: bool,
    contact_water_possible: bool,
    // A dry checkpoint may still contain momentum that the normal stamp must decay.
    restored_momentum_possible: bool,
    pub(crate) reference_empty_water_steps: bool,
    pub(crate) empty_steps_skipped: u64,
    flow_pipeline: wgpu::ComputePipeline,
    flow_enabled: bool,
    pub(crate) flow_steps: u64,
    pub reference_fixed_buoyancy: bool,
    pub(crate) reference_full_stamp: bool,
    pub(crate) reference_full_exchange: bool,
    tiles: strata_native::water_tiles::WaterTiles,
    pub buffer: wgpu::Buffer,
    pub tags: wgpu::Buffer,
    pub dynamic_mask: wgpu::Buffer,
    support: wgpu::Buffer,
    params: wgpu::Buffer,
    pours: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    pour_pipeline: wgpu::ComputePipeline,
    level_pipeline: wgpu::ComputePipeline,
    stamp_pipeline: wgpu::ComputePipeline,
    hydro_pipeline: wgpu::ComputePipeline,
    serial_hydro_pipeline: wgpu::ComputePipeline,
    impact_pipeline: wgpu::ComputePipeline,
    splash_pipeline: wgpu::ComputePipeline,
    wave_pipeline: wgpu::ComputePipeline,
    pub(crate) hydro: wgpu::Buffer,
    hydro_tx: mpsc::Sender<HydroResult>,
    hydro_rx: mpsc::Receiver<HydroResult>,
    hydro_inflight: usize,
    hydro_pending: std::collections::BTreeSet<u64>,
    hydro_ready: bool,
    pub(crate) feedback_requests: u64,
    #[cfg(debug_assertions)]
    pub(crate) fail_next_checkpoint: bool,
    body_info: Vec<BodyInstance>,
    bind: Vec<wgpu::BindGroup>,
    slots: HashMap<usize, Key>,
    pending: HashSet<Key>,
    readbacks: HashMap<Key, wgpu::Buffer>,
    failed: HashSet<Key>,
    tx: mpsc::Sender<Snapshot>,
    rx: mpsc::Receiver<Snapshot>,
    tag_data: [[i32; 4]; SLOTS],
    tags_dirty: bool,
    last_tick: u64,
    desired_tick: u64,
    rect: [i32; 4],
    queued_pours: Vec<[i32; 4]>,
    editor_overrides: HashMap<Key, HashMap<usize, (f32, [u32; 2])>>,
    pour_count: u32,
    previous_player_velocity: Option<f32>,
    last_hydro_tick: u64,
}
impl GpuWater {
    /// A rare ownership checkpoint for a connected solid handoff. Keep tags and
    /// residency intact so waiting for the asynchronous copy never blanks the scene.
    pub fn snapshot_resident(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, keys: &[Key]) {
        for &key in keys {
            let slot = Self::slot(key);
            if self.slots.get(&slot) == Some(&key) && !self.readbacks.contains_key(&key) {
                self.capture(device, queue, slot, key);
            }
        }
    }
    pub fn commit_resident(&mut self, queue: &wgpu::Queue, world: &mut World, keys: &[Key]) {
        for &key in keys {
            let slot = Self::slot(key);
            if self.slots.get(&slot) != Some(&key) {
                continue;
            }
            let Some(c) = world.chunks.get_mut(&key) else {
                continue;
            };
            if c.water_on_gpu {
                continue;
            }
            let units: Vec<u32> = c
                .water
                .iter()
                .map(|v| (v.clamp(0.0, 8.0) * UNIT as f32).round() as u32)
                .collect();
            queue.write_buffer(
                &self.buffer,
                slot as u64 * TILE_BYTES,
                bytemuck::cast_slice(&units),
            );
            self.contact_water_possible |= units.iter().any(|&v| v > 0);
            if let Some(thermal) = world.water_thermal.remove(&key) {
                self.emissive_slots &= !(1u64 << slot);
                if Self::emissive_state(&thermal) {
                    self.emissive_slots |= 1u64 << slot;
                }
                self.variants_active |= thermal[AREA..].iter().any(|v| v >> 24 != 0);
                self.thermal_active |= thermal[..AREA].iter().any(|v| *v != 0)
                    || thermal[AREA..].iter().any(|v| v & 0xffffff != 0);
                self.thermal_slots |= 1u64 << slot;
                for field in 0..2 {
                    queue.write_buffer(
                        &self.buffer,
                        ((5 + field) * SLOTS + slot) as u64 * TILE_BYTES,
                        bytemuck::cast_slice(&thermal[field * AREA..(field + 1) * AREA]),
                    );
                }
            } else if self.thermal_slots & (1u64 << slot) != 0 {
                let clear = vec![0; AREA];
                for field in 5..=6 {
                    queue.write_buffer(
                        &self.buffer,
                        (field * SLOTS + slot) as u64 * TILE_BYTES,
                        bytemuck::cast_slice(&clear),
                    );
                }
            }
            world.water_momentum.remove(&key);
            c.water_on_gpu = true;
        }
    }
    pub fn acknowledge_thermal(&mut self, queue: &wgpu::Queue, world: &World) {
        if self.thermal_acks.is_empty() {
            return;
        }
        let solid = strata_native::game_data::initial().world.thermal.solid;
        for [x, y, material] in self.thermal_acks.drain(..) {
            let (key, _) = World::location(x, y);
            let slot = Self::slot(key);
            if self.slots.get(&slot) != Some(&key) {
                continue;
            }
            let keep = world.get(x, y) == Some(material as u8);
            let state = if keep && material == i32::from(solid) {
                UNIT
            } else {
                0
            };
            self.thermal_ack_upload.push([
                x,
                y,
                state as i32,
                i32::from(!keep && material == i32::from(solid)),
            ]);
        }
        assert!(
            self.thermal_ack_upload.len() <= ACK_CAP,
            "thermal acknowledgement budget"
        );
        if !self.thermal_ack_upload.is_empty() {
            queue.write_buffer(
                &self.pours,
                (ACK_BASE * 16) as u64,
                bytemuck::cast_slice(&self.thermal_ack_upload),
            );
        }
    }
    pub fn emissive_active(&self) -> bool {
        self.emissive_slots != 0
            || self.contact_water_possible
                && strata_native::catalog::get().definition(255).glow.intensity > 0.0
    }
    fn emissive_state(state: &[u32]) -> bool {
        state[AREA..].iter().any(|v| {
            let id = (v >> 24) as u8;
            id != 0
                && strata_native::catalog::get().contains(id)
                && strata_native::catalog::get().definition(id).glow.intensity > 0.0
        })
    }
    pub fn thermal_active(&self) -> bool {
        self.thermal_active
    }
    pub fn set_thermal_sources(&mut self, sources: &[[f32; 8]]) {
        self.thermal_sources.clear();
        self.thermal_sources
            .extend_from_slice(&sources[..sources.len().min(128)]);
        self.thermal_active |= !sources.is_empty();
    }
    fn upload_thermal(&mut self, queue: &wgpu::Queue) {
        if self.thermal_sources.is_empty() {
            return;
        }
        self.thermal_bins.resize_with(768, Vec::new);
        for bin in &mut self.thermal_bins {
            bin.clear();
        }
        self.thermal_upload.clear();
        self.thermal_upload.resize(1024, [0; 4]);
        for (i, s) in self.thermal_sources.iter().enumerate() {
            self.thermal_upload[i * 2] = [
                s[0].to_bits(),
                s[1].to_bits(),
                s[2].to_bits(),
                s[3].to_bits(),
            ];
            self.thermal_upload[i * 2 + 1] = [
                s[4].to_bits(),
                s[5].to_bits(),
                s[6].to_bits(),
                s[7].to_bits(),
            ];
            let radius = s[2].max(s[5]);
            let a = [
                ((s[0] - radius - self.rect[0] as f32) / 16.0).floor() as i32,
                ((s[1] - radius - self.rect[1] as f32) / 16.0).floor() as i32,
            ];
            let b = [
                ((s[0] + radius - self.rect[0] as f32) / 16.0).floor() as i32,
                ((s[1] + radius - self.rect[1] as f32) / 16.0).floor() as i32,
            ];
            for y in a[1].max(0)..=b[1].min(23) {
                for x in a[0].max(0)..=b[0].min(31) {
                    self.thermal_bins[(y * 32 + x) as usize].push(i as u32);
                }
            }
        }
        self.thermal_refs.clear();
        let refs = &mut self.thermal_refs;
        for (i, bin) in self.thermal_bins.iter().enumerate() {
            self.thermal_upload[256 + i] = [refs.len() as u32, bin.len() as u32, 0, 0];
            refs.extend_from_slice(bin);
        }
        for group in refs.chunks(4) {
            let mut packed = [0; 4];
            packed[..group.len()].copy_from_slice(group);
            self.thermal_upload.push(packed);
        }
        assert!(
            self.thermal_upload.len() <= HEAT_WORDS,
            "thermal source tile budget"
        );
        queue.write_buffer(
            &self.pours,
            (HEAT_BASE * 16) as u64,
            bytemuck::cast_slice(&self.thermal_upload),
        );
    }
    fn request_thermal_feedback(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.thermal_ready {
            return;
        }
        self.thermal_ready = false;
        self.thermal_pending += 1;
        let tick = self.desired_tick;
        self.thermal_ticks.insert(tick);
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material phase events"),
            size: THERMAL_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(
            &self.dynamic_mask,
            TILE_BYTES * SLOTS as u64,
            &read,
            0,
            THERMAL_BYTES,
        );
        queue.submit([encoder.finish()]);
        self.thermal_reads.insert(tick, read.clone());
        self.map_thermal(tick, read);
    }
    fn map_thermal(&self, tick: u64, read: wgpu::Buffer) {
        let copy = read.clone();
        let tx = self.thermal_tx.clone();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let result = r.map_err(|e| e.to_string()).and_then(|()| {
                let data = copy
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|e| e.to_string())?;
                let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
                let out = data[4..]
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .take(count.min(THERMAL_CAP))
                    .map(|b| {
                        std::array::from_fn(|i| {
                            u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
                        })
                    })
                    .collect();
                drop(data);
                copy.unmap();
                Ok(out)
            });
            if result.is_err() {
                copy.unmap();
            }
            let _ = tx.send((tick, result));
        });
    }
    /// Diagnostic dispatch only; does not change clocks or submit commands itself.
    pub(crate) fn diagnostic_wave_step(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("wave search diagnostic batch"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.wave_pipeline);
        pass.set_bind_group(0, &self.bind[0], &[]);
        pass.set_bind_group(1, &self.materials.bind, &[]);
        pass.dispatch_workgroups(
            ((self.rect[2] - self.rect[0]) as u32).div_ceil(8),
            ((self.rect[3] - self.rect[1]) as u32).div_ceil(8),
            1,
        );
    }
    pub(crate) fn diagnostic_activity(&self) -> (&wgpu::Buffer, u64) {
        (&self.support, TILE_BYTES * SLOTS as u64 * 5)
    }
    pub fn possible_contact_water(&self) -> bool {
        self.contact_water_possible
    }

    pub fn new(
        device: &wgpu::Device,
        atlas: &wgpu::Texture,
        body_buffer: &wgpu::Buffer,
        body_pixels: &wgpu::Buffer,
        flows: &wgpu::Texture,
        fields: &wgpu::Texture,
    ) -> Self {
        let dynamic_mask = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rigid body water mask"),
            size: TILE_BYTES * SLOTS as u64 + THERMAL_BYTES,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hydro = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU buoyancy samples"),
            size: ((SPLASH_BASE + SPLASH_COUNT * 2) * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU authoritative water"),
            size: TILE_BYTES * SLOTS as u64 * 7 + SURFACE_COLUMNS as u64 * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tags = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water chunk coordinates"),
            size: (SLOTS * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let support = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("immutable water support snapshot"),
            size: TILE_BYTES * SLOTS as u64 * 5 + 16,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water phases"),
            size: (PHASES * 256) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pours = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water brush and body tile lists"),
            size: ((ACK_BASE + ACK_CAP) * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("liquid compute layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                storage(0, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(128),
                    },
                    count: None,
                },
                storage(3, true),
                storage(4, true),
                storage(5, true),
                storage(6, false),
                storage(7, true),
                storage(8, false),
                storage(9, true),
            ],
        });
        let materials = crate::material_gpu::GpuCatalog::new(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&materials.layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("conservative water compute"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
                    strata_native::catalog::get().shader_constants(),
                    include_str!("body-common.wgsl"),
                    include_str!("engine/field-response.wgsl"),
                    include_str!("engine/flow-response.wgsl"),
                    include_str!("engine/first_match.wgsl"),
                    include_str!("engine/surface-wave.wgsl"),
                    include_str!("engine/thermal-phase.wgsl"),
                    include_str!("water.wgsl")
                )
                .into(),
            ),
        });
        let make = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipeline = make("exchange");
        let flow_pipeline = make("flow_drive");
        let pour_pipeline = make("pour");
        let level_pipeline = make("connected_surface");
        let surface_cache_pipeline = make("cache_surfaces");
        let parallel_surface_cache_pipeline = make("cache_surfaces_parallel");
        let stamp_pipeline = make("stamp");
        let hydro_pipeline = make("buoyancy");
        let serial_hydro_pipeline = make("buoyancy_serial");
        let impact_pipeline = make("impact_sources");
        let thermal_pipeline = make("thermal_step");
        let thermal_ack_pipeline = make("thermal_ack");
        let thermal_contact_pipeline = make("thermal_contact");
        let (thermal_tx, thermal_rx) = mpsc::channel();
        let splash_pipeline = make("splash_step");
        let wave_pipeline = make("surface_waves");
        let view = atlas.create_view(&Default::default());
        let flow_view = flows.create_view(&Default::default());
        let field_view = fields.create_view(&Default::default());
        let bind = (0..PHASES)
            .map(|phase| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("liquid phase"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(&field_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(&flow_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: body_pixels.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &params,
                                offset: (phase * 256) as u64,
                                size: NonZeroU64::new(128),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: tags.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: support.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: pours.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: dynamic_mask.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: body_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: hydro.as_entire_binding(),
                        },
                    ],
                })
            })
            .collect();
        let activity =
            strata_native::engine::gpu_activity::GpuActivity::new(device, &buffer, &tags, &support);
        let (tx, rx) = mpsc::channel();
        let (hydro_tx, hydro_rx) = mpsc::channel();
        Self {
            materials,
            thermal_pipeline,
            thermal_contact_pipeline,
            thermal_refs: Vec::new(),
            thermal_acks: Vec::new(),
            thermal_ack_upload: Vec::new(),
            thermal_ack_pipeline,
            thermal_curve: strata_native::thermal::curve().expect("validated thermal phases"),
            thermal_active: false,
            variants_active: false,
            emissive_slots: 0,
            thermal_slots: 0,
            thermal_sources: Vec::new(),
            thermal_bins: Vec::new(),
            thermal_upload: Vec::new(),
            thermal_tx,
            thermal_rx,
            thermal_pending: 0,
            thermal_ticks: Default::default(),
            thermal_reads: Default::default(),
            thermal_failed: Default::default(),
            thermal_ready: false,
            snapshot_slots: [0; 3],
            snapshot_rect: None,
            reference_full_snapshots: false,
            reference_wave_reads: false,
            snapshot_bytes_copied: 0,
            surface_cache_pipeline,
            parallel_surface_cache_pipeline,
            reference_serial_surface_search: false,
            surface_cache_active: false,
            reference_column_water_steps: false,
            activity,
            reference_region_water_steps: false,
            contact_water_possible: false,
            restored_momentum_possible: false,
            reference_empty_water_steps: false,
            empty_steps_skipped: 0,
            flow_pipeline,
            flow_enabled: false,
            flow_steps: 0,
            reference_full_stamp: false,
            reference_full_exchange: false,
            tiles: Default::default(),
            reference_fixed_buoyancy: false,
            buffer,
            tags,
            dynamic_mask,
            hydro,
            stamp_pipeline,
            hydro_pipeline,
            serial_hydro_pipeline,
            impact_pipeline,
            splash_pipeline,
            wave_pipeline,
            hydro_tx,
            hydro_rx,
            hydro_inflight: 0,
            hydro_pending: Default::default(),
            hydro_ready: false,
            feedback_requests: 0,
            #[cfg(debug_assertions)]
            fail_next_checkpoint: false,
            body_info: Vec::new(),
            support,
            params,
            pours,
            pipeline,
            pour_pipeline,
            level_pipeline,
            bind,
            slots: HashMap::new(),
            pending: HashSet::new(),
            readbacks: HashMap::new(),
            failed: HashSet::new(),
            tx,
            rx,
            tag_data: [[0; 4]; SLOTS],
            tags_dirty: true,
            last_tick: 0,
            desired_tick: 0,
            rect: [0; 4],
            queued_pours: Vec::new(),
            editor_overrides: HashMap::new(),
            pour_count: 0,
            previous_player_velocity: None,
            last_hydro_tick: 0,
        }
    }
    fn slot(key: Key) -> usize {
        (key.1.rem_euclid(8) * 8 + key.0.rem_euclid(8)) as usize
    }
    pub fn collect(&mut self, device: &wgpu::Device, world: &mut World) -> Result<()> {
        device.poll(wgpu::PollType::Poll)?;
        let mut error = None;
        while let Ok((tick, result)) = self.thermal_rx.try_recv() {
            let changes = match result {
                Ok(v) => v,
                Err(message) => {
                    self.thermal_failed.insert(tick);
                    error = Some(anyhow::Error::new(CheckpointReadError(message)));
                    continue;
                }
            };
            self.thermal_pending -= 1;
            self.thermal_ticks.remove(&tick);
            self.thermal_reads.remove(&tick);
            self.thermal_failed.remove(&tick);
            for [x, y, material, previous] in changes {
                let (x, y) = (x as i32, y as i32);
                self.thermal_acks.push([x, y, material as i32]);
                if material == 0 {
                    self.contact_water_possible = true;
                }
                if world.get(x, y) == Some(previous as u8) {
                    world.set(x, y, material as u8);
                    let (key, i) = World::location(x, y);
                    if let Some(c) = world.chunks.get_mut(&key) {
                        // Frozen water remains a connected floating sheet until broken.
                        c.anchors[i] = if material != 0 { material as u8 } else { 0 };
                    }
                }
            }
        }
        while let Ok((key, result)) = self.rx.try_recv() {
            self.pending.remove(&key);
            let units = match result {
                Ok(units) => units,
                Err(message) => {
                    self.failed.insert(key);
                    error = Some(anyhow::Error::new(CheckpointReadError(message)));
                    continue;
                }
            };
            let c = world
                .chunks
                .get_mut(&key)
                .context("GPU water chunk was evicted before its checkpoint")?;
            let (volumes, rest) = units.split_at(AREA);
            let (momentum, thermal) = rest.split_at(AREA * 2);
            if thermal.len() == AREA * 2 {
                let solid = strata_native::game_data::initial().world.thermal.solid;
                for (i, &state) in thermal[AREA..].iter().enumerate() {
                    if state & 65536 == 0 {
                        continue;
                    }
                    let next = if state & 65535 > 0 { solid } else { 0 };
                    if c.cells[i] == next || c.cells[i] != 0 && c.cells[i] != solid {
                        continue;
                    }
                    c.cells[i] = next;
                    c.anchors[i] = next;
                    c.dirty = true;
                    c.modified = true;
                    let tile = (i / 128 / 32) * 4 + (i % 128 / 32);
                    c.collision_revision[tile] = c.collision_revision[tile].wrapping_add(1);
                }
            }

            if thermal.iter().any(|&v| v != 0) {
                world.water_thermal.insert(key, thermal.to_vec());
                c.modified = true;
            } else {
                world.water_thermal.remove(&key);
            }
            if momentum.iter().any(|&v| v != 0) {
                world.water_momentum.insert(key, momentum.to_vec());
                c.modified = true;
            } else {
                world.water_momentum.remove(&key);
            }
            for (value, &unit) in c.water.iter_mut().zip(volumes) {
                let next = unit as f32 / UNIT as f32;
                if *value != next {
                    *value = next;
                    c.modified = true;
                }
            }
            if let Some(edits) = self.editor_overrides.remove(&key) {
                for (i, (value, state)) in edits {
                    c.water[i] = value;
                    let thermal = world
                        .water_thermal
                        .entry(key)
                        .or_insert_with(|| vec![0; AREA * 2]);
                    thermal[i] = state[0];
                    thermal[AREA + i] = state[1];
                    c.modified = true;
                }
            }
            c.water_on_gpu = false;
            self.readbacks.remove(&key);
            self.failed.remove(&key);
        }
        if let Some(error) = error {
            Err(error)
        } else {
            Ok(())
        }
    }
    fn capture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize, key: Key) {
        let components: &[usize] = if self.thermal_slots & (1u64 << slot) != 0 {
            &[0, 1, 2, 5, 6]
        } else {
            &[0, 1, 2]
        };
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("asynchronous water checkpoint"),
            size: TILE_BYTES * components.len() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        for (component, &source) in components.iter().enumerate() {
            encoder.copy_buffer_to_buffer(
                &self.buffer,
                (source * SLOTS + slot) as u64 * TILE_BYTES,
                &read,
                component as u64 * TILE_BYTES,
                TILE_BYTES,
            );
        }
        queue.submit([encoder.finish()]);
        self.readbacks.insert(key, read.clone());
        self.map_checkpoint(key, read);
    }
    fn map_checkpoint(&mut self, key: Key, read: wgpu::Buffer) {
        self.pending.insert(key);
        let tx = self.tx.clone();
        let copy = read.clone();
        #[cfg(debug_assertions)]
        let fail = std::mem::take(&mut self.fail_next_checkpoint);
        read.slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let result = result.map_err(|e| e.to_string()).and_then(|()| {
                    let mapped = copy
                        .slice(..)
                        .get_mapped_range()
                        .map_err(|e| e.to_string())?;
                    let units = mapped
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| u32::from_le_bytes(*b))
                        .collect();
                    drop(mapped);
                    copy.unmap();
                    Ok(units)
                });
                #[cfg(debug_assertions)]
                let result = if fail {
                    copy.unmap();
                    Err("injected checkpoint readback error".to_string())
                } else {
                    result
                };
                let _ = tx.send((key, result));
            });
    }
    pub fn sync_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        key: Key,
    ) {
        let slot = Self::slot(key);
        if self.slots.get(&slot) == Some(&key) {
            return;
        }
        if let Some(old) = self.slots.remove(&slot) {
            self.capture(device, queue, slot, old);
            self.tag_data[slot] = [0; 4];
            self.tags_dirty = true;
        }
        // A rapid camera reversal can revisit a slot before its callback. Do not
        // upload an old CPU checkpoint over the newer GPU state in that case.
        if self.readbacks.contains_key(&key) {
            return;
        }
        let Some(c) = world.chunks.get_mut(&key) else {
            return;
        };
        let units: Vec<u32> = c
            .water
            .iter()
            .map(|v| (v.clamp(0.0, 8.0) * UNIT as f32).round() as u32)
            .collect();
        self.contact_water_possible |= units.iter().any(|&v| v > 0);
        queue.write_buffer(
            &self.buffer,
            slot as u64 * TILE_BYTES,
            bytemuck::cast_slice(&units),
        );
        let momentum = world
            .water_momentum
            .remove(&key)
            .unwrap_or_else(|| vec![0; AREA * 2]);
        self.restored_momentum_possible |= momentum.iter().any(|&v| v != 0);
        for component in 1..=2 {
            queue.write_buffer(
                &self.buffer,
                (component * SLOTS + slot) as u64 * TILE_BYTES,
                bytemuck::cast_slice(&momentum[(component - 1) * AREA..component * AREA]),
            );
        }
        let clear = vec![0u32; AREA];
        for component in 3..=4 {
            queue.write_buffer(
                &self.buffer,
                (component * SLOTS + slot) as u64 * TILE_BYTES,
                bytemuck::cast_slice(&clear),
            );
        }
        self.emissive_slots &= !(1u64 << slot);
        let clear_thermal = self.thermal_slots & (1u64 << slot) != 0;
        self.thermal_slots &= !(1u64 << slot);
        if let Some(thermal) = world.water_thermal.remove(&key) {
            self.emissive_slots &= !(1u64 << slot);
            if Self::emissive_state(&thermal) {
                self.emissive_slots |= 1u64 << slot;
            }
            self.variants_active |= thermal[AREA..].iter().any(|v| v >> 24 != 0);
            self.thermal_active |= thermal[..AREA].iter().any(|v| *v != 0)
                || thermal[AREA..].iter().any(|v| v & 0xffffff != 0);
            self.thermal_slots |= 1u64 << slot;
            for component in 0..2 {
                queue.write_buffer(
                    &self.buffer,
                    ((5 + component) * SLOTS + slot) as u64 * TILE_BYTES,
                    bytemuck::cast_slice(&thermal[component * AREA..(component + 1) * AREA]),
                );
            }
        } else if clear_thermal {
            for component in 5..=6 {
                queue.write_buffer(
                    &self.buffer,
                    (component * SLOTS + slot) as u64 * TILE_BYTES,
                    bytemuck::cast_slice(&clear),
                );
            }
        }
        c.water_on_gpu = true;
        self.slots.insert(slot, key);
        self.tag_data[slot] = [key.0, key.1, 1, 0];
        self.tags_dirty = true;
    }
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        camera: [f32; 2],
        tick: u64,
        pours: &mut Vec<[i32; 4]>,
        bodies: &[BodyInstance],
        forcing: WaterForcing,
    ) {
        self.materials.refresh(queue);
        let player = forcing.player;
        self.flow_enabled = forcing.flow_drag > 0.0 || forcing.radial.is_some();
        if self.tags_dirty {
            self.snapshot_rect = None;
            queue.write_buffer(&self.tags, 0, bytemuck::cast_slice(&self.tag_data));
            self.tags_dirty = false;
        }
        let rising_start = player.is_some_and(|p| p[3] < -35.0)
            && self.previous_player_velocity.is_none_or(|v| v >= -35.0);
        if tick > self.last_tick {
            self.previous_player_velocity = player.map(|p| p[3]);
        }
        self.desired_tick = tick;
        self.body_info.clear();
        self.body_info.extend_from_slice(bodies);
        self.rect = [
            (camera[0] as i32 - 16).div_euclid(32) * 32,
            (camera[1] as i32 - 16).div_euclid(32) * 32,
            (camera[0] as i32 + 432).div_euclid(32) * 32,
            (camera[1] as i32 + 332).div_euclid(32) * 32,
        ];
        if !self.reference_full_stamp && !bodies.is_empty() {
            self.tiles.update(bodies, [self.rect[0], self.rect[1]]);
            queue.write_buffer(
                &self.pours,
                64 * 16,
                bytemuck::cast_slice(&self.tiles.words),
            );
        }
        self.contact_water_possible |= pours.iter().any(|p| p[3] > 0);
        self.queued_pours.append(pours);
        self.queued_pours.truncate(64);
        self.pour_count = self.queued_pours.len() as u32;
        if self.pour_count != 0 {
            queue.write_buffer(&self.pours, 0, bytemuck::cast_slice(&self.queued_pours));
        }
        self.surface_cache_active = !self.reference_column_water_steps
            && (self.rect[2] - self.rect[0]) as u32 <= SURFACE_COLUMNS;
        if self.thermal_active {
            for (&slot, &key) in &self.slots {
                if key.0 * 128 < self.rect[2]
                    && (key.0 + 1) * 128 > self.rect[0]
                    && key.1 * 128 < self.rect[3]
                    && (key.1 + 1) * 128 > self.rect[1]
                {
                    self.thermal_slots |= 1u64 << slot;
                }
            }
        }
        self.upload_thermal(queue);
        let settings = &strata_native::game_data::initial().world.thermal;
        let curve = self.thermal_curve;
        let mut data = [0u8; PHASES * 256];
        for i in 0..PHASES {
            data[i * 256 + 112..i * 256 + 128].copy_from_slice(bytemuck::cast_slice(&[
                settings.reference_mass_per_cell,
                settings.conductivity,
                self.thermal_ack_upload.len() as f32,
                ACK_BASE as f32,
            ]));
            data[i * 256 + 80..i * 256 + 96].copy_from_slice(bytemuck::cast_slice(&[
                u32::from(settings.solid),
                u32::from(self.thermal_active),
                HEAT_BASE as u32,
                self.thermal_sources.len() as u32,
            ]));
            data[i * 256 + 96..i * 256 + 112].copy_from_slice(bytemuck::cast_slice(&curve));
        }
        for (i, phase) in SCHEDULE.into_iter().enumerate() {
            data[i * 256..i * 256 + 16].copy_from_slice(bytemuck::cast_slice(&self.rect));
            data[i * 256 + 16..i * 256 + 32].copy_from_slice(bytemuck::cast_slice(&[
                phase[0],
                phase[1],
                phase[2],
                self.pour_count,
            ]));
            data[i * 256 + 32..i * 256 + 48].copy_from_slice(bytemuck::cast_slice(&[
                bodies.len() as u32,
                self.desired_tick.saturating_sub(self.last_tick).min(8) as u32,
                u32::from(self.reference_fixed_buoyancy)
                    | (u32::from(self.reference_full_stamp) << 1)
                    | (u32::from(self.reference_full_exchange) << 2)
                    | (u32::from(forcing.radial.is_some()) << 3)
                    | (u32::from(!self.reference_region_water_steps) << 4)
                    | (u32::from(self.surface_cache_active) << 5)
                    | (u32::from(!self.reference_full_snapshots) << 6)
                    | (u32::from(self.reference_wave_reads) << 7)
                    | (u32::from(self.variants_active) << 8),
                u32::from(player.is_some()) | (u32::from(rising_start) << 1),
            ]));
        }
        for i in 0..PHASES {
            data[i * 256 + 48..i * 256 + 64]
                .copy_from_slice(bytemuck::cast_slice(&player.unwrap_or([0.0; 4])));
            data[i * 256 + 64..i * 256 + 80].copy_from_slice(bytemuck::cast_slice(&[
                forcing.flow_origin[0] as f32,
                forcing.flow_origin[1] as f32,
                forcing.flow_drag,
                forcing.radial.unwrap_or(0.0),
            ]));
        }
        queue.write_buffer(&self.params, 0, &data);
        if !self.reference_full_snapshots
            && self.snapshot_rect != Some(self.rect)
            && (self.contact_water_possible
                || self.restored_momentum_possible
                || self.reference_empty_water_steps)
        {
            let plan = |x: i32, y: i32| {
                let rect = [
                    self.rect[0].saturating_sub(x).max(0),
                    self.rect[1].saturating_sub(y).max(0),
                    self.rect[2]
                        .saturating_add(x)
                        .min(strata_native::terrain::WIDTH),
                    self.rect[3]
                        .saturating_add(y)
                        .min(strata_native::terrain::HEIGHT),
                ];
                strata_native::engine::snapshot_ranges::tagged_slots(
                    rect,
                    128,
                    self.slots.iter().map(|(&slot, &(x, y))| (slot, [x, y])),
                )
            };
            let near = plan(1, 1);
            let waves = plan(2, 12);
            // One entry snapshot freezes both velocities and waves. The larger
            // wave footprint is also conservative for velocity readers.
            self.snapshot_slots = [waves, near, waves];
            self.snapshot_rect = Some(self.rect);
        }
        if !self.reference_region_water_steps
            && (self.contact_water_possible
                || self.restored_momentum_possible
                || self.reference_empty_water_steps)
        {
            self.activity.prepare(
                queue,
                strata_native::engine::gpu_activity::Query {
                    rect: self.rect,
                    grid: [128, 8, (AREA * SLOTS) as u32, 5],
                    bounds: [
                        strata_native::terrain::WIDTH,
                        strata_native::terrain::HEIGHT,
                        (AREA * SLOTS * 5) as i32,
                        0,
                    ],
                },
            );
        }
    }
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if !self.thermal_ack_upload.is_empty() {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("batched thermal acknowledgements"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.thermal_ack_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups((self.thermal_ack_upload.len() as u32).div_ceil(64), 1, 1);
            self.thermal_ack_upload.clear();
        }

        let steps = self.desired_tick.saturating_sub(self.last_tick).min(8);
        // Zero volume AND zero momentum are a fixed point of exchange and waves.
        // Keep stamp, impacts, feedback and the actual clock running in this case.
        let solve_steps = if !self.reference_empty_water_steps
            && !self.contact_water_possible
            && !self.restored_momentum_possible
        {
            0
        } else {
            steps
        };
        self.empty_steps_skipped += steps - solve_steps;
        if steps > 0 && self.thermal_active {
            encoder.clear_buffer(&self.dynamic_mask, TILE_BYTES * SLOTS as u64, Some(4));
        }

        let gx = ((self.rect[2] - self.rect[0]) as u32).div_ceil(8);
        let gy = ((self.rect[3] - self.rect[1]) as u32).div_ceil(8);
        if solve_steps != 0 {
            self.copy_snapshot(encoder, 0);
        }
        if steps != 0 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("water entry impacts"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.splash_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups((SPLASH_COUNT as u32).div_ceil(64), 1, 1);
            pass.set_pipeline(&self.impact_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups((self.body_info.len() as u32 + 1).div_ceil(64), 1, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rigid body raster mask"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.stamp_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
        }
        if self.pour_count != 0 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("water brush"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pour_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
        }
        if solve_steps != 0 && !self.reference_region_water_steps {
            self.activity.encode(encoder, &self.support);
        }
        for _ in 0..solve_steps {
            if self.flow_enabled {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("field and local flow water momentum"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.flow_pipeline);
                pass.set_bind_group(0, &self.bind[0], &[]);
                pass.set_bind_group(1, &self.materials.bind, &[]);
                pass.dispatch_workgroups(gx, gy, 1);
                self.flow_steps += 1;
            }
            self.copy_snapshot(encoder, 1);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("conservative liquid exchanges"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            for _ in 0..4 {
                for (phase, bind) in self.bind.iter().take(8).enumerate() {
                    pass.set_bind_group(0, bind, &[]);
                    pass.set_bind_group(1, &self.materials.bind, &[]);
                    let compact = !self.reference_full_exchange;
                    let width = (self.rect[2] - self.rect[0]) as u32
                        / if compact && SCHEDULE[phase][0] == 1 {
                            2
                        } else {
                            1
                        };
                    let height = (self.rect[3] - self.rect[1]) as u32
                        / if compact && SCHEDULE[phase][0] == 0 {
                            2
                        } else {
                            1
                        };
                    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
                }
            }
            // Disjoint column pairs exchange their surface volume only after
            // verifying a submerged route; this also levels around small hulls.
            if self.surface_cache_active {
                let width = (self.rect[2] - self.rect[0]) as u32;
                let (pipeline, groups) = if self.reference_serial_surface_search {
                    (&self.surface_cache_pipeline, width.div_ceil(64))
                } else {
                    (&self.parallel_surface_cache_pipeline, width)
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.bind[0], &[]);
                pass.set_bind_group(1, &self.materials.bind, &[]);
                pass.dispatch_workgroups(groups, 1, 1);
            }
            pass.set_pipeline(&self.level_pipeline);
            for bind in &self.bind[2..] {
                pass.set_bind_group(0, bind, &[]);
                pass.set_bind_group(1, &self.materials.bind, &[]);
                pass.dispatch_workgroups(
                    ((self.rect[2] - self.rect[0]) as u32 / 2).div_ceil(64),
                    1,
                    1,
                );
            }
        }
        // Entry snapshots already froze wave planes. Only an additional wave
        // iteration needs a refresh; there is no blit before the first or after the last.
        for wave in 0..solve_steps {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("free surface gravity waves"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.wave_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
            drop(pass);
            // No consumer observes the final wave snapshot before the next tick.
            if self.reference_full_snapshots || wave + 1 < solve_steps {
                self.copy_snapshot(encoder, 2);
            }
        }
        if steps > 0 && self.thermal_active {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("material enthalpy and phase transitions"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.thermal_contact_pipeline);
            for (phase, bind) in self.bind.iter().take(4).enumerate() {
                pass.set_bind_group(0, bind, &[]);
                pass.set_bind_group(1, &self.materials.bind, &[]);
                pass.dispatch_workgroups(
                    if phase >= 2 { gx.div_ceil(2) } else { gx },
                    if phase < 2 { gy.div_ceil(2) } else { gy },
                    1,
                );
            }
            pass.set_pipeline(&self.thermal_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
            self.thermal_ready = true;
        }
        if steps != 0
            && self
                .body_info
                .iter()
                .any(|b| self.reference_fixed_buoyancy || b.motion[3] > 0.0 && b.meta[3] < 0.5)
            && self.desired_tick.saturating_sub(self.last_hydro_tick) >= 2
            && self.hydro_inflight < 2
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Archimedes samples"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.hydro_pipeline);
            pass.set_bind_group(0, &self.bind[0], &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.dispatch_workgroups(self.body_info.len() as u32, 1, 1);
            self.hydro_ready = true;
            self.last_hydro_tick = self.desired_tick;
        }
        self.last_tick = self.desired_tick;
        self.pour_count = 0;
        self.queued_pours.clear();
    }
    fn copy_snapshot(&mut self, encoder: &mut wgpu::CommandEncoder, plan: usize) {
        if self.reference_full_snapshots {
            let (first, count) = match plan {
                0 => (0, 5),
                1 => (0, 1),
                2 => (3, 2),
                _ => unreachable!(),
            };
            let offset = TILE_BYTES * SLOTS as u64 * first;
            let size = TILE_BYTES * SLOTS as u64 * count;
            encoder.copy_buffer_to_buffer(&self.buffer, offset, &self.support, offset, size);
            self.snapshot_bytes_copied += size;
        } else {
            let (first, count) = match plan {
                0 => (1, 4),
                1 => (0, 1),
                2 => (3, 2),
                _ => unreachable!(),
            };
            let mut pending: Option<(u64, u64)> = None;
            for field in first..first + count {
                for (slot, slots) in
                    strata_native::engine::snapshot_ranges::SlotRuns::new(self.snapshot_slots[plan])
                {
                    let start = (field * SLOTS as u64 + slot as u64) * TILE_BYTES;
                    let end = start + slots as u64 * TILE_BYTES;
                    if let Some((begin, previous_end)) = pending {
                        if previous_end == start {
                            pending = Some((begin, end));
                            continue;
                        }
                        encoder.copy_buffer_to_buffer(
                            &self.buffer,
                            begin,
                            &self.support,
                            begin,
                            previous_end - begin,
                        );
                        self.snapshot_bytes_copied += previous_end - begin;
                    }
                    pending = Some((start, end));
                }
            }
            if let Some((begin, end)) = pending {
                encoder.copy_buffer_to_buffer(
                    &self.buffer,
                    begin,
                    &self.support,
                    begin,
                    end - begin,
                );
                self.snapshot_bytes_copied += end - begin;
            }
        }
    }
    pub(crate) fn diagnostic_hydro(&self, encoder: &mut wgpu::CommandEncoder, serial: bool) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("buoyancy diagnostic"),
            timestamp_writes: None,
        });
        pass.set_pipeline(if serial {
            &self.serial_hydro_pipeline
        } else {
            &self.hydro_pipeline
        });
        pass.set_bind_group(0, &self.bind[0], &[]);
        pass.set_bind_group(1, &self.materials.bind, &[]);
        if !self.body_info.is_empty() {
            pass.dispatch_workgroups(
                if serial {
                    (self.body_info.len() as u32).div_ceil(64)
                } else {
                    self.body_info.len() as u32
                },
                1,
                1,
            );
        }
    }
    pub(crate) fn resident_keys(&self) -> impl Iterator<Item = (usize, Key)> + '_ {
        self.slots.iter().map(|(&slot, &key)| (slot, key))
    }
    pub(crate) fn diagnostic_flow(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("diagnostic water flow step"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.flow_pipeline);
        pass.set_bind_group(0, &self.bind[0], &[]);
        pass.set_bind_group(1, &self.materials.bind, &[]);
        pass.dispatch_workgroups(
            ((self.rect[2] - self.rect[0]) as u32).div_ceil(8),
            ((self.rect[3] - self.rect[1]) as u32).div_ceil(8),
            1,
        );
        self.flow_steps += 1;
    }
    pub fn request_feedback(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_thermal_feedback(device, queue);
        if !self.hydro_ready {
            return;
        }
        self.hydro_ready = false;
        self.hydro_inflight += 1;
        self.feedback_requests += 1;
        let bytes = (self.body_info.len() * 16) as u64;
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("asynchronous buoyancy feedback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.hydro, 0, &read, 0, bytes);
        queue.submit([encoder.finish()]);
        let copy = read.clone();
        let tx = self.hydro_tx.clone();
        let info = self.body_info.clone();
        let tick = self.desired_tick;
        self.hydro_pending.insert(tick);
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let result = r.map_err(|e| e.to_string()).and_then(|()| {
                let data = copy
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|e| e.to_string())?;
                let out = data
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .zip(info)
                    .map(|(bytes, b)| FluidSample {
                        id: b.meta[0] as u32,
                        area: f32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                        moment: f32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                        velocity: [
                            f32::from_le_bytes(bytes[8..12].try_into().unwrap()),
                            f32::from_le_bytes(bytes[12..16].try_into().unwrap()),
                        ],
                        x: b.pose[0],
                        y: b.pose[1],
                        tick,
                    })
                    .collect();
                drop(data);
                copy.unmap();
                Ok(out)
            });
            let _ = tx.send((tick, result));
        });
    }
    pub fn feedback_due(&self, target: u64) -> bool {
        self.thermal_ticks.first().is_some_and(|tick| {
            tick.saturating_add(strata_native::simulation::ENVIRONMENT_FEEDBACK_DELAY) <= target
        }) || self.hydro_pending.first().is_some_and(|tick| {
            tick.saturating_add(strata_native::simulation::ENVIRONMENT_FEEDBACK_DELAY) <= target
        })
    }
    pub fn collect_feedback(&mut self) -> Result<Vec<FluidSample>> {
        let mut out = Vec::new();
        while let Ok((tick, result)) = self.hydro_rx.try_recv() {
            self.hydro_inflight -= 1;
            self.hydro_pending.remove(&tick);
            out.extend(result.map_err(anyhow::Error::msg)?);
        }
        Ok(out)
    }
    pub fn editor_upload(&mut self, queue: &wgpu::Queue, world: &World, cells: &[(i32, i32)]) {
        self.contact_water_possible |= !cells.is_empty();
        for &(x, y) in cells {
            let (key, i) = World::location(x, y);
            if self.readbacks.contains_key(&key)
                && let Some(c) = world.chunks.get(&key)
            {
                self.editor_overrides.entry(key).or_default().insert(
                    i,
                    (
                        c.water[i],
                        world
                            .water_thermal
                            .get(&key)
                            .map_or([0, 0], |t| [t[i], t[AREA + i]]),
                    ),
                );
            }
        }
        let keys: HashSet<_> = cells
            .iter()
            .map(|&(x, y)| World::location(x, y).0)
            .collect();
        for key in keys {
            let slot = Self::slot(key);
            if self.slots.get(&slot) != Some(&key) {
                continue;
            }
            if let Some(c) = world.chunks.get(&key) {
                let units: Vec<u32> = c
                    .water
                    .iter()
                    .map(|v| (v.clamp(0.0, 8.0) * UNIT as f32).round() as u32)
                    .collect();
                queue.write_buffer(
                    &self.buffer,
                    slot as u64 * TILE_BYTES,
                    bytemuck::cast_slice(&units),
                );
                if let Some(t) = world.water_thermal.get(&key) {
                    self.emissive_slots &= !(1u64 << slot);
                    if Self::emissive_state(t) {
                        self.emissive_slots |= 1u64 << slot;
                    }
                    self.thermal_slots |= 1u64 << slot;
                    self.variants_active |= t[AREA..].iter().any(|v| v >> 24 != 0);
                    self.thermal_active |= t[..AREA].iter().any(|v| *v != 0)
                        || t[AREA..].iter().any(|v| v & 0xffffff != 0);
                    for j in 0..2 {
                        queue.write_buffer(
                            &self.buffer,
                            ((5 + j) * SLOTS + slot) as u64 * TILE_BYTES,
                            bytemuck::cast_slice(&t[j * AREA..(j + 1) * AREA]),
                        );
                    }
                } else if self.thermal_slots & (1u64 << slot) != 0 {
                    let clear = vec![0u32; AREA];
                    for j in 5..=6 {
                        queue.write_buffer(
                            &self.buffer,
                            (j * SLOTS + slot) as u64 * TILE_BYTES,
                            bytemuck::cast_slice(&clear),
                        );
                    }
                }
            }
        }
    }
    pub fn retry_failed(&mut self) {
        for tick in std::mem::take(&mut self.thermal_failed) {
            if let Some(read) = self.thermal_reads.get(&tick).cloned() {
                read.unmap();
                self.map_thermal(tick, read);
            }
        }
        let failed: Vec<_> = self.failed.drain().collect();
        for key in failed {
            if let Some(read) = self.readbacks.get(&key).cloned() {
                read.unmap();
                self.map_checkpoint(key, read);
            }
        }
    }
    pub fn begin_checkpoint(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.retry_failed();
        if self.desired_tick > self.last_tick || self.pour_count != 0 {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.encode(&mut encoder);
            queue.submit([encoder.finish()]);
        }

        self.request_thermal_feedback(device, queue);
        let slots: Vec<_> = self.slots.drain().collect();
        for (slot, key) in slots {
            self.capture(device, queue, slot, key);
            self.tag_data[slot] = [0; 4];
        }
        self.tags_dirty = true;
    }
    pub fn checkpoint_ready(&self) -> bool {
        self.readbacks.is_empty() && self.thermal_pending == 0 && !self.thermal_ready
    }
    pub fn reset(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, tick: u64) {
        self.snapshot_rect = None;
        self.thermal_acks.clear();
        self.thermal_ack_upload.clear();
        self.thermal_active = false;
        self.variants_active = false;
        self.emissive_slots = 0;
        self.thermal_slots = 0;
        self.thermal_sources.clear();
        self.thermal_pending = 0;
        self.thermal_ticks.clear();
        self.thermal_reads.clear();
        self.thermal_failed.clear();
        self.thermal_ready = false;
        (self.thermal_tx, self.thermal_rx) = mpsc::channel();
        self.contact_water_possible = false;
        self.restored_momentum_possible = false;
        self.slots.clear();
        self.pending.clear();
        self.readbacks.clear();
        self.failed.clear();
        (self.tx, self.rx) = mpsc::channel();
        (self.hydro_tx, self.hydro_rx) = mpsc::channel();
        self.hydro_inflight = 0;
        self.hydro_pending.clear();
        self.hydro_ready = false;
        self.body_info.clear();
        self.tag_data = [[0; 4]; SLOTS];
        self.tags_dirty = true;
        self.last_tick = tick;
        self.desired_tick = tick;
        self.last_hydro_tick = tick;
        self.previous_player_velocity = None;
        self.queued_pours.clear();
        self.editor_overrides.clear();
        self.pour_count = 0;
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&self.buffer, 0, None);
        // A previous world's snapshots must not turn dry impacts into phantom water.
        // With both buffers zero, the proven-empty path needs no per-tick copies.
        encoder.clear_buffer(&self.support, 0, None);
        // A previous world's occupancy must not suppress entry kicks in a fresh
        // scene that advances before its first paused synchronization.
        encoder.clear_buffer(&self.dynamic_mask, 0, None);
        encoder.clear_buffer(&self.hydro, 0, None);
        queue.submit([encoder.finish()]);
    }
    /// Explicit checkpoint for tests/future saves. The interactive path never waits.
    pub fn flush(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
    ) -> Result<()> {
        self.begin_checkpoint(device, queue);
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(20)),
        })?;
        self.collect(device, world)?;
        anyhow::ensure!(
            self.checkpoint_ready(),
            "water or thermal checkpoints still pending"
        );
        Ok(())
    }
}
