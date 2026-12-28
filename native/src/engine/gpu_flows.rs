//! Cached world-locked field, shared by GPU medium adapters. No solver step here.
use super::{
    flow_tiles::{FlowTiles, ROWS},
    flows::Flows,
};
use std::num::NonZeroU64;
pub struct GpuFlows {
    pub texture: wgpu::Texture,
    table: wgpu::Buffer,
    params: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bind: [wgpu::BindGroup; 2],
    tiles: FlowTiles,
    baked_origin: Option<[i32; 2]>,
    revision: Option<u64>,
    next_origin: [i32; 2],
    next_revision: u64,
    pending: usize,
    rectangles: [[i32; 4]; 2],
    pub active: bool,
    pub dispatches: u64,
}
impl GpuFlows {
    pub fn new(device: &wgpu::Device) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("world-locked local flow"),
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
            label: Some("local flow kernels and bins"),
            size: ROWS as u64 * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("local flow window"),
            size: 512,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("local flow bake"),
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
            label: Some("analytical local flow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("flow.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("bake local flow"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("bake"),
            compilation_options: Default::default(),
            cache: None,
        });
        let view = texture.create_view(&Default::default());
        let bind = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("local flow bake"),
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
            tiles: Default::default(),
            baked_origin: None,
            revision: None,
            next_origin: [0; 2],
            next_revision: 0,
            pending: 0,
            rectangles: [[0; 4]; 2],
            active: false,
            dispatches: 0,
        }
    }
    pub fn reset(&mut self) {
        self.tiles.invalidate();
        self.baked_origin = None;
        self.revision = None;
        self.pending = 0;
        self.active = false;
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, flows: &Flows, origin: [i32; 2]) {
        let table_changed = self.tiles.prepare(flows, origin);
        self.active = self.tiles.active;
        self.next_origin = origin;
        self.next_revision = flows.revision();
        if !self.active {
            self.pending = 0;
            self.baked_origin = None;
            self.revision = Some(flows.revision());
            return;
        }
        if table_changed {
            queue.write_buffer(&self.table, 0, bytemuck::cast_slice(&self.tiles.table));
        }
        let full = self.revision != Some(flows.revision()) || self.baked_origin.is_none();
        (self.rectangles, self.pending) =
            super::flow_tiles::exposed_rects(self.baked_origin, origin, full);
        for (i, rect) in self.rectangles.iter().take(self.pending).enumerate() {
            queue.write_buffer(
                &self.params,
                i as u64 * 256,
                bytemuck::cast_slice(&[
                    origin[0],
                    origin[1],
                    rect[0],
                    rect[1],
                    self.tiles.origin[0],
                    self.tiles.origin[1],
                    rect[2],
                    rect[3],
                ]),
            );
        }
    }
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if self.pending == 0 {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cached local flow"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        for (i, rect) in self.rectangles.iter().take(self.pending).enumerate() {
            pass.set_bind_group(0, &self.bind[i], &[]);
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
