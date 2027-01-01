//! Live-game adapter: leased flight, GPU collision mask, native rendering and checkpoints.
use anyhow::{Result, ensure};
use strata_native::{
    engine::{
        gpu_cell_release::{CellParams, CellPolicy, GpuCellRelease},
        gpu_particle_feedback::{Kind, ParticleFeedback},
        gpu_particles::{GpuParticles, MotionMaterial, Particle, SettlingMaterial},
        kinematic_boxes::{Boundary, History, LIMIT, Translation},
        slot_pool::SlotPool,
    },
    gpu_grains::CAPACITY,
    simulation::Simulation,
};
use wgpu::util::DeviceExt;
use wgpu::*;
const EVENTS_SIZE: u64 = (16 + CAPACITY * 32) as u64;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Commands {
    counts: [u32; 4],
    air: [f32; 4],
    impulses: [[f32; 4]; 256],
    boxes: [Translation; LIMIT],
    wake: strata_native::engine::air_wake::Wind,
    wake_drag: [[f32; 4]; 64],
}
pub struct GpuGrains {
    material_revision: u64,
    settling_materials: Buffer,
    pub backend: GpuParticles,
    pub cells: GpuCellRelease,
    queue: Queue,
    blast_responses: [f32; 256],
    wake_drag: [[f32; 4]; 64],
    events: Buffer,
    commands: Buffer,
    pool_bind: BindGroup,
    pool_pipeline: ComputePipeline,
    resolve_pipeline: ComputePipeline,
    snapshot_pipeline: ComputePipeline,
    link_pipeline: ComputePipeline,
    jump_pipelines: [ComputePipeline; 2],
    ccd_pipelines: [ComputePipeline; 7],
    ccd_apply: ComputePipeline,
    cluster_pipeline: ComputePipeline,
    pub(super) cluster_indirect: Buffer,
    pub(super) occupants: Buffer,
    pub(super) contact_reference: bool,
    pub(super) boundary_reference: bool,
    pub(super) boundary_count: usize,
    claims: Buffer,
    collision_bind: BindGroup,
    collision_pipeline: ComputePipeline,
    pack_pipeline: ComputePipeline,
    pack_layout: BindGroupLayout,
    pack_params: Buffer,
    pack_bind: Option<BindGroup>,
    feedback: ParticleFeedback,
    desired: u64,
    last: u64,
    active: usize,
    high_water: usize,
    need_feedback: bool,
    want_snapshot: bool,
    snapshot_pending: bool,
    pub steps: u64,
    boundary_history: History,
    boundaries: Vec<Boundary>,
}
fn storage(binding: u32, read_only: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
fn uniform(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
fn pipelines<const N: usize>(
    device: &Device,
    label: &str,
    layout: &BindGroupLayout,
    source: String,
    entries: [&str; N],
) -> [ComputePipeline; N] {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    entries.map(|entry| {
        device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        })
    })
}
fn pipeline(
    device: &Device,
    label: &str,
    layout: &BindGroupLayout,
    source: String,
    entry: &str,
) -> ComputePipeline {
    let [only] = pipelines(device, label, layout, source, [entry]);
    only
}
fn bind(device: &Device, layout: &BindGroupLayout, buffers: &[&Buffer]) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout,
        entries: &buffers
            .iter()
            .enumerate()
            .map(|(i, b)| BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect::<Vec<_>>(),
    })
}
impl GpuGrains {
    pub fn new(
        device: &Device,
        queue: &Queue,
        atlas: &Texture,
        water: &crate::water::GpuWater,
        tick: u64,
    ) -> Result<Self> {
        let blast_responses = *strata_native::catalog::get().particle_blast_responses();
        let backend = GpuParticles::new(device, [512, 384], CAPACITY)?;
        let table = std::array::from_fn(|i| {
            let catalog_lease = strata_native::catalog::get();
            let m = catalog_lease.material(i as u8);
            let drag = strata_native::catalog::get().particle_motion_table()[i].air_drag;
            let response = blast_responses[i];
            MotionMaterial {
                dynamics: [
                    0.0,
                    m.acceleration[0] + m.acceleration[1] * 0.5,
                    10000.0,
                    m.terminal_speed[0] + m.terminal_speed[1],
                ],
                contact: [drag, 0.0, m.friction, response],
            }
        });
        let mut backend = backend;
        backend.configure_pool(queue, [0, 0], 0, &table)?;
        let cell_policies = std::array::from_fn(|i| {
            let catalog_lease = strata_native::catalog::get();
            let m = catalog_lease.material(i as u8);
            CellPolicy {
                enabled: u32::from(
                    strata_native::gpu_cells::supported(i as u8) && m.slump_depth <= 16,
                ),
                depth: u32::from(m.slump_depth).min(16),
                period: strata_native::gpu_cells::period(i as u8),
                diagonal: u32::from(i != 7),
            }
        });
        let cells = GpuCellRelease::new(
            device,
            backend.grid_buffer(),
            &cell_policies,
            416 * 316,
            strata_native::gpu_cells::EVENT_CAPACITY,
        )?;
        let events = device.create_buffer(&BufferDescriptor {
            label: Some("GPU flight return events"),
            size: EVENTS_SIZE,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let commands = device.create_buffer(&BufferDescriptor {
            label: Some("GPU flight commands"),
            size: std::mem::size_of::<Commands>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rates = strata_native::particle_rates::ParticleRates::new(1.0 / 60.0);
        let policies: [SettlingMaterial; 256] = std::array::from_fn(|i| {
            let catalog_lease = strata_native::catalog::get();
            let m = catalog_lease.material(i as u8);
            SettlingMaterial {
                retention: rates.floor(i as u8),
                depth: u32::from(m.slump_depth),
                enabled: u32::from(m.loose && m.slump_depth <= 16),
                mass: m.density,
            }
        });
        let policies = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("GPU static granular policies"),
            contents: bytemuck::cast_slice(&policies),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let claims = device.create_buffer(&BufferDescriptor {
            label: Some("GPU deterministic deposition reservations"),
            size: 512 * 384 * 4,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let occupants = device.create_buffer(&BufferDescriptor {
            label: Some("GPU raster source occupancy"),
            size: (512 * 384
                + (32 * 24) * (CAPACITY.div_ceil(32) + CAPACITY.div_ceil(32).div_ceil(32))
                + CAPACITY
                + 3) as u64
                * 4,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let cluster_indirect = device.create_buffer(&BufferDescriptor {
            label: Some("GPU contact job dispatch"),
            size: 12,
            usage: BufferUsages::INDIRECT | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let frame = device.create_buffer(&BufferDescriptor {
            label: Some("GPU immutable granular predictions"),
            size: (CAPACITY * 160) as u64,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let pool_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                storage(0, false),
                storage(1, true),
                storage(2, true),
                uniform(3),
                storage(4, false),
                uniform(5),
                storage(6, true),
                storage(7, false),
                storage(8, false),
                storage(9, false),
            ],
        });
        let pool_bind = bind(
            device,
            &pool_layout,
            &[
                &backend.states,
                backend.grid_buffer(),
                backend.material_buffer(),
                backend.parameter_buffer(),
                &events,
                &commands,
                &policies,
                &claims,
                &occupants,
                &frame,
            ],
        );
        let [
            snapshot_pipeline,
            pool_pipeline,
            ccd_build,
            ccd_candidates,
            ccd_contacts,
            ccd_islands,
            ccd_chains,
            ccd_clusters16,
            ccd_cluster_jobs,
            cluster_pipeline,
            ccd_apply,
            link_pipeline,
            jump_even,
            jump_odd,
            resolve_pipeline,
        ] = pipelines(
            device,
            "GPU raster exclusion and granular flight",
            &pool_layout,
            format!(
                "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
                include_str!("engine/air-wake.wgsl"),
                include_str!("engine/gpu_particles.wgsl"),
                include_str!("engine/gpu_particle_settling.wgsl"),
                include_str!("engine/gpu_particle_exclusion.wgsl"),
                include_str!("engine/gpu_particle_ccd.wgsl"),
                include_str!("engine/gpu_particle_islands.wgsl"),
                include_str!("engine/gpu_particle_chains.wgsl"),
                include_str!("engine/gpu_particle_cluster_small.wgsl"),
                include_str!("engine/gpu_particle_clusters.wgsl"),
                include_str!("engine/gpu_particle_contact_paths.wgsl"),
                include_str!("engine/gpu_particle_cluster_group.wgsl"),
                include_str!("engine/gpu_particle_kinematic.wgsl"),
                include_str!("engine/gpu_particle_pool.wgsl")
            ),
            [
                "pool_snapshot",
                "pool_step",
                "ccd_build",
                "ccd_candidates",
                "ccd_contacts",
                "ccd_islands",
                "ccd_chains",
                "ccd_clusters16",
                "ccd_cluster_jobs",
                "ccd_cluster_solve",
                "ccd_apply",
                "pool_link",
                "jump_even",
                "jump_odd",
                "settle_resolve",
            ],
        );
        let jump_pipelines = [jump_even, jump_odd];
        let ccd_pipelines = [
            ccd_build,
            ccd_candidates,
            ccd_contacts,
            ccd_islands,
            ccd_chains,
            ccd_clusters16,
            ccd_cluster_jobs,
        ];
        let collision_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Uint,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, false),
                uniform(4),
                storage(5, true),
                storage(6, true),
            ],
        });
        let solid: [u32; 257] = std::array::from_fn(|i| {
            if i == 256 {
                u32::from(strata_native::game_data::initial().world.thermal.solid)
            } else {
                u32::from(strata_native::reactive_liquids::solid_material(i as u8))
            }
        });
        let solid = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("game collision material classes"),
            contents: bytemuck::cast_slice(&solid),
            usage: BufferUsages::STORAGE,
        });
        let collision_bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &collision_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: water.dynamic_mask.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: water.tags.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: backend.grid_buffer().as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: backend.parameter_buffer().as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: solid.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: water.buffer.as_entire_binding(),
                },
            ],
        });
        let collision_pipeline = pipeline(
            device,
            "GPU flight collision snapshot",
            &collision_layout,
            include_str!("gpu_grain_collision.wgsl").into(),
            "collision",
        );
        let pack_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[storage(0, true), storage(1, false), uniform(2)],
        });
        let pack_pipeline = pipeline(
            device,
            "GPU flight native draw packing",
            &pack_layout,
            include_str!("gpu_grain_pack.wgsl").into(),
            "pack",
        );
        let pack_params = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            material_revision: strata_native::catalog::revision(),
            settling_materials: policies,
            backend,
            cells,
            queue: queue.clone(),
            blast_responses,
            wake_drag: std::array::from_fn(|row| {
                std::array::from_fn(|axis| {
                    strata_native::catalog::get().material_profiles()[row * 4 + axis]
                        .flow_response
                        .linear_drag
                })
            }),
            events,
            commands,
            pool_bind,
            pool_pipeline,
            resolve_pipeline,
            snapshot_pipeline,
            link_pipeline,
            jump_pipelines,
            ccd_pipelines,
            ccd_apply,
            cluster_pipeline,
            cluster_indirect,
            occupants,
            contact_reference: false,
            boundary_reference: false,
            boundary_count: 0,
            claims,
            collision_bind,
            collision_pipeline,
            pack_pipeline,
            pack_layout,
            pack_params,
            pack_bind: None,
            feedback: ParticleFeedback::new(device, CAPACITY),
            desired: tick,
            last: tick.saturating_sub(1),
            active: 0,
            high_water: 0,
            need_feedback: false,
            want_snapshot: false,
            snapshot_pending: false,
            steps: 0,
            boundary_history: History::default(),
            boundaries: Vec::new(),
        })
    }
    #[cfg(debug_assertions)]
    pub fn inject_readback_failure(&self) {
        self.feedback.fail_next.set(true);
    }
    pub fn prepare(
        &mut self,
        sim: &mut Simulation,
        bodies: &[strata_native::physics::BodyInstance],
    ) -> Result<()> {
        if self.material_revision != strata_native::catalog::revision() {
            let c = strata_native::catalog::get();
            self.blast_responses = *c.particle_blast_responses();
            let motion: [MotionMaterial; 256] = std::array::from_fn(|i| {
                let m = c.material(i as u8);
                MotionMaterial {
                    dynamics: [
                        0.0,
                        m.acceleration[0] + m.acceleration[1] * 0.5,
                        10000.0,
                        m.terminal_speed[0] + m.terminal_speed[1],
                    ],
                    contact: [
                        c.particle_motion_table()[i].air_drag,
                        0.0,
                        m.friction,
                        self.blast_responses[i],
                    ],
                }
            });
            self.queue.write_buffer(
                self.backend.material_buffer(),
                0,
                bytemuck::cast_slice(&motion),
            );
            let rates = strata_native::particle_rates::ParticleRates::new(1.0 / 60.0);
            let settling: [SettlingMaterial; 256] = std::array::from_fn(|i| {
                let m = c.material(i as u8);
                SettlingMaterial {
                    retention: rates.floor(i as u8),
                    depth: u32::from(m.slump_depth),
                    enabled: u32::from(m.loose && m.slump_depth <= 16),
                    mass: m.density,
                }
            });
            self.queue
                .write_buffer(&self.settling_materials, 0, bytemuck::cast_slice(&settling));
            let cells = std::array::from_fn(|i| {
                let m = c.material(i as u8);
                CellPolicy {
                    enabled: u32::from(
                        strata_native::gpu_cells::supported(i as u8) && m.slump_depth <= 16,
                    ),
                    depth: u32::from(m.slump_depth).min(16),
                    period: strata_native::gpu_cells::period(i as u8),
                    diagonal: u32::from(i != 7),
                }
            });
            self.cells.update_policies(&self.queue, &cells)?;
            self.material_revision = strata_native::catalog::revision();
        }

        sim.gpu_grains.region = Some([
            sim.camera[0],
            sim.camera[1],
            sim.camera[0] + 400.0,
            sim.camera[1] + 300.0,
        ]);
        self.desired = sim.tick;
        self.active = sim.gpu_grains.leases.len();
        self.high_water = sim.gpu_grains.leases.high_water();
        let origin = [
            (sim.camera[0] as i32 - 32).div_euclid(32) * 32,
            (sim.camera[1] as i32 - 32).div_euclid(32) * 32,
        ];
        self.backend
            .configure_pool_grid(&self.queue, origin, self.high_water)?;
        sim.gpu_grains.cells.enabled = sim.gpu_grains.enabled && !sim.gpu_grains.checkpoint;
        self.cells.cancel();
        if sim.gpu_grains.cells.enabled
            && let Some(batch) = &sim.gpu_grains.cells.batch
            && batch.tick == sim.tick
        {
            self.cells.prepare(
                &self.queue,
                CellParams {
                    grid: [origin[0], origin[1], 512, 384],
                    rect: batch.rect,
                    tiles: batch.tiles,
                    step: [sim.tick as u32, u32::from(sim.tick.is_multiple_of(4)), 0, 0],
                },
                &batch.active,
                sim.tick,
            )?;
        }
        for (ticket, p) in sim.gpu_grains.spawns.drain(..) {
            self.backend
                .write_slot(&self.queue, SlotPool::<()>::index(ticket).unwrap(), p);
        }
        ensure!(
            sim.gpu_grains.blasts.len() <= 256,
            "GPU radial command budget exceeded"
        );
        self.boundaries.clear();
        for b in bodies.iter().filter(|b| b.meta[3] == 0.0) {
            // Only exact, unrotated cuboids. Never approximate a raster,
            // skeleton, circle, door or deforming tree by a solid rectangle.
            let exact_box = b.art[3] == 0.0
                && b.shape[2] == 0.0
                && b.skeleton[3] == 0.0
                && b.construction[0] == 0.0
                && b.pose[2] == 1.0
                && b.pose[3] == 0.0
                && b.motion[2] == 0.0;
            let legacy_margin = if b.flex_right[3] != 0.0 {
                b.flex_left[..3]
                    .iter()
                    .chain(&b.flex_right[..3])
                    .fold(0.0f32, |a, v| a.max(v.abs()))
                    * b.shape[0]
                    * 0.5
            } else {
                0.0
            };
            let radius = b.meta[1].hypot(b.meta[2]) + b.flex_right[0].abs() + legacy_margin + 2.0;
            self.boundaries.push(Boundary {
                id: b.meta[0] as u32,
                center: [b.pose[0], b.pose[1]],
                half: if exact_box {
                    [b.shape[0] * 0.5, b.shape[1] * 0.5]
                } else {
                    [radius; 2]
                },
                exact_box,
            });
        }
        let (boxes, box_count) = self.boundary_history.update(
            sim.tick,
            self.last,
            &self.boundaries,
            self.active > 0 && !self.boundary_reference,
        );
        self.boundary_count = box_count;
        let mut commands = Commands {
            counts: [
                u32::from(
                    !sim.physics.fields.is_empty()
                        || !sim.physics.flows.is_empty()
                        || sim.gpu_grains.checkpoint,
                ),
                sim.gpu_grains.blasts.len() as u32,
                254,
                u32::from(self.contact_reference),
            ],
            air: [sim.wind, 0.0, 0.0, box_count as f32],
            impulses: [[0.0; 4]; 256],
            boxes,
            wake: sim.motion_wind,
            wake_drag: self.wake_drag,
        };
        for (s, b) in commands
            .impulses
            .iter_mut()
            .zip(sim.gpu_grains.blasts.drain(..))
        {
            *s = [b[0], b[1], b[2] * 3.0, b[3]];
        }
        self.queue
            .write_buffer(&self.commands, 0, bytemuck::bytes_of(&commands));
        Ok(())
    }
    pub fn encode(&mut self, e: &mut CommandEncoder) {
        if (self.active == 0 && !self.cells.will_encode())
            || self.desired <= self.last
            || self.want_snapshot
            || self.snapshot_pending
        {
            return;
        }
        if self.active > 0 {
            e.clear_buffer(&self.events, 0, Some(4));
            e.clear_buffer(&self.claims, 0, None);
            e.clear_buffer(
                &self.occupants,
                0,
                if self.active > 1 {
                    None
                } else {
                    Some(512 * 384 * 4)
                },
            );
        }
        {
            let mut p = e.begin_compute_pass(&ComputePassDescriptor {
                label: Some("GPU owned granular flight"),
                timestamp_writes: None,
            });
            p.set_pipeline(&self.collision_pipeline);
            p.set_bind_group(0, &self.collision_bind, &[]);
            p.dispatch_workgroups(64, 48, 1);
            if self.active > 0 {
                p.set_bind_group(0, &self.pool_bind, &[]);
                p.set_pipeline(&self.snapshot_pipeline);
                p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
                p.set_pipeline(&self.pool_pipeline);
                p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
                if self.active > 1 {
                    for pipeline in &self.ccd_pipelines {
                        p.set_pipeline(pipeline);
                        p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
                    }
                }
            }
        }
        if self.active > 0 {
            if self.active > 1 {
                let offset = self.occupants.size() - ((CAPACITY + 3) * 4) as u64;
                // GPU-to-GPU only: keep indirect args separate from the RW
                // storage binding to avoid simultaneous storage/indirect use.
                e.copy_buffer_to_buffer(&self.occupants, offset, &self.cluster_indirect, 0, 12);
            }
            let mut p = e.begin_compute_pass(&ComputePassDescriptor {
                label: Some("GPU contact jobs and commit"),
                timestamp_writes: None,
            });
            p.set_bind_group(0, &self.pool_bind, &[]);
            if self.active > 1 {
                p.set_pipeline(&self.cluster_pipeline);
                p.dispatch_workgroups_indirect(&self.cluster_indirect, 0);
            }
            p.set_pipeline(&self.ccd_apply);
            p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
            p.set_pipeline(&self.link_pipeline);
            p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
            let log = usize::BITS - self.high_water.max(1).saturating_sub(1).leading_zeros();
            let rounds = log.div_ceil(2) * 2;
            for n in 0..rounds {
                p.set_pipeline(&self.jump_pipelines[(n % 2) as usize]);
                p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
            }
            p.set_pipeline(&self.resolve_pipeline);
            p.dispatch_workgroups((self.high_water as u32).div_ceil(64), 1, 1);
        }
        self.cells.encode(e);
        self.need_feedback = self.active > 0;
        self.last = self.desired;
        self.steps += 1;
    }
    pub fn request(&mut self, device: &Device) {
        self.cells.request(device, &self.queue);
        if self.need_feedback
            && self.feedback.request(
                device,
                &self.queue,
                &self.events,
                EVENTS_SIZE,
                self.last,
                Kind::Events,
            )
        {
            self.need_feedback = false;
        }
        if self.want_snapshot
            && self.feedback.request(
                device,
                &self.queue,
                &self.backend.states,
                (self.high_water * 32) as u64,
                self.last,
                Kind::Snapshot,
            )
        {
            self.want_snapshot = false;
            self.snapshot_pending = true;
        }
    }
    pub fn begin_checkpoint(&mut self, device: &Device, sim: &mut Simulation) {
        sim.gpu_grains.checkpoint = true;
        sim.gpu_grains.enabled = false;
        sim.gpu_grains.cells.enabled = false;
        self.cells.cancel();
        self.high_water = sim.gpu_grains.leases.high_water();
        for (ticket, p) in sim.gpu_grains.spawns.drain(..) {
            self.backend
                .write_slot(&self.queue, SlotPool::<()>::index(ticket).unwrap(), p);
        }
        if !sim.gpu_grains.leases.is_empty() {
            self.want_snapshot = true;
            self.request(device);
        } else if self.cells.idle() {
            sim.gpu_grains.checkpoint = false;
        }
    }
    pub fn collect(&mut self, device: &Device, sim: &mut Simulation) -> Result<()> {
        for (_, values) in self
            .cells
            .collect(sim.tick.saturating_add(1), sim.gpu_grains.checkpoint)?
        {
            if sim.gpu_grains.checkpoint {
                for p in values {
                    let size = if p.meta[2] == 4 {
                        [p.motion[2] as i32, p.motion[3] as i32]
                    } else {
                        [1, 1]
                    };
                    sim.wake_gpu_cell_rect([
                        p.motion[0] as i32,
                        p.motion[1] as i32,
                        size[0],
                        size[1],
                    ]);
                }
            } else {
                sim.confirm_gpu_cells(values);
            }
        }

        for (tick, kind, values) in self.feedback.collect(
            sim.tick.saturating_add(1),
            sim.gpu_grains.checkpoint || self.want_snapshot || self.snapshot_pending,
        )? {
            for p in values {
                if let Some(mut g) = sim.gpu_grains.accept(p) {
                    let response = self.blast_responses[usize::from(g.mat)];
                    sim.gpu_grains
                        .late_impulses_with_response(&mut g, tick, response);
                    let index = SlotPool::<()>::index(p.meta[1]).unwrap();
                    self.backend.write_slot(
                        &self.queue,
                        index,
                        Particle {
                            motion: [0.0; 4],
                            meta: [0; 4],
                        },
                    );
                    let late_blast = sim.gpu_grains.history.iter().any(|(t, _)| *t > tick);
                    if kind == Kind::Events
                        && p.meta[2] & 8 != 0
                        && !late_blast
                        && sim.commit_gpu_deposit(&g)
                    {
                        sim.gpu_grains.settled += 1;
                    } else {
                        sim.grains.push(g);
                    }
                }
            }
            if kind == Kind::Snapshot {
                self.snapshot_pending = false;
            }
        }
        if self.cells.idle()
            && !self.want_snapshot
            && !self.snapshot_pending
            && sim.gpu_grains.leases.is_empty()
        {
            sim.gpu_grains.checkpoint = false;
        }
        self.high_water = sim.gpu_grains.leases.high_water();
        for (ticket, p) in sim.gpu_grains.spawns.drain(..) {
            self.backend
                .write_slot(&self.queue, SlotPool::<()>::index(ticket).unwrap(), p);
        }
        self.active = sim.gpu_grains.leases.len();
        self.request(device);
        Ok(())
    }
    pub fn ready(&self, target: u64) -> bool {
        self.cells.ready(target)
            && !self.need_feedback
            && !self.want_snapshot
            && !self.snapshot_pending
            && self.feedback.available()
            && !self.feedback.due(target)
    }
    pub fn checkpoint_ready(&self, sim: &Simulation) -> bool {
        sim.gpu_grains.leases.is_empty()
            && self.cells.idle()
            && self.feedback.is_empty()
            && !self.want_snapshot
            && !self.snapshot_pending
            && !self.need_feedback
    }
    pub fn render_count(&self) -> usize {
        if self.active == 0 { 0 } else { self.high_water }
    }
    pub fn pack(&mut self, device: &Device, e: &mut CommandEncoder, target: &Buffer, offset: u32) {
        let count = self.render_count() as u32;
        if count == 0 {
            return;
        }
        if self.pack_bind.is_none() {
            self.pack_bind = Some(bind(
                device,
                &self.pack_layout,
                &[&self.backend.states, target, &self.pack_params],
            ));
        }
        self.queue.write_buffer(
            &self.pack_params,
            0,
            bytemuck::cast_slice(&[offset, count, 0, 0]),
        );
        let mut p = e.begin_compute_pass(&ComputePassDescriptor {
            label: Some("GPU flight instances"),
            timestamp_writes: None,
        });
        p.set_pipeline(&self.pack_pipeline);
        p.set_bind_group(0, self.pack_bind.as_ref().unwrap(), &[]);
        p.dispatch_workgroups(count.div_ceil(64), 1, 1);
    }
}
