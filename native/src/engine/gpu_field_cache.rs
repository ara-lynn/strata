//! Cached world-locked field, shared by GPU medium adapters. No solver step here.
use std::num::NonZeroU64;
pub struct CacheUpdate<'a> {
    pub table: Option<&'a [[f32; 8]]>,
    pub bins: [i32; 2],
    pub origin: [i32; 2],
    pub revision: u64,
    pub active: bool,
}
pub struct GpuFieldCache {
    pub texture: wgpu::Texture,
    table: wgpu::Buffer,
    params: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bind: [wgpu::BindGroup; 2],
    baked_origin: Option<[i32; 2]>,
    revision: Option<u64>,
    next_origin: [i32; 2],
    next_revision: u64,
    pending: usize,
    rectangles: [[i32; 4]; 2],
    pub active: bool,
    pub dispatches: u64,
    pub uploaded_bytes: u64,
    pub baked_texels: u64,
}
impl GpuFieldCache {
    pub fn new(device: &wgpu::Device, shader: &str, rows: usize, label: &'static str) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let table = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("field kernels and bins"),
            size: rows as u64 * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("field window"),
            size: 512,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("field bake"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba32Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(32),
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("analytical field"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("bake field"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("bake"),
            compilation_options: Default::default(),
            cache: None,
        });
        let view = texture.create_view(&Default::default());
        let bind = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("field bake"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: table.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &params,
                            offset: i as u64 * 256,
                            size: NonZeroU64::new(32),
                        }),
                    },
                ],
            })
        });
        Self {
            texture,
            table,
            params,
            pipeline,
            bind,
            baked_origin: None,
            revision: None,
            next_origin: [0; 2],
            next_revision: 0,
            pending: 0,
            rectangles: [[0; 4]; 2],
            active: false,
            dispatches: 0,
            uploaded_bytes: 0,
            baked_texels: 0,
        }
    }
    pub fn reset(&mut self) {
        self.baked_origin = None;
        self.revision = None;
        self.pending = 0;
        self.active = false;
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, update: CacheUpdate<'_>) {
        let CacheUpdate {
            table,
            bins,
            origin,
            revision,
            active,
        } = update;
        self.active = active;
        self.next_origin = origin;
        self.next_revision = revision;
        if !self.active {
            self.pending = 0;
            self.baked_origin = None;
            self.revision = Some(revision);
            return;
        }
        if let Some(table) = table {
            queue.write_buffer(&self.table, 0, bytemuck::cast_slice(table));
            self.uploaded_bytes += std::mem::size_of_val(table) as u64;
        }
        let full = self.revision != Some(revision) || self.baked_origin.is_none();
        (self.rectangles, self.pending) =
            super::flow_tiles::exposed_rects(self.baked_origin, origin, full);
        for (i, rect) in self.rectangles.iter().take(self.pending).enumerate() {
            self.uploaded_bytes += 32;
            queue.write_buffer(
                &self.params,
                i as u64 * 256,
                bytemuck::cast_slice(&[
                    origin[0], origin[1], rect[0], rect[1], bins[0], bins[1], rect[2], rect[3],
                ]),
            );
        }
    }
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if self.pending == 0 {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cached field"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        for (i, rect) in self.rectangles.iter().take(self.pending).enumerate() {
            pass.set_bind_group(0, &self.bind[i], &[]);
            self.baked_texels += rect[2] as u64 * rect[3] as u64;
            pass.dispatch_workgroups(
                (rect[2] as u32).div_ceil(8),
                (rect[3] as u32).div_ceil(8),
                1,
            );
        }
        self.dispatches += self.pending as u64;
        self.pending = 0;
        self.baked_origin = Some(self.next_origin);
        self.revision = Some(self.next_revision);
    }
}
