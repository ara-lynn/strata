use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use std::{collections::HashMap, sync::Arc};
use strata_native::weapons::Weapon;
use strata_native::{
    simulation::Simulation,
    terrain::{AREA, CHUNK},
    world::Key,
};
use wgpu::util::DeviceExt;
use winit::window::Window;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    camera: [f32; 4],
    player: [f32; 4],
    aim: [f32; 4],
    hud: [f32; 4],
    motion: [f32; 4],
    actor: [f32; 4],
    grab: [f32; 4],
    fog_forest: [f32; 4],
    fog_caves: [f32; 4],
    fog_front: [f32; 4],
    fx: [f32; 4],
    enemy_info: [f32; 4],
    enemies: [RenderParticle; 128],
    far_tags: [[i32; 4]; 64],
    enemy_velocity: [[f32; 4]; 128],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RenderParticle {
    data: [f32; 4],
    motion: [f32; 4],
}
impl RenderParticle {
    fn new(data: [f32; 4], velocity: [f32; 2]) -> Self {
        Self {
            data,
            motion: [velocity[0], velocity[1], 0.0, 0.0],
        }
    }
}
pub struct Renderer {
    materials: crate::material_gpu::GpuCatalog,
    emissive_terrain: std::collections::HashSet<strata_native::world::Key>,
    emissive_materials: [bool; 256],
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: Option<wgpu::Surface<'static>>,
    pub config: wgpu::SurfaceConfiguration,
    pub adapter_name: String,
    pub environment: crate::environment::GpuEnvironment,
    pub far_layer: crate::far_layer::FarLayer,
    sky: crate::skylight::GpuSky,
    pub surface_relief: crate::surface::GpuSurface,
    house_texture: wgpu::Texture,
    house_uniform: wgpu::Buffer,
    light_uniform: wgpu::Buffer,
    house_revisions: Vec<(i32, i32, u64)>,
    body_buffer: wgpu::Buffer,
    body_pixels: wgpu::Buffer,
    body_cache: strata_native::body_cache::BodyPixelCache,
    bodies: Vec<strata_native::physics::BodyInstance>,
    pub(crate) body_preparations: u64,
    body_tiles: strata_native::body_tiles::BodyTiles,
    pipeline: wgpu::RenderPipeline,
    bloom: crate::bloom::Bloom,
    pub(crate) disable_bloom: bool,
    last_fire_tick: Option<u64>,
    particles: wgpu::RenderPipeline,
    splashes: wgpu::RenderPipeline,
    upscale: wgpu::RenderPipeline,
    upscale_bind: wgpu::BindGroup,
    output_size: wgpu::Buffer,
    post_params: wgpu::Buffer,
    pub(crate) disable_motion_blur: bool,
    pub(crate) disable_shockwaves: bool,
    pub(crate) disable_air_wakes: bool,
    pub(crate) debug_water_coverage: bool,
    pub(crate) disable_water_refraction: bool,
    pub ui: crate::editor_ui::UiRenderer,
    pub ui_visible: bool,
    pub editor_gui: Option<crate::egui_painter::Painter>,
    pub modern_ui_active: bool,
    pub editor_scene_visible: bool,
    pub editor_light: bool,
    pub editor_far: bool,
    pub editor_far_editing: bool,
    pub reference_objects: bool,
    pub reference_shading: bool,
    pub(crate) reference_player_shadows: bool,
    pub(crate) reference_cave_relief: bool,
    pub(crate) reference_stone_texture: bool,
    virtual_view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    grain_buffer: wgpu::Buffer,
    atlas: wgpu::Texture,
    slots: HashMap<Key, Key>,
    upload: Vec<u32>,
    atlas_cache: HashMap<Key, Vec<u32>>,
    pub(crate) terrain_upload_bytes: u64,
    visible: Vec<[f32; 4]>,
    particle_upload: Vec<RenderParticle>,
    gpu_grain_offset: usize,
    actor_animation: strata_native::actor::Animation,
    actor_buffer: wgpu::Buffer,
}
impl Renderer {
    fn material_emission_mask() -> [bool; 256] {
        let catalog = strata_native::catalog::get();
        std::array::from_fn(|id| {
            id != 0
                && catalog.contains(id as u8)
                && !catalog.is_water(id as u8)
                && catalog.definition(id as u8).glow.intensity > 0.0
        })
    }
    pub fn reload_actor_atlas(&self, pixels: &[u32]) {
        self.queue
            .write_buffer(&self.actor_buffer, 0, bytemuck::cast_slice(pixels));
    }
    pub async fn new(window: Option<Arc<Window>>) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = window
            .as_ref()
            .map(|w| instance.create_surface(w.clone()))
            .transpose()?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: surface.as_ref(),
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .context("No compatible GPU")?;
        let info = adapter.get_info();
        let adapter_name = format!("{} · {:?}", info.name, info.backend);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("STRATA native GPU"),
                ..Default::default()
            })
            .await?;
        let config = if let Some(s) = &surface {
            let size = window.as_ref().unwrap().inner_size();
            let mut c = s
                .get_default_config(&adapter, size.width.max(1), size.height.max(1))
                .context("Unsupported surface")?;
            c.format = s
                .get_capabilities(&adapter)
                .formats
                .into_iter()
                .find(|f| {
                    matches!(
                        f,
                        wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                    )
                })
                .unwrap_or(c.format);
            c.present_mode = wgpu::PresentMode::AutoVsync;
            c.desired_maximum_frame_latency = 2;
            s.configure(&device, &c);
            c
        } else {
            wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                width: 800,
                height: 600,
                present_mode: wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Auto,
                view_formats: vec![],
                color_space: wgpu::SurfaceColorSpace::Auto,
            }
        };
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("8x8 resident chunk atlas"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let far_layer = crate::far_layer::FarLayer::new(&device);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame parameters"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let body_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("visible rigid body instances"),
            size: (strata_native::physics::MAX_BODIES
                * std::mem::size_of::<strata_native::physics::BodyInstance>())
                as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let body_pixels = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rigid fragment material rasters"),
            size: (strata_native::body_tiles::GPU_WORDS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let environment =
            crate::environment::GpuEnvironment::new(&device, &atlas, &body_buffer, &body_pixels);
        let water = &environment.water;
        let gas = &environment.gas;
        let sky = crate::skylight::GpuSky::new(&device, &atlas, &water.tags);
        let surface_relief = crate::surface::GpuSurface::new(&device, &atlas, &water.tags);
        let grain_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("visible debris instances"),
            size: 65536 * 32,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let actor_pixels = strata_native::game_data::live();
        let actor = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("game actor atlas"),
            contents: bytemuck::cast_slice(&actor_pixels.atlas),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let house_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("building structure, rear wall, facade, doors"),
            size: wgpu::Extent3d {
                width: 192,
                height: 128,
                depth_or_array_layers: 8,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
        });
        let house_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("building placement and occupancy"),
            size: 256,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let light_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("point light sources"),
            size: (4 + 16 * 12) * 4,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 19,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 18,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 22,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 21,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 20,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 16,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 17,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(2080),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 15,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(48),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 22,
                    resource: wgpu::BindingResource::TextureView(
                        &surface_relief.normal.field.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 21,
                    resource: wgpu::BindingResource::TextureView(
                        &surface_relief.skin.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 20,
                    resource: wgpu::BindingResource::TextureView(
                        &surface_relief.rear.field.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 19,
                    resource: environment.water.hydro.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 18,
                    resource: wgpu::BindingResource::TextureView(
                        &far_layer.atlas.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: wgpu::BindingResource::TextureView(
                        &surface_relief.field.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 17,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &surface_relief.params,
                        offset: 0,
                        size: std::num::NonZeroU64::new(2080),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(
                        &sky.field.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: sky.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: light_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(
                        &house_texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: house_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: actor.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: gas.field.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &gas.params,
                        offset: crate::gas::PHASE_STRIDE,
                        size: std::num::NonZeroU64::new(48),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: body_pixels.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &atlas.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: grain_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: water.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: water.tags.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: body_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: water.dynamic_mask.as_entire_binding(),
                },
            ],
        });
        let materials = crate::material_gpu::GpuCatalog::new(&device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&materials.layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("native pixel world"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}\n{}\n{}\n{}",
                    strata_native::catalog::get().shader_constants(),
                    include_str!("body-common.wgsl"),
                    include_str!("rock.wgsl"),
                    include_str!("cloud.wgsl"),
                    include_str!("background.wgsl"),
                    include_str!("engine/light-profile.wgsl"),
                    include_str!("render.wgsl")
                )
                .into(),
            ),
        });
        let make = |label, vertex, fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: config.format,
                            blend: if fragment == "particle_fragment" {
                                Some(wgpu::BlendState::ALPHA_BLENDING)
                            } else {
                                None
                            },
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba16Float,
                            blend: if fragment == "particle_fragment" {
                                Some(wgpu::BlendState {
                                    color: wgpu::BlendComponent::REPLACE,
                                    alpha: wgpu::BlendComponent {
                                        src_factor: wgpu::BlendFactor::One,
                                        dst_factor: wgpu::BlendFactor::One,
                                        operation: wgpu::BlendOperation::Max,
                                    },
                                })
                            } else {
                                None
                            },
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make("terrain and lighting", "vertex", "fragment");
        let particles = make("pixel debris", "particle_vertex", "particle_fragment");
        let splashes = make("water impact spray", "splash_vertex", "particle_fragment");
        // Shade exactly 400×300 pixels, regardless of Retina/fullscreen window size.
        let virtual_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("400x300 virtual framebuffer"),
            size: wgpu::Extent3d {
                width: 400,
                height: 300,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: config.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let virtual_view = virtual_texture.create_view(&Default::default());
        let bloom = crate::bloom::Bloom::new(&device);
        let output_size = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("presentation size"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nearest pixel presentation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
        });
        let upscale = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("integer upscale"),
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
                    format: config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let post_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shockwaves and protected HUD"),
            size: (168 * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let upscale_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("presentation"),
            layout: &upscale.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&virtual_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output_size.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom.result),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: post_params.as_entire_binding(),
                },
            ],
        });
        queue.write_buffer(
            &output_size,
            0,
            bytemuck::cast_slice(&[
                config.width as f32,
                config.height as f32,
                0.0,
                0.0,
                0.0,
                0.0,
                config.width as f32,
                config.height as f32,
            ]),
        );
        let ui = crate::editor_ui::UiRenderer::new(&device, &queue, config.format);
        Ok(Self {
            materials,
            particle_upload: Vec::with_capacity(65536),
            gpu_grain_offset: 0,
            ui,
            ui_visible: false,
            editor_gui: None,
            modern_ui_active: false,
            editor_scene_visible: true,
            editor_light: false,
            editor_far: false,
            editor_far_editing: false,
            reference_objects: false,
            reference_shading: false,
            reference_player_shadows: false,
            reference_cave_relief: false,
            reference_stone_texture: std::env::args().any(|a| a == "--reference-stone-texture"),
            device,
            queue,
            surface,
            config,
            adapter_name,
            environment,
            sky,
            surface_relief,
            actor_animation: Default::default(),
            actor_buffer: actor,
            house_texture,
            house_uniform,
            light_uniform,
            house_revisions: Vec::new(),
            body_buffer,
            body_pixels,
            body_cache: Default::default(),
            bodies: Vec::new(),
            body_preparations: 0,
            far_layer,
            body_tiles: Default::default(),
            pipeline,
            bloom,
            disable_bloom: false,
            emissive_terrain: Default::default(),
            emissive_materials: Self::material_emission_mask(),
            last_fire_tick: None,
            particles,
            splashes,
            upscale,
            upscale_bind,
            output_size,
            post_params,
            disable_motion_blur: false,
            disable_shockwaves: false,
            disable_air_wakes: false,
            debug_water_coverage: false,
            disable_water_refraction: false,
            virtual_view,
            bind,
            uniform,
            grain_buffer,
            atlas,
            slots: HashMap::new(),
            upload: vec![0; AREA * 4],
            atlas_cache: HashMap::new(),
            terrain_upload_bytes: 0,
            visible: Vec::with_capacity(24000),
        })
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.queue.write_buffer(
            &self.output_size,
            0,
            bytemuck::cast_slice(&[w as f32, h as f32, 0.0, 0.0, 0.0, 0.0, w as f32, h as f32]),
        );
        if let Some(s) = &self.surface {
            s.configure(&self.device, &self.config);
        }
    }
    pub fn set_viewport(&self, rect: [f32; 4]) {
        self.queue.write_buffer(
            &self.output_size,
            0,
            bytemuck::cast_slice(&[
                self.config.width as f32,
                self.config.height as f32,
                f32::from(u8::from(self.bloom.active)),
                0.0,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
            ]),
        );
    }
    pub fn set_editor_viewport(&self, rect: [f32; 4], scale: f32) {
        self.set_viewport(rect);
        self.queue
            .write_buffer(&self.output_size, 12, bytemuck::bytes_of(&scale));
    }
    pub fn reset_world(&mut self, tick: u64) {
        self.slots.clear();
        self.emissive_terrain.clear();
        self.environment.reset(&self.device, &self.queue, tick);
        self.bodies.clear();
        self.bloom.active = false;
        self.last_fire_tick = None;
        self.atlas_cache.clear();
        self.far_layer.reset();
        self.body_cache.clear();
        self.house_revisions.clear();
        self.sky.reset();
        self.surface_relief.reset();
        self.actor_animation = Default::default();
    }
    pub fn collect_environment(&mut self, sim: &mut Simulation) -> Result<()> {
        self.environment.collect(&self.device, sim)
    }
    pub fn environment_ready(&mut self, sim: &mut Simulation) -> Result<bool> {
        self.environment.ready(&self.device, sim)
    }
    fn upload_bodies(&mut self, sim: &Simulation) {
        self.body_preparations += 1;
        let camera = strata_native::camera::origin(sim.camera);
        let mut bodies = sim.physics.render_data_cached(camera, &mut self.body_cache);
        // Lantern holders stay non-emissive; their flame is a separate visible source.
        for b in &mut bodies {
            if sim.scenery.lamps.contains(&(b.meta[0] as u32)) {
                b.glow_shape[1] = 1.0;
                b.meta[2] = b.meta[2].max(10.0);
            }
        }
        for (offset, pixels) in &self.body_cache.uploads {
            self.queue.write_buffer(
                &self.body_pixels,
                (*offset * 4) as u64,
                bytemuck::cast_slice(pixels),
            );
        }
        self.body_tiles.update(&bodies, camera);
        if self.reference_objects {
            // Diagnostic oracle: give every screen tile the entire sorted list.
            self.body_tiles.words.clear();
            for _ in 0..475 {
                self.body_tiles
                    .words
                    .extend_from_slice(&[950, bodies.len() as u32]);
            }
            self.body_tiles.words.extend(0..bodies.len() as u32);
        }
        if self.reference_objects || self.reference_shading {
            for header in self.body_tiles.words[..950].as_chunks_mut::<2>().0 {
                header[1] |= 0x80000000;
            }
        }
        self.queue.write_buffer(
            &self.body_pixels,
            (strata_native::physics::MAX_BODY_PIXELS * 4) as u64,
            bytemuck::cast_slice(&self.body_tiles.words),
        );
        if !bodies.is_empty() {
            self.queue
                .write_buffer(&self.body_buffer, 0, bytemuck::cast_slice(&bodies));
        }
        self.bodies = bodies;
    }
    pub fn synchronize_environment(&mut self, sim: &mut Simulation) -> Result<()> {
        if self.materials.refresh(&self.queue) {
            self.emissive_materials = Self::material_emission_mask();
        }
        self.terrain_upload_bytes = 0;
        sim.map_metadata.far_plan.ensure(&sim.world.terrain);
        sim.grass.refresh(&sim.world, sim.camera, sim.tick);
        self.collect_environment(sim)?;
        self.upload_bodies(sim);
        let cx = (sim.camera[0] as i32).div_euclid(CHUNK);
        let cy = (sim.camera[1] as i32).div_euclid(CHUNK);
        for y in cy - 1..=cy + 3 {
            for x in cx - 1..=cx + 4 {
                let key = (x, y);
                let slot = (x.rem_euclid(8), y.rem_euclid(8));
                let changed = self.slots.get(&slot) != Some(&key);
                if let Some(chunk) = sim.world.chunks.get(&key) {
                    if !changed && !chunk.dirty {
                        continue;
                    }
                    let mut emissive = false;
                    for i in 0..AREA {
                        emissive |= self.emissive_materials[chunk.cells[i] as usize];
                        self.upload[i * 4] = chunk.cells[i] as u32;
                        self.upload[i * 4 + 1] = chunk.background[i] as u32;
                        self.upload[i * 4 + 2] = sim.world.colors.get(&key).map_or(0, |c| c[i]);
                        self.upload[i * 4 + 3] = chunk.anchors[i] as u32;
                    }
                    if emissive {
                        self.emissive_terrain.insert(key);
                    } else {
                        self.emissive_terrain.remove(&key);
                    }
                    if chunk.dirty {
                        sim.world.chunks.get_mut(&key).unwrap().dirty = false;
                    }
                } else {
                    if !changed {
                        continue;
                    }
                    self.upload.fill(0);
                }
                let cache = self
                    .atlas_cache
                    .entry(slot)
                    .or_insert_with(|| vec![0; AREA * 4]);
                let mut rect = [CHUNK as usize, CHUNK as usize, 0usize, 0usize];
                for i in 0..AREA {
                    if changed || cache[i * 4..i * 4 + 4] != self.upload[i * 4..i * 4 + 4] {
                        let x = i % CHUNK as usize;
                        let y = i / CHUNK as usize;
                        rect[0] = rect[0].min(x);
                        rect[1] = rect[1].min(y);
                        rect[2] = rect[2].max(x + 1);
                        rect[3] = rect[3].max(y + 1);
                    }
                }
                if rect[2] > rect[0] && rect[3] > rect[1] {
                    cache.copy_from_slice(&self.upload);
                    self.terrain_upload_bytes +=
                        ((rect[2] - rect[0]) * (rect[3] - rect[1]) * 16) as u64;
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.atlas,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: (slot.0 * CHUNK) as u32 + rect[0] as u32,
                                y: (slot.1 * CHUNK) as u32 + rect[1] as u32,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytemuck::cast_slice(
                            &self.upload[(rect[1] * CHUNK as usize + rect[0]) * 4..],
                        ),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(CHUNK as u32 * 16),
                            rows_per_image: Some(CHUNK as u32),
                        },
                        wgpu::Extent3d {
                            width: (rect[2] - rect[0]) as u32,
                            height: (rect[3] - rect[1]) as u32,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                self.slots.insert(slot, key);
            }
        }
        self.environment
            .synchronize(&self.device, &self.queue, sim, &self.bodies);
        Ok(())
    }
    pub fn advance_environment(&mut self, sim: &mut Simulation) -> Result<()> {
        self.synchronize_environment(sim)?;
        self.environment.advance(&self.device, &self.queue);
        Ok(())
    }
    /// Diagnostic convenience; the application advances each CPU tick explicitly.
    pub fn prepare_with_environment(
        &mut self,
        sim: &mut Simulation,
        aim: [f32; 2],
        seconds: f32,
    ) -> Result<()> {
        self.advance_environment(sim)?;
        self.prepare(sim, aim, seconds)
    }
    /// Read-only frame snapshot. Rendering cannot advance or mutate the world.
    pub fn prepare(&mut self, sim: &Simulation, aim: [f32; 2], seconds: f32) -> Result<()> {
        let camera = strata_native::camera::origin(sim.camera);
        self.surface_relief
            .enable_rear(!self.reference_cave_relief && !self.editor_light);
        self.surface_relief
            .prepare(&self.queue, sim, self.editor_light);
        self.surface_relief
            .enable_skin(!self.reference_stone_texture);
        if !self.editor_far_editing {
            self.far_layer.prepare(&self.queue, sim);
        }
        let bodies = &self.bodies;
        let mut sources = sim.effects.lights(camera);
        let budget = 16 - sources.len();
        sources.extend(
            sim.scenery
                .light_data(&sim.physics, camera)
                .into_iter()
                .take(budget),
        );
        // Merge nearby burning cells into a few visible light sources.
        let mut bins = std::collections::HashSet::new();
        for flame in &sim.fire.sources {
            if sources.len() >= 16 || bins.len() >= 4 {
                break;
            }
            let [x, y, _, heat] = flame.position;
            if heat < 0.3
                || x < camera[0] - 64.0
                || x > camera[0] + 464.0
                || y < camera[1] - 64.0
                || y > camera[1] + 364.0
            {
                continue;
            }
            if bins.insert(((x / 32.0) as i32, (y / 32.0) as i32)) {
                sources.push([x, y, 65.0, heat * 2.2, 1.0, 0.37, 0.08, 2.0]);
            }
        }
        sources.extend(
            sim.reactive_liquids
                .lights
                .iter()
                .copied()
                .take(16usize.saturating_sub(sources.len())),
        );
        let mut source_bodies = [0.0f32; 16];
        for p in &sim.physics.props {
            if sources.len() >= 16 {
                break;
            }
            if p.glow.intensity <= 0.0 || sim.scenery.lamps.contains(&p.id) {
                continue;
            }
            let t = sim.physics.scene.bodies[p.handle].translation() * strata_native::physics::PX;
            if t.x < camera[0] - 128.0
                || t.x > camera[0] + 528.0
                || t.y < camera[1] - 128.0
                || t.y > camera[1] + 428.0
            {
                continue;
            }
            let c = p.glow.gpu();
            source_bodies[sources.len()] = self
                .bodies
                .iter()
                .position(|b| b.meta[0] as u32 == p.id)
                .map_or(0.0, |i| (i + 1) as f32);
            sources.push([
                t.x,
                t.y,
                p.glow.radius * 7.0,
                p.glow.intensity,
                c[0],
                c[1],
                c[2],
                4.0,
            ]);
        }
        let fire_config = strata_native::catalog::get().fire_glow;
        if fire_config.intensity > 0.0 && !sim.fire.sources.is_empty() {
            self.last_fire_tick = Some(sim.tick);
        }
        let fire_recent = self
            .last_fire_tick
            .is_some_and(|t| sim.tick.saturating_sub(t) < 120);
        self.bloom.active = !self.disable_bloom
            && (fire_recent
                || self.environment.water.emissive_active()
                || self.emissive_terrain.iter().any(|&(x, y)| {
                    ((x * 128) as f32) < camera[0] + 400.0
                        && (x * 128 + 128) as f32 > camera[0]
                        && ((y * 128) as f32) < camera[1] + 300.0
                        && (y * 128 + 128) as f32 > camera[1]
                })
                || sim.reactive_liquids.glowing
                || self.bodies.iter().any(|b| b.glow[3] > 0.0));
        for insect in sim
            .insects
            .entities
            .iter()
            .filter(|e| e.visible(camera, 24.0))
            .filter(|e| e.appearance().intensity > 0.0)
            .take(4)
        {
            if sources.len() >= 16 {
                break;
            }
            let g = insect.appearance();
            let c = g.gpu();
            sources.push([
                insect.position[0],
                insect.position[1],
                g.radius * 5.0,
                g.intensity * insect.pulse() * 0.6,
                c[0],
                c[1],
                c[2],
                5.0,
            ]);
        }
        let mut lighting = [0.0f32; 4 + 16 * 12];
        lighting[0] = sources.len() as f32;
        for (i, source) in sources.iter().enumerate() {
            lighting[4 + i * 12..12 + i * 12].copy_from_slice(source);
            lighting[12 + i * 12..16 + i * 12].copy_from_slice(&[0.0, 0.0, source_bodies[i], 0.0]);
        }
        self.queue
            .write_buffer(&self.light_uniform, 0, bytemuck::cast_slice(&lighting));
        let mut houses = [[0.0f32; 8]; 8];
        for (index, h) in sim.buildings.houses.iter().take(8).enumerate() {
            houses[index] = [
                h.x as f32,
                h.y as f32,
                h.plan.width as f32,
                h.plan.height as f32,
                if h.plan.plane == strata_native::buildings::Plane::Background {
                    1.0
                } else {
                    0.0
                },
                if h.entered { 1.0 } else { 0.0 },
                if h.ruined { 1.0 } else { 0.0 },
                h.plan.floor as f32,
            ];
            let key = (h.x, h.y, h.revision);
            if self.house_revisions.get(index) != Some(&key) {
                let bytes = sim.buildings.texture(index);
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.house_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: index as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(192 * 4),
                        rows_per_image: Some(128),
                    },
                    wgpu::Extent3d {
                        width: 192,
                        height: 128,
                        depth_or_array_layers: 1,
                    },
                );
                if index >= self.house_revisions.len() {
                    self.house_revisions.push(key);
                } else {
                    self.house_revisions[index] = key;
                }
            }
        }
        self.queue
            .write_buffer(&self.house_uniform, 0, bytemuck::cast_slice(&houses));
        let fog = &sim.map_metadata.fog;
        let mut post = [0.0f32; 168];
        post[6] = sim.tick as f32 / 60.0;
        post[2] = f32::from(u8::from(!self.ui_visible && !self.editor_light));
        post[4] = aim[0] - camera[0];
        post[5] = aim[1] - camera[1];
        if !self.disable_shockwaves && !self.editor_light {
            for w in &sim.effects.shockwaves {
                let t = (w.age / w.duration).clamp(0.0, 1.0);
                let radius = w.radius * t;
                let x = w.position[0] - camera[0];
                let y = w.position[1] - camera[1];
                if x + radius + 16.0 < 0.0
                    || y + radius + 16.0 < 0.0
                    || x - radius - 16.0 > 400.0
                    || y - radius - 16.0 > 300.0
                {
                    continue;
                }
                let i = 8 + post[0] as usize * 8;
                post[i..i + 8].copy_from_slice(&[
                    x,
                    y,
                    radius,
                    w.strength * (1.0 - t).powi(2),
                    4.0 + radius * 0.04,
                    0.0,
                    0.0,
                    0.0,
                ]);
                post[0] += 1.0;
                if post[0] >= 8.0 {
                    break;
                }
            }
        }
        if !self.disable_air_wakes && !self.editor_light {
            use strata_native::engine::refraction::{Batch, Source};
            let profile = sim.effects.motion_air();
            let mut wakes = Batch::default();
            let camera = [camera[0].floor(), camera[1].floor()];
            for b in &self.bodies {
                if b.motion[3] <= 0.0 {
                    continue;
                }
                wakes.offer(
                    profile,
                    Source {
                        center: [b.pose[0], b.pose[1]],
                        velocity: [b.motion[0], b.motion[1]],
                        half_size: [b.shape[0] * 0.5, b.shape[1] * 0.5],
                        rotation: [b.pose[2], b.pose[3]],
                        phase: b.meta[0] * 1.73,
                    },
                    camera,
                    [400.0, 300.0],
                );
            }
            let actor_defs = &strata_native::game_data::initial().actors;
            let player_def = &actor_defs[0];
            let player_half = player_def.frame.map(|n| n as f32 * 0.5);
            wakes.offer(
                profile,
                Source {
                    center: [
                        sim.player.x + player_half[0] - player_def.draw_offset[0],
                        sim.player.y + player_half[1] - player_def.draw_offset[1],
                    ],
                    velocity: [sim.player.vx, sim.player.vy],
                    half_size: player_half,
                    rotation: [1.0, 0.0],
                    phase: 0.0,
                },
                camera,
                [400.0, 300.0],
            );
            for e in sim
                .enemies
                .entities
                .iter()
                .filter(|e| e.visible(camera, 100.0) && !e.shattered)
            {
                let def = &actor_defs[e.kind as usize + 1];
                let half = def.frame.map(|n| n as f32 * 0.5);
                wakes.offer(
                    profile,
                    Source {
                        center: [
                            e.position[0] + half[0] - def.draw_offset[0],
                            e.position[1] + e.foot_adjust() as f32 + half[1] - def.draw_offset[1],
                        ],
                        velocity: e.velocity,
                        half_size: half,
                        rotation: [1.0, 0.0],
                        phase: e.id as f32 * 2.17,
                    },
                    camera,
                    [400.0, 300.0],
                );
            }
            for shot in &sim.shots {
                wakes.offer(
                    profile,
                    Source {
                        center: [shot.x, shot.y],
                        velocity: [shot.vx, shot.vy],
                        half_size: [2.0, 2.0],
                        rotation: [1.0, 0.0],
                        phase: 0.0,
                    },
                    camera,
                    [400.0, 300.0],
                );
            }
            post[1] = wakes.count as f32;
            for (i, w) in wakes.wakes[..wakes.count].iter().enumerate() {
                let offset = 72 + i * 12;
                post[offset..offset + 12]
                    .copy_from_slice(bytemuck::cast_slice(std::slice::from_ref(w)));
            }
        }
        self.queue
            .write_buffer(&self.post_params, 0, bytemuck::cast_slice(&post));
        let mut enemy_upload = [RenderParticle::zeroed(); 128];
        let mut enemy_count = 0;
        let mut enemy_velocity = [[0.0; 4]; 128];
        for (index, enemy) in sim
            .enemies
            .entities
            .iter()
            .filter(|e| e.visible(camera, 28.0))
            .take(128)
            .enumerate()
        {
            enemy_upload[index] = RenderParticle {
                data: [
                    enemy.position[0],
                    enemy.position[1] + enemy.foot_adjust() as f32,
                    enemy.kind as u8 as f32,
                    enemy.sprite_code() as f32,
                ],
                motion: [
                    0.0,
                    (enemy.burning > 0.0) as u8 as f32,
                    enemy.hurt,
                    enemy.opacity(),
                ],
            };
            enemy_velocity[index] = [enemy.velocity[0], enemy.velocity[1], 0.0, 0.0];
            enemy_count = index + 1;
        }

        let p = Params {
            enemy_info: [
                enemy_count as f32,
                f32::from(self.environment.water.thermal_active()),
                strata_native::game_data::initial().world.thermal.solid as f32,
                0.0,
            ],
            enemies: enemy_upload,
            enemy_velocity,
            fx: [
                f32::from(u8::from(!self.disable_motion_blur && !self.editor_light)),
                self.bodies
                    .iter()
                    .filter(|b| {
                        b.motion[3] > 0.0
                            && b.motion[0].hypot(b.motion[1])
                                + b.motion[2].abs() * b.shape[0].hypot(b.shape[1]) * 0.5
                                > 60.0
                    })
                    .count() as f32,
                f32::from(u8::from(self.disable_water_refraction || self.editor_light)),
                if self.debug_water_coverage {
                    1.0
                } else if self.reference_stone_texture {
                    if self.reference_cave_relief {
                        -3.0
                    } else {
                        -2.0
                    }
                } else if self.reference_cave_relief {
                    -1.0
                } else {
                    0.0
                },
            ],
            far_tags: self.far_layer.tags,
            fog_forest: fog.forest.color_gpu(),
            fog_caves: fog.caves.color_gpu(),
            fog_front: [
                fog.forest.front.clamp(0.0, 0.95),
                fog.caves.front.clamp(0.0, 0.95),
                0.0,
                0.0,
            ],
            grab: sim
                .physics
                .grab_info()
                .map(|(id, q)| [q[0], q[1], 1.0, id as f32])
                .or_else(|| {
                    sim.physics
                        .gravity_gun_grip()
                        .map(|(id, q)| [q[0], q[1], 2.0, id as f32])
                })
                .unwrap_or([0.0; 4]),
            camera: [camera[0], camera[1], 400.0, 300.0],
            actor: [
                self.actor_animation.frame(&sim.player, sim.tool_animation) as f32,
                (strata_native::game_data::initial().actors[0].frame[0]
                    * strata_native::game_data::initial().actors[0].frames) as f32,
                if self.editor_far && self.editor_light {
                    -3.0
                } else if self.editor_light {
                    -2.0
                } else if self.ui_visible {
                    -1.0
                } else {
                    20.0
                },
                sim.facing.render_value(),
            ],
            player: [
                sim.player.x,
                sim.player.y,
                if sim.night { 1.0 } else { 0.0 },
                seconds,
            ],
            aim: [
                aim[0],
                aim[1],
                bodies.len() as f32,
                sim.buildings.houses.len().min(8) as f32,
            ],
            hud: [
                sim.hp,
                Weapon::ALL.iter().position(|&w| w == sim.weapon).unwrap() as f32,
                sim.tool_animation,
                sim.breath,
            ],
            motion: [
                sim.player.vx,
                sim.player.vy,
                f32::from(u8::from(sim.player.grounded))
                    + if self.reference_player_shadows {
                        2.0
                    } else {
                        0.0
                    },
                self.surface_relief
                    .environment
                    .sample([sim.player.x, sim.player.y + 8.0])
                    .unwrap_or_else(|| {
                        ((sim.player.y
                            - self.surface_relief.height(
                                sim.player.x,
                                sim.world.terrain.surface(sim.player.x as i32) as f32,
                            )
                            + 8.0)
                            / 24.0)
                            .clamp(0.0, 1.0)
                    }),
            ],
        };
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&p));
        self.sky.prepare(&self.queue, sim);
        self.visible.clear();
        self.visible
            .extend(sim.vegetation.pixels(camera, &sim.world));

        self.particle_upload.clear();
        self.particle_upload.extend(
            self.visible
                .drain(..)
                .map(|data| RenderParticle::new(data, [0.0; 2])),
        );
        sim.weather.write_motion_pixels(camera, |data, velocity| {
            self.particle_upload
                .push(RenderParticle::new(data, velocity))
        });
        sim.snow
            .motion_pixels(&sim.physics, camera, |data, velocity| {
                self.particle_upload
                    .push(RenderParticle::new(data, velocity))
            });
        sim.snow
            .player_pixels(&sim.player, camera, &mut self.visible);
        self.visible
            .extend(sim.grass.render_pixels(&sim.world, &sim.physics, camera));
        self.particle_upload.extend(
            self.visible
                .drain(..)
                .map(|data| RenderParticle::new(data, [0.0; 2])),
        );
        let glow_catalog = strata_native::catalog::get();
        for insect in sim
            .insects
            .entities
            .iter()
            .filter(|e| e.visible(camera, 3.0))
        {
            let g = insect.appearance();
            let rgb = ((g.color[0] as u32) << 16) | ((g.color[1] as u32) << 8) | g.color[2] as u32;
            let brightness = g.intensity * insect.pulse();
            self.bloom.active |= !self.disable_bloom && brightness > 0.0;
            self.particle_upload.push(RenderParticle {
                data: [
                    insect.position[0],
                    insect.position[1],
                    (if insect.kind == strata_native::insects::Kind::Fly {
                        58.0
                    } else {
                        59.0
                    }) + if insect.burning > 0.0 { 2.0 } else { 0.0 },
                    rgb as f32,
                ],
                motion: [
                    insect.velocity[0],
                    insect.velocity[1],
                    brightness,
                    g.radius + ((insect.age * 24.0 + insect.id as f32).floor() % 2.0) * 32.0,
                ],
            });
        }

        for thread in sim
            .enemies
            .entities
            .iter()
            .filter(|e| e.visible(camera, 64.0))
            .filter_map(|e| e.thread.as_ref())
        {
            for point in thread.pixels() {
                self.particle_upload.push(RenderParticle::new(
                    [point[0], point[1], 63.0, 0.0],
                    [0.0; 2],
                ));
            }
        }
        for e in sim.enemies.entities.iter().filter(|e| {
            e.kind == strata_native::kikimora::Kind::Poludnitsa
                && e.mode == strata_native::kikimora::Mode::Attack
                && e.lunge_launched
                && e.visible(camera, 40.0)
        }) {
            for point in strata_native::poludnitsa::trail(e.position, e.facing_right, e.mode_age) {
                self.particle_upload.push(RenderParticle::new(
                    [point[0], point[1], 64.0, 0.0],
                    [0.0; 2],
                ));
            }
        }
        for g in &sim.grains {
            if g.x >= camera[0] - 14.0
                && g.x < camera[0] + 414.0
                && g.y >= camera[1] - 14.0
                && g.y < camera[1] + 314.0
            {
                self.bloom.active |= !self.disable_bloom
                    && g.mat < 18
                    && (g.mat != 17 || g.burning > 0.01)
                    && glow_catalog.definition(g.mat).glow.intensity > 0.0;
                self.particle_upload.push(RenderParticle::new(
                    [
                        g.x,
                        g.y,
                        g.mat as f32,
                        if g.mat == 21 {
                            0.0
                        } else if g.mat == 17 {
                            g.burning
                        } else if g.color != 0 {
                            g.color as f32
                        } else {
                            (g.seed % 4) as f32
                        },
                    ],
                    [g.vx, g.vy],
                ));
            }
        }
        self.gpu_grain_offset = self.particle_upload.len();
        for (i, jet) in sim.thermal.cold.iter().enumerate() {
            for n in 0..3 {
                let phase = (i * 3 + n) as f32 * 2.4;
                self.particle_upload.push(RenderParticle::new(
                    [
                        jet.position[0] + phase.sin() * 2.5,
                        jet.position[1] + phase.cos() * 2.5,
                        65.0,
                        0.2,
                    ],
                    [0.0; 2],
                ));
            }
        }
        for s in &sim.sparks {
            if s.x >= camera[0] - 14.0
                && s.x < camera[0] + 414.0
                && s.y >= camera[1] - 14.0
                && s.y < camera[1] + 314.0
            {
                self.bloom.active |=
                    !self.disable_bloom && s.kind == 49 && fire_config.intensity > 0.0;
                self.particle_upload.push(RenderParticle::new(
                    [s.x, s.y, s.kind as f32, s.life],
                    [s.vx, s.vy],
                ));
            }
        }
        for b in &sim.bubbles.particles {
            let mut particle = RenderParticle::new([b.x, b.y, b.kind as f32, b.life], [b.vx, b.vy]);
            particle.motion[3] = b.glow;
            particle.motion[2] = (b.size * (1.0 + b.age * 0.10)).clamp(1.0, 3.0);
            self.bloom.active |= !self.disable_bloom
                && b.kind == 54
                && b.glow > 0.0
                && glow_catalog.definition(18).glow.intensity > 0.0;
            self.particle_upload.push(particle);
        }
        for s in &sim.shots {
            self.particle_upload.push(RenderParticle::new(
                [
                    s.x,
                    s.y,
                    if s.kind == strata_native::weapons::Weapon::MachineGun {
                        50.0
                    } else {
                        51.0
                    },
                    1.0,
                ],
                [s.vx, s.vy],
            ));
        }
        for c in &sim.charges {
            self.particle_upload
                .push(RenderParticle::new([c.x, c.y, 52.0, 1.0], [0.0; 2]));
        }
        self.queue.write_buffer(
            &self.output_size,
            8,
            bytemuck::bytes_of(&f32::from(u8::from(self.bloom.active))),
        );
        let gpu_count = self
            .environment
            .grains
            .as_ref()
            .map_or(0, |g| g.render_count());
        self.particle_upload.truncate(65536 - gpu_count);
        self.gpu_grain_offset = self.gpu_grain_offset.min(self.particle_upload.len());
        if gpu_count == 0 {
            if !self.particle_upload.is_empty() {
                self.queue.write_buffer(
                    &self.grain_buffer,
                    0,
                    bytemuck::cast_slice(&self.particle_upload),
                );
            }
        } else {
            let (before, after) = self.particle_upload.split_at(self.gpu_grain_offset);
            if !before.is_empty() {
                self.queue
                    .write_buffer(&self.grain_buffer, 0, bytemuck::cast_slice(before));
            }
            if !after.is_empty() {
                self.queue.write_buffer(
                    &self.grain_buffer,
                    ((self.gpu_grain_offset + gpu_count) * 32) as u64,
                    bytemuck::cast_slice(after),
                );
            }
        }
        Ok(())
    }
    pub fn draw(&mut self, target: &wgpu::TextureView) -> wgpu::CommandBuffer {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if self.modern_ui_active && !self.editor_scene_visible {
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("editor resource workspace"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.04,
                                g: 0.055,
                                b: 0.075,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            if let Some(gui) = &self.editor_gui {
                gui.draw(&mut encoder, target);
            }
            return encoder.finish();
        }
        if let Some(grains) = &mut self.environment.grains {
            grains.pack(
                &self.device,
                &mut encoder,
                &self.grain_buffer,
                self.gpu_grain_offset as u32,
            );
        }
        self.sky.encode(&mut encoder);
        self.surface_relief.encode(&mut encoder);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("native frame"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.virtual_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.bloom.emission,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_bind_group(1, &self.materials.bind, &[]);
            pass.set_pipeline(&self.pipeline);
            pass.draw(0..3, 0..1);
            let gpu_count = self
                .environment
                .grains
                .as_ref()
                .map_or(0, |g| g.render_count());
            if !self.editor_far && (!self.particle_upload.is_empty() || gpu_count > 0) {
                pass.set_pipeline(&self.particles);
                pass.draw(0..6, 0..(self.particle_upload.len() + gpu_count) as u32);
            }
            if !self.editor_far {
                pass.set_pipeline(&self.splashes);
                pass.draw(0..6, 0..crate::water::SPLASH_COUNT as u32);
            }
        }
        self.bloom.encode(&mut encoder);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nearest upscale to window"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.upscale);
            pass.set_bind_group(0, &self.upscale_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if self.ui_visible {
            if self.modern_ui_active {
                if let Some(gui) = &self.editor_gui {
                    gui.draw(&mut encoder, target);
                }
            } else {
                self.ui.draw(&mut encoder, target);
            }
        }
        encoder.finish()
    }
    pub fn present(&mut self) -> Result<()> {
        let s = self.surface.as_ref().context("no window surface")?;
        let frame = match s.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                s.configure(&self.device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                let mut encoder = self.device.create_command_encoder(&Default::default());
                self.sky.encode(&mut encoder);
                self.submit(encoder.finish());
                return Ok(());
            }
            e => anyhow::bail!("Surface needs recovery: {e:?}"),
        };
        let command = self.draw(&frame.texture.create_view(&Default::default()));
        self.submit(command);
        self.queue.present(frame);
        Ok(())
    }
    pub fn submit(&mut self, command: wgpu::CommandBuffer) {
        self.queue.submit([command]);
    }
}
