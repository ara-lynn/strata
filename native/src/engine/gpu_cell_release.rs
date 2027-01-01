//! Bounded GPU proposal search/compaction on an immutable tagged collision grid.
//! The owner validates/commits events; this backend never removes world cells.
use super::{
    gpu_particle_feedback::{Kind, ParticleFeedback},
    gpu_particles::Particle,
};
use anyhow::{Result, ensure};
use wgpu::util::DeviceExt;
use wgpu::*;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CellPolicy {
    pub enabled: u32,
    pub depth: u32,
    pub period: u32,
    pub diagonal: u32,
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CellParams {
    pub grid: [i32; 4],
    pub rect: [i32; 4],
    pub tiles: [i32; 4],
    pub step: [u32; 4],
}
pub struct GpuCellRelease {
    policies: Buffer,
    params: Buffer,
    active: Buffer,
    events: Buffer,
    bind: BindGroup,
    pipelines: Vec<ComputePipeline>,
    feedback: ParticleFeedback,
    capacity: usize,
    max_cells: usize,
    groups: u32,
    tick: u64,
    due: bool,
    need_feedback: bool,
    pub last: Option<u64>,
    pub steps: u64,
}
impl GpuCellRelease {
    pub fn new(
        device: &Device,
        grid: &Buffer,
        policies: &[CellPolicy; 256],
        max_cells: usize,
        capacity: usize,
    ) -> Result<Self> {
        ensure!(
            max_cells > 0 && max_cells <= 1_048_576 && (2..=16384).contains(&capacity),
            "invalid GPU cell capacity"
        );
        ensure!(
            policies
                .iter()
                .all(|p| p.enabled <= 1 && p.depth <= 16 && (p.enabled == 0 || p.period > 0)),
            "invalid GPU cell policy"
        );
        let buffer = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let params = buffer(
            "GPU cell proposal region",
            64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let active = buffer(
            "GPU cell active tiles",
            224 * 4,
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
        );
        let events = buffer(
            "GPU cell bounded events",
            (16 + capacity * 32) as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let proposals = buffer(
            "GPU cell candidates",
            (max_cells * 4) as u64,
            BufferUsages::STORAGE,
        );
        let groups = buffer(
            "GPU cell deterministic prefix",
            (max_cells.div_ceil(64) * 4) as u64,
            BufferUsages::STORAGE,
        );
        let policies = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("GPU cell policies"),
            contents: bytemuck::cast_slice(policies),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let entries = std::array::from_fn::<_, 7, _>(|i| BindGroupLayoutEntry {
            binding: i as u32,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: if i == 3 {
                    BufferBindingType::Uniform
                } else {
                    BufferBindingType::Storage { read_only: i < 3 }
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let bind = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: [
                grid, &policies, &active, &params, &proposals, &groups, &events,
            ]
            .iter()
            .enumerate()
            .map(|(i, b)| BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect::<Vec<_>>()
            .as_slice(),
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("GPU granular cell release"),
            source: ShaderSource::Wgsl(include_str!("gpu_cell_release.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = ["classify", "offsets", "compact"]
            .into_iter()
            .map(|entry| {
                device.create_compute_pipeline(&ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&layout),
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();
        Ok(Self {
            policies,
            params,
            active,
            events,
            bind,
            pipelines,
            feedback: ParticleFeedback::new(device, capacity),
            capacity,
            max_cells,
            groups: 0,
            tick: 0,
            due: false,
            need_feedback: false,
            last: None,
            steps: 0,
        })
    }
    /// Explicit policy revision; positions and pending proposals are retained.
    pub fn update_policies(&self, queue: &Queue, policies: &[CellPolicy; 256]) -> Result<()> {
        ensure!(
            policies
                .iter()
                .all(|p| p.enabled <= 1 && p.depth <= 16 && (p.enabled == 0 || p.period > 0)),
            "invalid GPU cell policy"
        );
        queue.write_buffer(&self.policies, 0, bytemuck::cast_slice(policies));
        Ok(())
    }
    pub fn prepare(
        &mut self,
        queue: &Queue,
        mut p: CellParams,
        active: &[u32; 224],
        tick: u64,
    ) -> Result<()> {
        self.due = false;
        ensure!(
            p.rect[2] > 0
                && p.rect[3] > 0
                && (p.rect[2] as usize) * (p.rect[3] as usize) <= self.max_cells
                && p.tiles[2] > 0
                && p.tiles[3] > 0
                && i64::from(p.tiles[2]) * i64::from(p.tiles[3]) <= 224
                && active.iter().all(|v| *v <= 1),
            "invalid GPU cell region"
        );
        if self.last.is_some_and(|last| last >= tick) || !active.contains(&1) {
            return Ok(());
        }
        ensure!(
            !self.need_feedback && self.feedback.available(),
            "GPU cell feedback backpressure"
        );
        p.step[2] = self.capacity as u32;
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
        queue.write_buffer(&self.active, 0, bytemuck::cast_slice(active));
        self.groups = ((p.rect[2] * p.rect[3]) as u32).div_ceil(64);
        self.tick = tick;
        self.due = true;
        Ok(())
    }
    pub fn will_encode(&self) -> bool {
        self.due
    }
    pub fn cancel(&mut self) {
        self.due = false;
    }
    pub fn encode(&mut self, e: &mut CommandEncoder) {
        if !self.due {
            return;
        }
        let mut pass = e.begin_compute_pass(&ComputePassDescriptor {
            label: Some("GPU cell release candidates"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.bind, &[]);
        for (i, p) in self.pipelines.iter().enumerate() {
            pass.set_pipeline(p);
            pass.dispatch_workgroups(if i == 1 { 1 } else { self.groups }, 1, 1);
        }
        self.due = false;
        self.need_feedback = true;
        self.last = Some(self.tick);
        self.steps += 1;
    }
    pub fn request(&mut self, device: &Device, queue: &Queue) {
        if self.need_feedback
            && self.feedback.request(
                device,
                queue,
                &self.events,
                (16 + self.capacity * 32) as u64,
                self.tick,
                Kind::Events,
            )
        {
            self.need_feedback = false;
        }
    }
    pub fn collect(&mut self, target: u64, flush: bool) -> Result<Vec<(u64, Vec<Particle>)>> {
        Ok(self
            .feedback
            .collect(target, flush)?
            .into_iter()
            .map(|(t, _, p)| (t, p))
            .collect())
    }
    pub fn ready(&self, target: u64) -> bool {
        !self.need_feedback && self.feedback.available() && !self.feedback.due(target)
    }
    pub fn idle(&self) -> bool {
        !self.due && !self.need_feedback && self.feedback.is_empty()
    }
    #[cfg(debug_assertions)]
    pub fn inject_readback_failure(&self) {
        self.feedback.fail_next.set(true);
    }
}
