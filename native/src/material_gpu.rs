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
    fn data() -> Vec<f32> {
        let catalog = strata_native::catalog::get();
        let initial = strata_native::catalog::initial();
        let row = |catalog: &strata_native::catalog::Catalog, id: u8| -> [f32; 28] {
            if !catalog.contains(id) {
                return [0.0; 28];
            }
            let d = catalog.definition(id);
            let g = d.glow.radiance();
            let t = d.cut_texture;
            let pack =
                |c: [u8; 3]| f32::from(c[0]) * 65536.0 + f32::from(c[1]) * 256.0 + f32::from(c[2]);
            let mut plasma = d
                .plasma_palette
                .map_or([0.0; 3], |p| [pack(p[0]), pack(p[1]), 1.0]);
            if t.active() {
                plasma = [t.kind.code(), t.edge_width, t.relief];
            } else if t.enabled == Some(false) {
                plasma = [-4.0, 0.0, 0.0];
            }
            if let Some(s) = d.stone_structure.filter(|s| s.enabled) {
                plasma = [s.size(), s.edge_width as f32, s.joint_width];
            }
            let pattern = d.stone_structure.filter(|s| s.enabled).map(|s| s.compile());
            let matrix = pattern.map_or([0; 4], |s| s.transform.matrix);
            let shape = pattern.map_or([0.0, 0.0, 0.0, t.seed as f32], |s| {
                [
                    s.profile.rounding,
                    s.contrast as f32,
                    s.profile.vein_depth,
                    s.profile.seed as f32,
                ]
            });
            [
                d.color[0] as f32,
                d.color[1] as f32,
                d.color[2] as f32,
                d.absorption,
                d.shadow_opacity,
                d.sun_opacity,
                d.density,
                catalog.behavior(id) as f32,
                g[0],
                g[1],
                g[2],
                d.glow.radius,
                t.gpu_contrast(),
                t.scale,
                t.coverage,
                t.max_size as f32,
                t.cluster_threshold,
                plasma[0],
                plasma[1],
                plasma[2],
                matrix[0] as f32,
                matrix[1] as f32,
                matrix[2] as f32,
                matrix[3] as f32,
                shape[0],
                shape[1],
                shape[2],
                shape[3],
            ]
        };
        let mut mask = 0u32;
        for id in 0..22 {
            if row(&catalog, id) != row(initial, id) {
                mask |= 1u32 << id;
            }
        }
        let water = catalog.definition(255);
        let tint = water
            .water_color
            .map(|c| c.map(|v| v as f32 / 255.0))
            .unwrap_or([0.12, 0.42, 0.57]);
        let mut data = Vec::with_capacity(16 + 256 * 28);
        data.extend_from_slice(&catalog.fire_glow.gpu());
        data.extend_from_slice(&[tint[0], tint[1], tint[2], 0.0]);
        data.extend_from_slice(&water.glow.gpu());
        data.extend_from_slice(&[
            catalog.fire_glow.radius,
            water.glow.radius,
            water.density.max(0.001),
            mask as f32,
        ]);
        for id in 0..=255 {
            data.extend_from_slice(&row(&catalog, id));
        }
        data
    }
}
