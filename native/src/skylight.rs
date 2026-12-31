//! Geometry-dependent sunlight is recomputed only after terrain edits or camera-tile changes.
use strata_native::simulation::Simulation;
type SkyKey = ([i32; 2], u32, Vec<(strata_native::world::Key, [u64; 16])>);
pub struct GpuSky {
    materials: crate::material_gpu::GpuCatalog,
    pub field: wgpu::Texture,
    pub params: wgpu::Buffer,
    profile: wgpu::Buffer,
    bind: Vec<wgpu::BindGroup>,
    pipelines: Vec<wgpu::ComputePipeline>,
    key: Option<SkyKey>,
    pending: bool,
    debug: bool,
}
impl GpuSky {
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
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
            })
        };
        let direct = texture("skylight direct transmission");
        let scratch = texture("skylight horizontal diffusion");
        let field = texture("skylight cached illumination");
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skylight origin and sun"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let profile = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky surface profile"),
            size: 2048,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skylight compute layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cached atmospheric sunlight"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    strata_native::catalog::get().shader_constants(),
                    include_str!("skylight.wgsl")
                )
                .into(),
            ),
        });
        let materials = crate::material_gpu::GpuCatalog::new(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skylight pipeline"),
            bind_group_layouts: &[Some(&layout), Some(&materials.layout)],
            immediate_size: 0,
        });
        let pipelines = ["columns", "horizontal", "vertical"]
            .into_iter()
            .map(|entry| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();
        let bind = [(&field, &direct), (&direct, &scratch), (&scratch, &field)]
            .into_iter()
            .map(|(input, output)| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("skylight stage"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: profile.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(
                                &terrain.create_view(&Default::default()),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: tags.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(
                                &input.create_view(&Default::default()),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(
                                &output.create_view(&Default::default()),
                            ),
                        },
                    ],
                })
            })
            .collect();
        Self {
            materials,
            field,
            params,
            profile,
            bind,
            pipelines,
            key: None,
            pending: true,
            debug: std::env::args().any(|a| a == "--skylight-debug"),
        }
    }
    pub fn reset(&mut self) {
        self.key = None;
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, sim: &Simulation) {
        if self.materials.refresh(queue) {
            self.key = None;
        }
        let origin = [
            (sim.camera[0] as i32).div_euclid(16) * 16 - 96,
            (sim.camera[1] as i32).div_euclid(16) * 16 - 48,
        ];
        let mut revisions = Vec::new();
        for (&(x, y), c) in &sim.world.chunks {
            if x * 128 > origin[0] + 640
                || x * 128 + 128 < origin[0] - 128
                || y * 128 > origin[1] + 512
                || y * 128 + 128 < origin[1] - 512
            {
                continue;
            }
            revisions.push(((x, y), c.collision_revision));
        }
        revisions.sort_unstable_by_key(|(key, _)| *key);
        let key = (origin, sim.world.terrain.seed, revisions);
        self.pending |= self.key.as_ref() != Some(&key);
        if self.pending {
            let heights: Vec<f32> = (0..512)
                .map(|x| sim.world.terrain.surface(origin[0] + x) as f32)
                .collect();
            queue.write_buffer(&self.profile, 0, bytemuck::cast_slice(&heights));
            self.key = Some(key);
        }
        let mut bytes = Vec::with_capacity(32);
        bytes.extend_from_slice(bytemuck::cast_slice(&[origin[0], origin[1], 0, 0]));
        bytes.extend_from_slice(bytemuck::cast_slice(&[
            if sim.night { 0.035f32 } else { 1.0 },
            0.25,
            0.0,
            if self.debug { 1.0 } else { 0.0 },
        ]));
        queue.write_buffer(&self.params, 0, &bytes);
    }
    pub fn encode(&mut self, e: &mut wgpu::CommandEncoder) {
        if !self.pending {
            return;
        }
        for i in 0..3 {
            let mut p = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("cached skylight"),
                timestamp_writes: None,
            });
            p.set_pipeline(&self.pipelines[i]);
            p.set_bind_group(0, &self.bind[i], &[]);
            p.set_bind_group(1, &self.materials.bind, &[]);
            if i == 0 {
                p.dispatch_workgroups(8, 1, 1);
            } else {
                p.dispatch_workgroups(64, 64, 1);
            }
        }
        self.pending = false;
    }
}
