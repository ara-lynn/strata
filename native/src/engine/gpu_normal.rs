//! Cached normal map from RGBA height/albedo. No material IDs or game palettes.
use wgpu::util::DeviceExt;
use wgpu::*;
/// RGB zero marks invalid samples; alpha contains height. Encode only when height changes.
pub struct GpuNormal {
    pub field: Texture,
    bind: BindGroup,
    pipeline: ComputePipeline,
    size: [u32; 2],
}
impl GpuNormal {
    pub fn new(device: &Device, source: &Texture, strength: f32) -> Self {
        let size = [source.width(), source.height()];
        let texture = |label| {
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::COPY_DST
                    | TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let field = texture("cached surface normal and bevel weight");
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("height to surface normal"),
            source: ShaderSource::Wgsl(include_str!("height-normal.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("surface normal cache"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba8Unorm,
                        view_dimension: TextureViewDimension::D2,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cached surface normal"),
            layout: Some(&pl),
            module: &shader,
            entry_point: Some("height_normal"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("normal map strength"),
            contents: bytemuck::cast_slice(&[strength, 0.0, 0.0, 0.0]),
            usage: BufferUsages::UNIFORM,
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: Some("height to normal"),
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(
                        &source.create_view(&Default::default()),
                    ),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&field.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: params.as_entire_binding(),
                },
            ],
        });
        Self {
            field,
            bind,
            pipeline,
            size,
        }
    }
    pub fn encode(&self, encoder: &mut CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("cached height normals"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.dispatch_workgroups(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
    }
}
