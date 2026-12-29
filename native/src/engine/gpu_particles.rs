//! GPU-owned point-particle transport. No game identities, world mutation or readback per step.
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use wgpu::*;
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Particle {
    pub motion: [f32; 4],
    /// Material table index, stable ID, contact flags, reserved.
    pub meta: [u32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MotionMaterial {
    /// Acceleration xy and terminal speed xy, in world pixels and seconds.
    pub dynamics: [f32; 4],
    /// Air drag, restitution, friction, selective impulse response.
    pub contact: [f32; 4],
}
/// Static granular contact policy. No material identities are part of the solver.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SettlingMaterial {
    pub retention: f32,
    pub depth: u32,
    pub enabled: u32,
    pub reserved: u32,
}
impl MotionMaterial {
    pub fn valid(self) -> bool {
        self.dynamics
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 10000.0)
            && self.dynamics[2..].iter().all(|v| *v >= 0.0)
            && self.contact.iter().all(|v| v.is_finite())
            && (0.0..=100.0).contains(&self.contact[0])
            && (0.0..=1.0).contains(&self.contact[1])
            && (0.0..=2.0).contains(&self.contact[2])
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Params {
    pub grid: [i32; 4],
    pub info: [u32; 4],
}
pub struct GpuParticles {
    pub states: Buffer,
    grid: Buffer,
    materials: Buffer,
    params: Buffer,
    bind: BindGroup,
    pipeline: ComputePipeline,
    size: [u32; 2],
    capacity: usize,
    count: usize,
    pub steps: u64,
}
impl GpuParticles {
    pub fn new(device: &Device, size: [u32; 2], capacity: usize) -> Result<Self> {
        ensure!(
            size.iter().all(|v| (1..=4096).contains(v)) && capacity > 0,
            "invalid GPU particle capacity/grid"
        );
        let bytes = (capacity as u64)
            .checked_mul(32)
            .ok_or_else(|| anyhow::anyhow!("particle size overflow"))?;
        ensure!(
            bytes <= device.limits().max_storage_buffer_binding_size
                && u64::from(size[0]) * u64::from(size[1]) * 4
                    <= device.limits().max_storage_buffer_binding_size
                && capacity.div_ceil(64)
                    <= device.limits().max_compute_workgroups_per_dimension as usize,
            "particle capacity exceeds GPU limits"
        );
        let buffer = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let states = buffer(
            "GPU particle ownership",
            bytes,
            BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        );
        let grid = buffer(
            "GPU particle collision cells",
            u64::from(size[0]) * u64::from(size[1]) * 4,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let materials = buffer(
            "GPU particle material motion",
            256 * 32,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let params = buffer(
            "GPU particle step parameters",
            32,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let entries = std::array::from_fn::<_, 4, _>(|i| BindGroupLayoutEntry {
            binding: i as u32,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: if i == 3 {
                    BufferBindingType::Uniform
                } else {
                    BufferBindingType::Storage { read_only: i != 0 }
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("GPU particle transport"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("GPU particle transport and supercover CCD"),
            source: ShaderSource::Wgsl(include_str!("gpu_particles.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("GPU particle fixed step"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("step"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[&states, &grid, &materials, &params]
                .into_iter()
                .enumerate()
                .map(|(i, b)| BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        });
        Ok(Self {
            states,
            grid,
            materials,
            params,
            bind,
            pipeline,
            size,
            capacity,
            count: 0,
            steps: 0,
        })
    }
    pub fn load(
        &mut self,
        queue: &Queue,
        origin: [i32; 2],
        grid: &[u32],
        materials: &[MotionMaterial; 256],
        particles: &[Particle],
    ) -> Result<()> {
        ensure!(
            origin.iter().all(|v| v.abs_diff(0) <= 1_000_000)
                && grid.len() == self.size[0] as usize * self.size[1] as usize
                && grid.iter().all(|v| *v < 256),
            "invalid particle collision grid"
        );
        ensure!(
            materials.iter().all(|m| m.valid()),
            "invalid GPU particle material"
        );
        ensure!(
            particles.len() <= self.capacity
                && particles.iter().all(|p| p
                    .motion
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 2_000_000.0)
                    && p.meta[0] < 256),
            "invalid GPU particle state"
        );
        let mut ids = std::collections::HashSet::with_capacity(particles.len());
        ensure!(
            particles
                .iter()
                .all(|p| p.meta[1] != 0 && ids.insert(p.meta[1])),
            "duplicate or zero GPU particle ID"
        );
        queue.write_buffer(&self.grid, 0, bytemuck::cast_slice(grid));
        queue.write_buffer(&self.materials, 0, bytemuck::cast_slice(materials));
        if !particles.is_empty() {
            queue.write_buffer(&self.states, 0, bytemuck::cast_slice(particles));
        }
        self.count = particles.len();
        self.steps = 0;
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Params {
                grid: [
                    origin[0],
                    origin[1],
                    self.size[0] as i32,
                    self.size[1] as i32,
                ],
                info: [self.count as u32, 0, 0, 0],
            }),
        );
        Ok(())
    }
    pub fn grid_buffer(&self) -> &Buffer {
        &self.grid
    }
    pub fn material_buffer(&self) -> &Buffer {
        &self.materials
    }
    pub fn parameter_buffer(&self) -> &Buffer {
        &self.params
    }
    /// Configure a persistent sparse pool without overwriting GPU-owned positions.
    pub fn configure_pool(
        &mut self,
        queue: &Queue,
        origin: [i32; 2],
        count: usize,
        materials: &[MotionMaterial; 256],
    ) -> Result<()> {
        ensure!(
            count <= self.capacity && materials.iter().all(|m| m.valid()),
            "invalid GPU pool configuration"
        );
        queue.write_buffer(&self.materials, 0, bytemuck::cast_slice(materials));
        self.configure_pool_grid(queue, origin, count)
    }
    /// Update only the moving window/count; the material table is immutable here.
    pub fn configure_pool_grid(
        &mut self,
        queue: &Queue,
        origin: [i32; 2],
        count: usize,
    ) -> Result<()> {
        ensure!(
            count <= self.capacity && origin.iter().all(|v| v.abs_diff(0) <= 1_000_000),
            "invalid GPU pool window"
        );
        self.count = count;
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Params {
                grid: [
                    origin[0],
                    origin[1],
                    self.size[0] as i32,
                    self.size[1] as i32,
                ],
                info: [count as u32, 3, 0, 0],
            }),
        );
        Ok(())
    }
    pub fn write_slot(&self, queue: &Queue, index: usize, p: Particle) {
        assert!(index < self.capacity);
        queue.write_buffer(&self.states, (index * 32) as u64, bytemuck::bytes_of(&p));
    }
    pub fn count(&self) -> usize {
        self.count
    }
    /// Fixed 1/60 s; submissions/rendering may batch arbitrary numbers of ticks.
    /// No dispatch, copy or clock advance when paused/empty.
    pub fn encode_steps(&mut self, encoder: &mut CommandEncoder, steps: u32) {
        if steps == 0 || self.count == 0 {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("GPU particle fixed ticks"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        for _ in 0..steps {
            pass.dispatch_workgroups((self.count as u32).div_ceil(64), 1, 1);
        }
        self.steps = self.steps.saturating_add(u64::from(steps));
    }
}
