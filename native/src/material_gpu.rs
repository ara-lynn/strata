//! Explicit material-table uploads. No I/O or shader compilation in a render tick.
use wgpu::*;
pub struct GpuCatalog {
    buffer: Buffer,
    pub layout: BindGroupLayout,
    pub bind: BindGroup,
    revision: u64,
}
impl GpuCatalog {
    pub fn new(device: &Device) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("live material catalogue"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT | ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        use wgpu::util::DeviceExt;
        let buffer = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("dense live materials"),
            contents: bytemuck::cast_slice(&Self::data()),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self {
            buffer,
            layout,
            bind,
            revision: strata_native::catalog::revision(),
        }
    }
    pub fn refresh(&mut self, queue: &Queue) -> bool {
        let revision = strata_native::catalog::revision();
        if revision == self.revision {
            return false;
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&Self::data()));
        self.revision = revision;
        true
    }
    fn data() -> [[f32; 20]; 256] {
        let catalog = strata_native::catalog::get();
        std::array::from_fn(|id| {
            if !catalog.contains(id as u8) {
                return [0.0; 20];
            }
            let d = catalog.definition(id as u8);
            let g = d.glow.radiance();
            let t = d.cut_texture;
            [
                d.color[0] as f32,
                d.color[1] as f32,
                d.color[2] as f32,
                d.absorption,
                d.shadow_opacity,
                d.sun_opacity,
                d.density,
                catalog.behavior(id as u8) as f32,
                g[0],
                g[1],
                g[2],
                d.glow.radius,
                t.contrast,
                t.scale,
                t.coverage,
                t.max_size as f32,
                t.cluster_threshold,
                0.0,
                0.0,
                0.0,
            ]
        })
    }
}
