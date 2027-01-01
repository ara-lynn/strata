//! Mask-aware scalar relief smoothing. No world layout, material IDs or game palettes.
use wgpu::util::DeviceExt;
use wgpu::*;
/// Invalid cells use a sentinel below -1e10; filtering retains the exact mask.
/// The caller writes `field`, then calls encode once after geometry changes.
pub struct GpuRelief {
    pub field: Texture,
    binds: [BindGroup; 2],
    pipeline: ComputePipeline,
    size: [u32; 2],
}
impl GpuRelief {
    pub fn new(device: &Device, size: [u32; 2]) -> Self {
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
                format: TextureFormat::R32Float,
                usage: TextureUsages::COPY_DST
                    | TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let field = texture("masked relief height");
        let scratch = texture("relief separable scratch");
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("masked scalar relief filter"),
            source: ShaderSource::Wgsl(include_str!("relief-filter.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("scalar relief filter"),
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
                        format: TextureFormat::R32Float,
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
            label: Some("separable masked height"),
            layout: Some(&pl),
            module: &shader,
            entry_point: Some("smooth_height"),
            compilation_options: Default::default(),
            cache: None,
        });
        let views = [
            field.create_view(&Default::default()),
            scratch.create_view(&Default::default()),
        ];
        let binds = std::array::from_fn(|i| {
            let axis = if i == 0 {
                [1i32, 0, size[0] as i32, size[1] as i32]
            } else {
                [0, 1, size[0] as i32, size[1] as i32]
            };
            let params = device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("height filter axis"),
                contents: bytemuck::cast_slice(&axis),
                usage: BufferUsages::UNIFORM,
            });
            device.create_bind_group(&BindGroupDescriptor {
                label: Some("relief axis"),
                layout: &layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&views[i]),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&views[1 - i]),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: params.as_entire_binding(),
                    },
                ],
            })
        });
        Self {
            field,
            binds,
            pipeline,
            size,
        }
    }
    pub fn encode(&self, encoder: &mut CommandEncoder) {
        for bind in &self.binds {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("cached masked relief"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.dispatch_workgroups(self.size[0].div_ceil(8), self.size[1].div_ceil(8), 1);
        }
    }
}
