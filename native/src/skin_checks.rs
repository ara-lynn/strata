//! Numeric checks of the production skin shader, independent of lighting/fog.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::physics::BodyInstance;
use wgpu::util::DeviceExt;

pub fn inverse(
    gpu: &Renderer,
    body: BodyInstance,
    pixels: &[u32],
    cases: &[[f32; 4]], // world xy, expected undeformed local xy
    material: u32,
) -> Result<f32> {
    ensure!(!cases.is_empty(), "empty skin check");
    let buffer = |label, bytes| {
        gpu.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage: wgpu::BufferUsages::STORAGE,
            })
    };
    let bodies = buffer("skin check body", bytemuck::bytes_of(&body));
    let texels = buffer("skin check pixels", bytemuck::cast_slice(pixels));
    let queries = buffer("skin check samples", bytemuck::cast_slice(cases));
    let result = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("skin check results"),
        size: cases.len() as u64 * 16,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let source = format!(
        "{}\n{}",
        include_str!("body-common.wgsl"),
        r#"
@group(0) @binding(0) var<storage,read> check_bodies:array<Rigid>;
@group(0) @binding(1) var<storage,read> queries:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read_write> results:array<vec4<f32>>;
@compute @workgroup_size(64) fn check(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=arrayLength(&queries){return;}
 let b=check_bodies[0];let local=rigid_local(b,queries[id.x].xy);
 let material=rigid_material(b,local+b.shape.xy*0.5);
 results[id.x]=vec4<f32>(local,f32(material),0);
}"#
    );
    let shader = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("production skin inverse check"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("skin inverse check"),
            layout: None,
            module: &shader,
            entry_point: Some("check"),
            compilation_options: Default::default(),
            cache: None,
        });
    let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: bodies.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: queries.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: result.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: texels.as_entire_binding(),
            },
        ],
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
    }
    gpu.queue.submit([encoder.finish()]);
    let bytes = capture::read_storage(&gpu.device, &gpu.queue, &result, cases.len() as u64 * 16)?;
    let mut max_error = 0.0f32;
    for (case, bytes) in cases.iter().zip(bytes.as_chunks::<16>().0) {
        let value: [f32; 4] = std::array::from_fn(|i| {
            f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        });
        let error = (value[0] - case[2]).hypot(value[1] - case[3]);
        ensure!(
            error.is_finite() && error < 0.001 && value[2] == material as f32,
            "skin inverse mismatch: sample={case:?}, result={value:?}, error={error}"
        );
        max_error = max_error.max(error);
    }
    Ok(max_error)
}
