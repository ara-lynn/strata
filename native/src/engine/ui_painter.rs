//! Small wgpu 31 backend. UI meshes share the scene device/queue; no second GPU or readback.
use bytemuck::{Pod, Zeroable};
use egui::{ClippedPrimitive, TextureId};
use std::{collections::HashMap, ops::Range};
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
}
struct Image {
    texture: Texture,
    bind: BindGroup,
}
struct Draw {
    texture: TextureId,
    indices: Range<u32>,
    base: i32,
    clip: [u32; 4],
}
pub struct Painter {
    pipeline: RenderPipeline,
    screen: Buffer,
    screen_bind: BindGroup,
    image_layout: BindGroupLayout,
    images: HashMap<TextureId, Image>,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    draws: Vec<Draw>,
    vertex: Buffer,
    index: Buffer,
    vertex_capacity: usize,
    index_capacity: usize,
    free: Vec<TextureId>,
    srgb: bool,
}
fn buffer(device: &Device, name: &str, size: usize, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(name),
        size: size as u64,
        usage: usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
impl Painter {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("egui wgpu31"),
            source: ShaderSource::Wgsl(include_str!("ui_painter.wgsl").into()),
        });
        let screen_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("egui screen"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let image_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("egui image"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("egui layout"),
            bind_group_layouts: &[Some(&screen_layout), Some(&image_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("egui native resolution"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 20,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Unorm8x4],
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let screen = buffer(device, "egui screen", 16, BufferUsages::UNIFORM);
        let screen_bind = device.create_bind_group(&BindGroupDescriptor {
            label: Some("egui screen"),
            layout: &screen_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            screen,
            screen_bind,
            image_layout,
            images: HashMap::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            draws: Vec::new(),
            vertex: buffer(device, "egui vertices", 4096, BufferUsages::VERTEX),
            index: buffer(device, "egui indices", 4096, BufferUsages::INDEX),
            vertex_capacity: 4096,
            index_capacity: 4096,
            free: Vec::new(),
            srgb: matches!(
                format,
                TextureFormat::Bgra8UnormSrgb | TextureFormat::Rgba8UnormSrgb
            ),
        }
    }
    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        size: [u32; 2],
        dpi: f32,
        mut textures: egui::TexturesDelta,
        meshes: Vec<ClippedPrimitive>,
    ) {
        for id in self.free.drain(..) {
            self.images.remove(&id);
        }
        for (id, deltas) in std::mem::take(&mut textures.set) {
            for delta in deltas {
                let [w, h] = delta.image.resolution();
                if delta.pos.is_none() {
                    let texture = device.create_texture(&TextureDescriptor {
                        label: Some("egui atlas"),
                        size: Extent3d {
                            width: w as u32,
                            height: h as u32,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format: TextureFormat::Rgba8Unorm,
                        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    });
                    let nearest = delta.options.magnification == egui::TextureFilter::Nearest;
                    let sampler = device.create_sampler(&SamplerDescriptor {
                        mag_filter: if nearest {
                            FilterMode::Nearest
                        } else {
                            FilterMode::Linear
                        },
                        min_filter: if nearest {
                            FilterMode::Nearest
                        } else {
                            FilterMode::Linear
                        },
                        ..Default::default()
                    });
                    let bind = device.create_bind_group(&BindGroupDescriptor {
                        label: Some("egui image"),
                        layout: &self.image_layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(
                                    &texture.create_view(&Default::default()),
                                ),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::Sampler(&sampler),
                            },
                        ],
                    });
                    self.images.insert(id, Image { texture, bind });
                }
                if let Some(image) = self.images.get(&id) {
                    let egui::ImageData::Color(pixels) = &delta.image;
                    let data: Vec<u8> = pixels.pixels().iter().flat_map(|c| c.to_array()).collect();
                    let at = delta.pos.unwrap_or([0, 0]);
                    queue.write_texture(
                        TexelCopyTextureInfo {
                            texture: &image.texture,
                            mip_level: 0,
                            origin: Origin3d {
                                x: at[0] as u32,
                                y: at[1] as u32,
                                z: 0,
                            },
                            aspect: TextureAspect::All,
                        },
                        &data,
                        TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(w as u32 * 4),
                            rows_per_image: None,
                        },
                        Extent3d {
                            width: w as u32,
                            height: h as u32,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
        self.free = std::mem::take(&mut textures.free).into_iter().collect();
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        for primitive in meshes {
            let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                continue;
            };
            let start = self.indices.len() as u32;
            let base = self.vertices.len() as i32;
            self.vertices.extend(mesh.vertices.iter().map(|v| Vertex {
                position: [v.pos.x, v.pos.y],
                uv: [v.uv.x, v.uv.y],
                color: v.color.to_array(),
            }));
            self.indices.extend_from_slice(&mesh.indices);
            let min = (primitive.clip_rect.min.to_vec2() * dpi).floor();
            let max = (primitive.clip_rect.max.to_vec2() * dpi).ceil();
            let x = (min.x.max(0.0) as u32).min(size[0]);
            let y = (min.y.max(0.0) as u32).min(size[1]);
            let right = (max.x.max(0.0) as u32).min(size[0]);
            let bottom = (max.y.max(0.0) as u32).min(size[1]);
            if right > x && bottom > y {
                self.draws.push(Draw {
                    texture: mesh.texture_id,
                    indices: start..self.indices.len() as u32,
                    base,
                    clip: [x, y, right - x, bottom - y],
                });
            }
        }
        let vb = self.vertices.len() * 20;
        let ib = self.indices.len() * 4;
        if vb > self.vertex_capacity {
            self.vertex_capacity = vb.next_power_of_two();
            self.vertex = buffer(
                device,
                "egui vertices",
                self.vertex_capacity,
                BufferUsages::VERTEX,
            );
        }
        if ib > self.index_capacity {
            self.index_capacity = ib.next_power_of_two();
            self.index = buffer(
                device,
                "egui indices",
                self.index_capacity,
                BufferUsages::INDEX,
            );
        }
        if vb > 0 {
            queue.write_buffer(&self.vertex, 0, bytemuck::cast_slice(&self.vertices));
        }
        if ib > 0 {
            queue.write_buffer(&self.index, 0, bytemuck::cast_slice(&self.indices));
        }
        queue.write_buffer(
            &self.screen,
            0,
            bytemuck::cast_slice(&[
                size[0] as f32 / dpi,
                size[1] as f32 / dpi,
                f32::from(u8::from(self.srgb)),
                0.0,
            ]),
        );
    }
    pub fn draw(&self, encoder: &mut CommandEncoder, target: &TextureView) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("egui editor overlay"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.screen_bind, &[]);
        pass.set_vertex_buffer(0, self.vertex.slice(..));
        pass.set_index_buffer(self.index.slice(..), IndexFormat::Uint32);
        for draw in &self.draws {
            if let Some(image) = self.images.get(&draw.texture) {
                pass.set_bind_group(1, &image.bind, &[]);
                let [x, y, w, h] = draw.clip;
                pass.set_scissor_rect(x, y, w, h);
                pass.draw_indexed(draw.indices.clone(), draw.base, 0..1);
            }
        }
    }
}
