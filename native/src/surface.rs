//! Cached, geometry-derived platform depth/normal and rear-shoulder data.
use strata_native::simulation::Simulation;
type Key = ([i32; 2], u32, Vec<(strata_native::world::Key, [u64; 16])>);
const PASSES: [i32; 8] = [0, 32, 16, 8, 4, 2, 1, 1];
const STRIDE: u64 = 2304;
pub struct GpuSurface {
    materials: crate::material_gpu::GpuCatalog,
    pub environment: crate::environment_view::EnvironmentView,
    pub field: wgpu::Texture,
    pub skin: wgpu::Texture,
    pub normal: strata_native::engine::gpu_normal::GpuNormal,
    skin_pending: bool,
    normal_pending: bool,
    normal_enabled: bool,
    skin_enabled: bool,
    has_surface_materials: bool,
    pub skin_builds: u64,
    pub normal_builds: u64,
    pub rear: strata_native::engine::gpu_relief::GpuRelief,
    pub rear_builds: u64,
    pub contour_builds: u64,
    rear_pending: bool,
    rear_enabled: bool,
    pub params: wgpu::Buffer,
    bind: Vec<wgpu::BindGroup>,
    pipelines: [wgpu::ComputePipeline; 4],
    key: Option<Key>,
    pending: bool,
    heights: [f32; 512],
}
impl GpuSurface {
    pub fn new(device: &wgpu::Device, terrain: &wgpu::Texture, tags: &wgpu::Buffer) -> Self {
        let texture = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 512,
                    height: 512,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Uint,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let rear = strata_native::engine::gpu_relief::GpuRelief::new(device, [512, 512]);
        let field = texture("cached platform distance and shoulder metadata");
        let scratch = texture("surface jump flood scratch");
        let skin = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cached stone surface"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let normal = strata_native::engine::gpu_normal::GpuNormal::new(device, &skin, 4.0);
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("surface origin, jumps and geological profile"),
            size: STRIDE * PASSES.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("surface distance compute"),
            entries: &[
                tex(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::R32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rg32Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(2080),
                    },
                    count: None,
                },
            ],
        });
        let materials = crate::material_gpu::GpuCatalog::new(device);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&materials.layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("platform depth and rounded cave shoulders"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}",
                    strata_native::catalog::get().shader_constants(),
                    include_str!("engine/block-partition.wgsl"),
                    include_str!("engine/grain-texture.wgsl"),
                    include_str!("surface.wgsl")
                )
                .into(),
            ),
        });
        let pipelines = ["seed", "jump", "height_seed", "stone_skin"].map(|entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let tv = terrain.create_view(&Default::default());
        let views = [
            field.create_view(&Default::default()),
            scratch.create_view(&Default::default()),
        ];
        let rear_view = rear.field.create_view(&Default::default());
        let skin_view = skin.create_view(&Default::default());
        let bind = (0..=PASSES.len())
            .map(|i| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("surface jump phase"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&skin_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&rear_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&tv),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: tags.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&views[1 - i % 2]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&views[i % 2]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &params,
                                offset: i.min(PASSES.len() - 1) as u64 * STRIDE,
                                size: std::num::NonZeroU64::new(2080),
                            }),
                        },
                    ],
                })
            })
            .collect();
        // Eight passes finish in scratch. Expose that texture to the render pass.
        Self {
            materials,
            environment: crate::environment_view::EnvironmentView::new(),
            field: scratch,
            skin,
            normal,
            skin_pending: true,
            normal_pending: true,
            normal_enabled: true,
            skin_enabled: true,
            has_surface_materials: strata_native::catalog::get()
                .materials
                .iter()
                .any(|m| m.stone_structure.is_some_and(|p| p.enabled) || m.cut_texture.active()),
            skin_builds: 0,
            normal_builds: 0,
            rear,
            rear_pending: true,
            rear_enabled: true,
            rear_builds: 0,
            contour_builds: 0,
            params,
            bind,
            pipelines,
            key: None,
            pending: false,
            heights: [0.0; 512],
        }
    }
    pub fn reset(&mut self) {
        self.key = None;
        self.rear_pending = true;
        self.skin_pending = true;
        self.environment.reset();
    }
    pub fn enable_skin(&mut self, enabled: bool) {
        let enabled = enabled && self.has_surface_materials;
        if enabled && !self.skin_enabled {
            self.skin_pending = true;
        }
        self.skin_enabled = enabled;
    }
    pub fn enable_rear(&mut self, enabled: bool) {
        if enabled && !self.rear_enabled {
            self.rear_pending = true;
        }
        self.rear_enabled = enabled;
    }
    pub fn origin(&self) -> [i32; 2] {
        self.key.as_ref().map_or([0; 2], |k| k.0)
    }
    pub fn height(&self, x: f32, fallback: f32) -> f32 {
        let Some((origin, _, _)) = &self.key else {
            return fallback;
        };
        let q = x.floor() as i32 - origin[0];
        if (0..512).contains(&q) {
            self.heights[q as usize]
        } else {
            fallback
        }
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, sim: &Simulation, editing: bool) {
        self.normal_enabled = !editing;
        if self.materials.refresh(queue) {
            self.has_surface_materials = strata_native::catalog::get()
                .materials
                .iter()
                .any(|m| m.stone_structure.is_some_and(|p| p.enabled) || m.cut_texture.active());
            self.key = None;
        }
        let environment_changed = self.environment.prepare(sim, editing);
        let origin = [
            (sim.camera[0] as i32).div_euclid(16) * 16 - 48,
            (sim.camera[1] as i32).div_euclid(16) * 16 - 64,
        ];
        let top = (0..512)
            .map(|x| sim.world.terrain.surface(origin[0] + x))
            .min()
            .unwrap_or(origin[1])
            .min(origin[1]);
        let mut rev: Vec<_> = sim
            .world
            .chunks
            .iter()
            .filter(|&(&(x, y), _)| {
                x * 128 < origin[0] + 512
                    && x * 128 + 128 > origin[0]
                    && y * 128 < origin[1] + 512
                    && y * 128 + 128 > top
            })
            .map(|(&k, c)| (k, c.collision_revision))
            .collect();
        rev.sort_unstable_by_key(|(k, _)| *k);
        let key = (origin, sim.world.terrain.seed, rev);
        self.pending |= self.key.as_ref() != Some(&key);
        self.rear_pending |= self.pending;
        self.skin_pending |= self.pending;
        if self.pending {
            self.heights = std::array::from_fn(|x| {
                strata_native::terrain_profile::height(
                    &sim.world,
                    origin[0] + x as i32,
                    origin[1],
                    origin[1] + 512,
                ) as f32
            });
        }
        if self.pending || environment_changed {
            let mut bytes = vec![0u8; (STRIDE * PASSES.len() as u64) as usize];
            for (i, &jump) in PASSES.iter().enumerate() {
                let start = i * STRIDE as usize;
                bytes[start..start + 16].copy_from_slice(bytemuck::cast_slice(&[
                    origin[0],
                    origin[1],
                    sim.world.terrain.seed as i32,
                    i32::from(self.environment.valid),
                ]));
                bytes[start + 16..start + 32].copy_from_slice(bytemuck::cast_slice(&[
                    jump as f32,
                    sim.world.terrain.surface_profile().base_height as f32
                        + strata_native::terrain::SKY as f32,
                    self.environment.origin[0] as f32,
                    self.environment.origin[1] as f32,
                ]));
                bytes[start + 32..start + 2080]
                    .copy_from_slice(bytemuck::cast_slice(&self.environment.packed()));
            }
            queue.write_buffer(&self.params, 0, &bytes);
            self.key = Some(key);
        }
    }
    pub fn encode(&mut self, e: &mut wgpu::CommandEncoder) {
        if self.pending {
            for i in 0..PASSES.len() {
                let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("cached platform depth"),
                    timestamp_writes: None,
                });
                p.set_pipeline(&self.pipelines[usize::from(i > 0)]);
                p.set_bind_group(0, &self.bind[i], &[]);
                p.set_bind_group(1, &self.materials.bind, &[]);
                p.dispatch_workgroups(64, 64, 1);
            }
            self.pending = false;
            self.contour_builds += 1;
        }
        if self.skin_enabled && self.skin_pending {
            let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("cached stone structure skin"),
                timestamp_writes: None,
            });
            p.set_pipeline(&self.pipelines[3]);
            p.set_bind_group(0, &self.bind[PASSES.len()], &[]);
            p.set_bind_group(1, &self.materials.bind, &[]);
            p.dispatch_workgroups(64, 64, 1);
            drop(p);
            self.normal_pending = true;
            self.skin_pending = false;
            self.skin_builds += 1;
        }
        if self.skin_enabled && self.normal_enabled && self.normal_pending {
            self.normal.encode(e);
            self.normal_pending = false;
            self.normal_builds += 1;
        }
        if self.rear_enabled && self.rear_pending {
            {
                let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rear scalar height"),
                    timestamp_writes: None,
                });
                p.set_pipeline(&self.pipelines[2]);
                p.set_bind_group(0, &self.bind[PASSES.len()], &[]);
                p.set_bind_group(1, &self.materials.bind, &[]);
                p.dispatch_workgroups(64, 64, 1);
            }
            self.rear.encode(e);
            self.rear_pending = false;
            self.rear_builds += 1;
        }
    }
}
