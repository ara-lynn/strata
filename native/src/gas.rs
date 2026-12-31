use anyhow::Result;
use std::{num::NonZeroU64, sync::mpsc};

use crate::water::GpuWater;
pub const GAS_SIDE: u32 = 512;
pub const PARAM_BYTES: u64 =
    80 + std::mem::size_of::<strata_native::engine::air_wake::Wind>() as u64;
pub const PHASE_STRIDE: u64 = PARAM_BYTES.next_multiple_of(256);
const MAX_PROBES: usize =
    4001 + strata_native::spark_water::MAX_PROBES + strata_native::water_contacts::MAX_PROBES;
const BYTES: u64 = GAS_SIDE as u64 * GAS_SIDE as u64 * 16;
pub use strata_native::fire::FireSource as GasSource;
#[derive(Clone, Copy)]
pub enum Feedback {
    WaterPatch {
        origin: [i32; 2],
        words: [u32; 4],
    },
    Fire {
        id: u32,
        heat: f32,
        water: f32,
        smoke: f32,
    },
    Enemy {
        id: u32,
        position: [f32; 2],
        heat: f32,
        water: f32,
        velocity: [f32; 2],
    },
    Insect {
        id: u32,
        position: [f32; 2],
        heat: f32,
        water: f32,
    },
    Rain(u32, bool, [f32; 2]),
    RainSweep([i32; 4], bool, [f32; 2], u32),
    Spark(u32, bool),
    Bubble(u32, f32, f32, [f32; 2]),
    Chemical(strata_native::reactive_liquids::WaterContact),
    Leaf(crate::leaf_feedback::LeafSample, f32),
    PlayerWater(strata_native::engine::medium_drag::MediumSample),
}
#[derive(Clone, Copy)]
pub struct HeatFeedback {
    pub tick: u64,
    pub payload: Feedback,
}
impl HeatFeedback {
    fn decode(meta: [i32; 4], [a, c, d, e]: [f32; 4], tick: u64) -> Self {
        let id = meta[2] as u32;
        let position = [meta[0] as f32, meta[1] as f32];
        let payload = match meta[3] & 255 {
            10 => Feedback::WaterPatch {
                origin: [meta[0], meta[1]],
                words: [a as u32, c as u32, d as u32, e as u32],
            },
            9 => Feedback::RainSweep(meta, a > 0.5, [c, d], e as u32),
            7 => Feedback::Spark(id, a > 0.5),
            6 => Feedback::Enemy {
                id,
                position,
                heat: a,
                water: c,
                velocity: [d, e],
            },
            5 => Feedback::Insect {
                id,
                position,
                heat: a,
                water: c,
            },
            4 => Feedback::Rain(id, a > 0.5, [c, d]),
            3 => Feedback::Bubble(id, a, c, [d, e]),
            2 => Feedback::Chemical(strata_native::reactive_liquids::WaterContact {
                position: [meta[0], meta[1]],
                water_position: [c as i32, d as i32],
                amount: a,
                tick,
            }),
            1 => Feedback::Leaf(
                crate::leaf_feedback::LeafSample {
                    position: [meta[0], meta[1]],
                    surface: c,
                    flow: [d, e],
                },
                a,
            ),
            8 => Feedback::PlayerWater(strata_native::engine::medium_drag::MediumSample {
                position,
                velocity: [d, e],
                fraction: a,
                tick,
            }),
            _ => Feedback::Fire {
                id,
                heat: a,
                water: c,
                smoke: d,
            },
        };
        Self { tick, payload }
    }
}
pub struct GasForcing {
    pub wind: [f32; 4],
    pub origin: [i32; 2],
    pub radial: Option<[f32; 2]>,
    pub air: strata_native::engine::air_wake::Wind,
}
impl From<([f32; 4], [i32; 2])> for GasForcing {
    fn from((wind, origin): ([f32; 4], [i32; 2])) -> Self {
        Self {
            wind,
            origin,
            radial: None,
            air: Default::default(),
        }
    }
}
pub struct GpuGas {
    packed: bool,
    typed: bool,
    next_packed: bool,
    flow_history: bool,
    pub field: wgpu::Buffer,
    pub params: wgpu::Buffer,
    scratch: wgpu::Buffer,
    sources: wgpu::Buffer,
    probes: wgpu::Buffer,
    feedback: wgpu::Buffer,
    bind: Vec<wgpu::BindGroup>,
    advect: wgpu::ComputePipeline,
    query: wgpu::ComputePipeline,
    origin: [i32; 2],
    next_origin: [i32; 2],
    last_tick: u64,
    tick: u64,
    count: u32,
    probe_ids: Vec<[i32; 4]>,
    table: Vec<GasSource>,
    bins: Vec<Vec<u32>>,
    references: Vec<u32>,
    ready: bool,
    inflight: usize,
    pending: std::collections::BTreeSet<u64>,
    tx: mpsc::Sender<(u64, Result<Vec<HeatFeedback>, String>)>,
    rx: mpsc::Receiver<(u64, Result<Vec<HeatFeedback>, String>)>,
}
impl GpuGas {
    pub fn reset(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, tick: u64) {
        (self.tx, self.rx) = mpsc::channel();
        self.inflight = 0;
        self.pending.clear();
        self.ready = false;
        self.last_tick = tick;
        self.tick = tick;
        self.count = 0;
        self.flow_history = false;
        self.packed = false;
        self.typed = false;
        self.next_packed = false;
        self.probe_ids.clear();
        self.origin = [0; 2];
        self.next_origin = [0; 2];
        let mut e = device.create_command_encoder(&Default::default());
        e.clear_buffer(&self.field, 0, None);
        queue.submit([e.finish()]);
    }
    pub fn new(
        device: &wgpu::Device,
        atlas: &wgpu::Texture,
        water: &GpuWater,
        flows: &wgpu::Texture,
        fields: &wgpu::Texture,
    ) -> Self {
        let make = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let field = make(
            "GPU gas",
            BYTES,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let scratch = make(
            "GPU gas advection",
            BYTES,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let params = make(
            "gas parameters",
            PHASE_STRIDE * 2,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let sources = make(
            "gas sources",
            1792 * 32,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let probes = make(
            "gas probes",
            MAX_PROBES as u64 * 16,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let feedback = make(
            "gas thermal feedback",
            MAX_PROBES as u64 * 16,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gas compute"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                storage(0, true),
                storage(1, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                storage(3, true),
                storage(4, true),
                storage(5, true),
                storage(6, true),
                storage(7, true),
                storage(8, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(PARAM_BYTES),
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fire and smoke"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}",
                    include_str!("engine/air-wake.wgsl"),
                    include_str!("engine/field-response.wgsl"),
                    include_str!("engine/flow-response.wgsl"),
                    include_str!("gas.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let advect = pipeline("advect");
        let query = pipeline("query");
        let view = atlas.create_view(&Default::default());
        let flow_view = flows.create_view(&Default::default());
        let field_view = fields.create_view(&Default::default());
        let bind = (0..2)
            .map(|i| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("gas phase"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(&flow_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::TextureView(&field_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: field.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: scratch.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&view),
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
                            resource: water.dynamic_mask.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: sources.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: probes.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: feedback.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &params,
                                offset: i * PHASE_STRIDE,
                                size: NonZeroU64::new(PARAM_BYTES),
                            }),
                        },
                    ],
                })
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        Self {
            packed: false,
            typed: false,
            next_packed: false,
            flow_history: false,
            field,
            params,
            scratch,
            sources,
            probes,
            feedback,
            bind,
            advect,
            query,
            origin: [0; 2],
            next_origin: [0; 2],
            last_tick: 0,
            tick: 0,
            count: 0,
            probe_ids: Vec::new(),
            table: vec![
                GasSource {
                    position: [0.0; 4],
                    flow: [0.0; 4]
                };
                1792
            ],
            bins: (0..1024).map(|_| Vec::new()).collect(),
            references: Vec::with_capacity(MAX_PROBES),
            ready: false,
            inflight: 0,
            pending: Default::default(),
            tx,
            rx,
        }
    }
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        camera: [f32; 2],
        tick: u64,
        sources: &[GasSource],
        probe_sets: [&[[i32; 4]]; 9],
        transport: impl Into<GasForcing>,
    ) {
        let GasForcing {
            wind,
            origin: flow_origin,
            radial,
            air,
        } = transport.into();
        self.next_origin = [
            (camera[0] as i32 - 56).div_euclid(64) * 64,
            (camera[1] as i32 - 56).div_euclid(64) * 64,
        ];
        self.tick = tick;
        self.flow_history |= wind[2] > 0.0 || wind[3] > 0.0 || radial.is_some() || !air.is_empty();
        self.typed |= sources
            .iter()
            .any(|s| strata_native::catalog::get().plasma_material(s.flow[2] as u8));
        self.next_packed =
            self.packed || self.typed && (tick > self.last_tick || self.next_origin != self.origin);
        self.count = sources.len().min(256) as u32;
        self.table.fill(GasSource {
            position: [0.0; 4],
            flow: [0.0; 4],
        });
        for bin in &mut self.bins {
            bin.clear();
        }
        self.references.clear();
        let table = &mut self.table;
        let bins = &mut self.bins;
        for (i, source) in sources.iter().take(self.count as usize).enumerate() {
            let mut source = *source;
            source.position[2] = source.position[2].clamp(0.5, 12.0);
            table[i] = source;
            let x = source.position[0] - self.next_origin[0] as f32;
            let y = source.position[1] - self.next_origin[1] as f32;
            let r = source.position[2];
            for yy in
                (((y - r) / 16.0).floor() as i32).max(0)..=(((y + r) / 16.0).floor() as i32).min(31)
            {
                for xx in (((x - r) / 16.0).floor() as i32).max(0)
                    ..=(((x + r) / 16.0).floor() as i32).min(31)
                {
                    bins[(yy * 32 + xx) as usize].push(i as u32);
                }
            }
        }
        let references = &mut self.references;
        for (i, bin) in bins.iter().enumerate() {
            table[256 + i].position[0] = references.len() as f32;
            table[256 + i].position[1] = bin.len() as f32;
            references.extend_from_slice(bin);
        }
        for (i, reference) in references.iter().copied().enumerate() {
            let r = &mut table[1280 + i / 8];
            if i % 8 < 4 {
                r.position[i % 8] = reference as f32;
            } else {
                r.flow[i % 8 - 4] = reference as f32;
            }
        }
        queue.write_buffer(&self.sources, 0, bytemuck::cast_slice(table));
        let [
            probes,
            leaves,
            chemicals,
            bubbles,
            rain,
            insects,
            enemies,
            sparks,
            water_patches,
        ] = probe_sets;
        self.probe_ids.clear();
        self.probe_ids
            .extend_from_slice(&probes[..probes.len().min(512)]);
        if strata_native::game_data::initial().actors[0]
            .physics()
            .water_resistance
            > 0.0
            && let Some(p) = probes.iter().find(|p| p[2] == 0 && p[3] == 0)
        {
            self.probe_ids.push([p[0], p[1], 0, 8]);
        }
        self.probe_ids
            .extend_from_slice(&leaves[..leaves.len().min(2048)]);
        self.probe_ids
            .extend_from_slice(&chemicals[..chemicals.len().min(512)]);
        self.probe_ids
            .extend_from_slice(&bubbles[..bubbles.len().min(256)]);
        self.probe_ids
            .extend_from_slice(&rain[..rain.len().min(512)]);
        self.probe_ids
            .extend_from_slice(&insects[..insects.len().min(128)]);
        self.probe_ids
            .extend_from_slice(&enemies[..enemies.len().min(32)]);
        self.probe_ids
            .extend_from_slice(&sparks[..sparks.len().min(strata_native::spark_water::MAX_PROBES)]);
        self.probe_ids.extend_from_slice(
            &water_patches[..water_patches
                .len()
                .min(strata_native::water_contacts::MAX_PROBES)],
        );
        let probes = &self.probe_ids;
        if !probes.is_empty() {
            queue.write_buffer(&self.probes, 0, bytemuck::cast_slice(probes));
        }
        let mut bytes = [0u8; PHASE_STRIDE as usize * 2];
        for phase in 0..2 {
            let old = if phase == 0 {
                self.origin
            } else {
                self.next_origin
            };
            let offset = phase * PHASE_STRIDE as usize;
            bytes[offset + 80..offset + PARAM_BYTES as usize]
                .copy_from_slice(bytemuck::bytes_of(&air));
            bytes[offset..offset + 16].copy_from_slice(bytemuck::cast_slice(&[
                old[0],
                old[1],
                self.next_origin[0],
                self.next_origin[1],
            ]));
            bytes[offset + 16..offset + 32].copy_from_slice(bytemuck::cast_slice(&[
                if tick == self.last_tick {
                    0.0
                } else {
                    1.0 / 60.0
                },
                tick as f32,
                f32::from(u8::from(self.flow_history)),
                probes.len() as f32,
            ]));
            let mut packed_wind = wind;
            packed_wind[1] = if self.next_packed {
                if self.packed || phase > 0 { 2.0 } else { 1.0 }
            } else {
                0.0
            };
            bytes[offset + 32..offset + 48].copy_from_slice(bytemuck::cast_slice(&packed_wind));
            bytes[offset + 48..offset + 64].copy_from_slice(bytemuck::cast_slice(&[
                flow_origin[0],
                flow_origin[1],
                0,
                0,
            ]));
            bytes[offset + 64..offset + 80].copy_from_slice(bytemuck::cast_slice(&[
                radial.map_or(0.0, |r| r[0]),
                radial.map_or(0.0, |r| r[1]),
                f32::from(u8::from(radial.is_some())),
                0.0,
            ]));
        }
        queue.write_buffer(&self.params, 0, &bytes);
    }
    pub fn encode(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let steps = self.tick.saturating_sub(self.last_tick).min(8);
        let rebase = self.origin != self.next_origin;
        for step in 0..steps.max(u64::from(rebase)) {
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("gas transport"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.advect);
                pass.set_bind_group(0, &self.bind[usize::from(step > 0)], &[]);
                pass.dispatch_workgroups(64, 64, 1);
            }
            encoder.copy_buffer_to_buffer(&self.scratch, 0, &self.field, 0, BYTES);
        }
        if !self.probe_ids.is_empty() && steps > 0 && self.inflight < 2 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("material heat probes"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.query);
            pass.set_bind_group(0, &self.bind[1], &[]);
            pass.dispatch_workgroups((self.probe_ids.len() as u32).div_ceil(64), 1, 1);
            self.ready = true;
        }
        if steps > 0 || rebase {
            self.packed = self.next_packed;
        }
        self.origin = self.next_origin;
        self.last_tick = self.tick;
    }
    pub fn request_feedback(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.ready {
            return;
        }
        self.ready = false;
        self.inflight += 1;
        let size = self.probe_ids.len() as u64 * 16;
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("async heat feedback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.feedback, 0, &read, 0, size);
        queue.submit([encoder.finish()]);
        let copy = read.clone();
        let ids = self.probe_ids.clone();
        let tx = self.tx.clone();
        let tick = self.tick;
        self.pending.insert(tick);
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let out = r.map_err(|e| e.to_string()).and_then(|()| {
                let data = copy
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|e| e.to_string())?;
                let out = data
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .zip(ids)
                    .map(|(b, meta)| {
                        let a = f32::from_le_bytes(b[0..4].try_into().unwrap());
                        let c = f32::from_le_bytes(b[4..8].try_into().unwrap());
                        let d = f32::from_le_bytes(b[8..12].try_into().unwrap());
                        let e = f32::from_le_bytes(b[12..16].try_into().unwrap());
                        HeatFeedback::decode(meta, [a, c, d, e], tick)
                    })
                    .collect();
                drop(data);
                copy.unmap();
                Ok(out)
            });
            let _ = tx.send((tick, out));
        });
    }
    pub fn feedback_due(&self, target: u64) -> bool {
        self.pending.first().is_some_and(|tick| {
            tick.saturating_add(strata_native::simulation::ENVIRONMENT_FEEDBACK_DELAY) <= target
        })
    }
    pub fn collect(&mut self) -> Result<Vec<HeatFeedback>> {
        let mut out = Vec::new();
        while let Ok((tick, result)) = self.rx.try_recv() {
            self.inflight -= 1;
            self.pending.remove(&tick);
            out.extend(result.map_err(anyhow::Error::msg)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::*;
    #[test]
    fn feedback_is_compact_and_preserves_protocol_routes() {
        assert!(std::mem::size_of::<HeatFeedback>() <= 48);
        println!(
            "HeatFeedback: {} bytes",
            std::mem::size_of::<HeatFeedback>()
        );
        let decode =
            |kind| HeatFeedback::decode([10, 20, -1, kind], [1.0, 2.0, 3.0, 4.0], 9).payload;
        assert!(matches!(
            decode(0),
            Feedback::Fire {
                id: u32::MAX,
                heat: 1.0,
                water: 2.0,
                smoke: 3.0
            }
        ));
        assert!(matches!(decode(1), Feedback::Leaf(_, 1.0)));
        assert!(
            matches!(decode(2), Feedback::Chemical(s) if s.position==[10,20] && s.water_position==[2,3] && s.amount==1.0 && s.tick==9)
        );
        assert!(matches!(
            decode(3),
            Feedback::Bubble(u32::MAX, 1.0, 2.0, [3.0, 4.0])
        ));
        assert!(matches!(
            decode(4 | (127 << 8)),
            Feedback::Rain(u32::MAX, true, [2.0, 3.0])
        ));
        assert!(
            matches!(decode(9), Feedback::RainSweep([10, 20, -1, 9], true, [2.0, 3.0], stop) if stop == 4)
        );
        assert!(matches!(
            decode(5),
            Feedback::Insect {
                id: u32::MAX,
                position: [10.0, 20.0],
                heat: 1.0,
                water: 2.0
            }
        ));
        assert!(matches!(
            decode(6),
            Feedback::Enemy {
                id: u32::MAX,
                velocity: [3.0, 4.0],
                ..
            }
        ));
        assert!(matches!(
            decode(7 | (2047 << 20)),
            Feedback::Spark(u32::MAX, true)
        ));
        assert!(
            matches!(decode(8), Feedback::PlayerWater(s) if s.position==[10.0,20.0] && s.velocity==[3.0,4.0] && s.fraction==1.0 && s.tick==9)
        );
    }
}
