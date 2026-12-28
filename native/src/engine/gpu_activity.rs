//! GPU-authoritative exact activity reduction; no game IDs or CPU readback.
use wgpu::*;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Query {
    pub rect: [i32; 4],
    pub grid: [u32; 4],
    pub bounds: [i32; 4],
}
pub struct GpuActivity {
    params: Buffer,
    bind: BindGroup,
    scan: ComputePipeline,
    groups: [u32; 2],
    flag_offset: u64,
}
impl GpuActivity {
    pub fn new(device: &Device, data: &Buffer, tags: &Buffer, output: &Buffer) -> Self {
        let params = device.create_buffer(&BufferDescriptor {
            label: Some("grid activity query"),
            size: std::mem::size_of::<Query>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entries = std::array::from_fn::<_, 4, _>(|i| BindGroupLayoutEntry {
            binding: i as u32,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: if i == 2 {
                    BufferBindingType::Uniform
                } else {
                    BufferBindingType::Storage { read_only: i != 3 }
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("grid activity"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("exact grid activity"),
            source: ShaderSource::Wgsl(include_str!("gpu_activity.wgsl").into()),
        });
        let make = |entry| {
            device.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[data, tags, &params, output]
                .map(|b| b.as_entire_binding())
                .into_iter()
                .enumerate()
                .map(|(i, resource)| BindGroupEntry {
                    binding: i as u32,
                    resource,
                })
                .collect::<Vec<_>>(),
        });
        Self {
            params,
            bind,
            scan: make("scan"),
            groups: [0; 2],
            flag_offset: 0,
        }
    }
    pub fn prepare(&mut self, queue: &Queue, query: Query) {
        self.flag_offset = query.bounds[2] as u64 * 4;
        self.groups = [
            (query.rect[2] - query.rect[0]) as u32,
            (query.rect[3] - query.rect[1]) as u32,
        ]
        .map(|n| n.div_ceil(8));
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&query));
    }
    pub fn encode(&self, encoder: &mut CommandEncoder, output: &Buffer) {
        encoder.clear_buffer(output, self.flag_offset, Some(4));
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("exact active grid region"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.scan);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.dispatch_workgroups(self.groups[0], self.groups[1], 1);
    }
}
