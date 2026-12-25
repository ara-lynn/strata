//! Scene-resolution, visibility-masked HDR glow. Native UI is composited afterwards.
use wgpu::util::DeviceExt;
pub struct Bloom {
    pub emission: wgpu::TextureView,
    pub result: wgpu::TextureView,
    scratch: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    bind: [wgpu::BindGroup; 2],
    pub active: bool,
}
impl Bloom {
    pub fn new(device: &wgpu::Device) -> Self {
        let texture = |label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: 400,
                        height: 300,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let emission = texture("visible emission and glow blockers");
        let scratch = texture("horizontal glow");
        let result = texture("occlusion-aware glow");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("masked glow blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("bloom.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glow separable blur"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bind = std::array::from_fn(|i| {
            let data = if i == 0 {
                [1i32, 0, 400, 300]
            } else {
                [0, 1, 400, 300]
            };
            let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("glow blur axis"),
                contents: bytemuck::cast_slice(&data),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glow blur inputs"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(if i == 0 {
                            &emission
                        } else {
                            &scratch
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: params.as_entire_binding(),
                    },
                ],
            })
        });
        Self {
            emission,
            scratch,
            result,
            pipeline,
            bind,
            active: false,
        }
    }
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.active {
            return;
        }
        for (i, target) in [&self.scratch, &self.result].into_iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("visible glow blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind[i], &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
