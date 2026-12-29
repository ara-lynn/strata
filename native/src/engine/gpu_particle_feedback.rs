//! Bounded ordered asynchronous GPU event/snapshot readback with retained retries.
use super::gpu_particles::Particle;
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc,
};
use wgpu::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Events,
    Snapshot,
}
struct Pending {
    slot: usize,
    tick: u64,
    kind: Kind,
    size: u64,
}
type Packet = std::result::Result<Vec<Particle>, String>;
pub struct ParticleFeedback {
    #[cfg(debug_assertions)]
    pub fail_next: std::cell::Cell<bool>,
    buffers: Vec<Buffer>,
    free: Vec<usize>,
    pending: BTreeMap<u64, Pending>,
    completed: BTreeMap<u64, Vec<Particle>>,
    failed: BTreeSet<u64>,
    tx: mpsc::Sender<(u64, Packet)>,
    rx: mpsc::Receiver<(u64, Packet)>,
    sequence: u64,
}
impl ParticleFeedback {
    pub fn new(device: &Device, capacity: usize) -> Self {
        let buffers = (0..3)
            .map(|_| {
                device.create_buffer(&BufferDescriptor {
                    label: Some("reusable GPU particle readback"),
                    size: (16 + capacity * 32) as u64,
                    usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        Self {
            #[cfg(debug_assertions)]
            fail_next: std::cell::Cell::new(false),
            buffers,
            free: vec![2, 1, 0],
            pending: BTreeMap::new(),
            completed: BTreeMap::new(),
            failed: BTreeSet::new(),
            tx,
            rx,
            sequence: 0,
        }
    }
    pub fn available(&self) -> bool {
        !self.free.is_empty()
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
    pub fn due(&self, target: u64) -> bool {
        self.pending
            .values()
            .any(|p| p.tick.saturating_add(2) <= target)
    }
    pub fn request(
        &mut self,
        device: &Device,
        queue: &Queue,
        source: &Buffer,
        size: u64,
        tick: u64,
        kind: Kind,
    ) -> bool {
        let Some(slot) = self.free.pop() else {
            return false;
        };
        self.sequence += 1;
        let sequence = self.sequence;
        let mut e = device.create_command_encoder(&Default::default());
        e.copy_buffer_to_buffer(source, 0, &self.buffers[slot], 0, size);
        queue.submit([e.finish()]);
        self.pending.insert(
            sequence,
            Pending {
                slot,
                tick,
                kind,
                size,
            },
        );
        self.map(sequence);
        true
    }
    fn map(&self, sequence: u64) {
        let p = &self.pending[&sequence];
        let buffer = self.buffers[p.slot].clone();
        let copy = buffer.clone();
        let size = p.size;
        let kind = p.kind;
        let tx = self.tx.clone();
        #[cfg(debug_assertions)]
        let fail = self.fail_next.replace(false);
        #[cfg(not(debug_assertions))]
        let fail = false;
        buffer.slice(..size).map_async(MapMode::Read, move |r| {
            let out = r.map_err(|e| e.to_string()).and_then(|()| {
                let data = copy
                    .slice(..size)
                    .get_mapped_range()
                    .map_err(|e| e.to_string())?;
                let parse = || -> Result<Vec<Particle>> {
                    ensure!(!fail, "injected GPU particle readback failure");
                    let (count, offset) = if kind == Kind::Events {
                        let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
                        ensure!(
                            count <= (data.len() - 16) / 32,
                            "GPU particle event overflow"
                        );
                        (count, 16)
                    } else {
                        (data.len() / 32, 0)
                    };
                    let mut values = Vec::with_capacity(count);
                    for bytes in data[offset..].as_chunks::<32>().0.iter().take(count) {
                        let p: Particle = bytemuck::pod_read_unaligned(bytes);
                        ensure!(
                            p.motion
                                .iter()
                                .all(|v| v.is_finite() && v.abs() <= 2_000_000.0)
                                && p.meta[0] < 256,
                            "invalid GPU particle record"
                        );
                        ensure!(
                            kind == Kind::Snapshot || p.meta[1] != 0,
                            "zero GPU particle ticket"
                        );
                        values.push(p);
                    }
                    values.sort_unstable_by_key(|p| p.meta[1]);
                    Ok(values)
                };
                let out = parse().map_err(|e| e.to_string());
                drop(data);
                out
            });
            copy.unmap();
            let _ = tx.send((sequence, out));
        });
    }
    pub fn collect(
        &mut self,
        target: u64,
        checkpoint: bool,
    ) -> Result<Vec<(u64, Kind, Vec<Particle>)>> {
        let retry: Vec<_> = std::mem::take(&mut self.failed).into_iter().collect();
        for sequence in retry {
            self.map(sequence);
        }
        while let Ok((sequence, result)) = self.rx.try_recv() {
            match result {
                Ok(values) => {
                    self.completed.insert(sequence, values);
                }
                Err(error) => {
                    self.failed.insert(sequence);
                    return Err(anyhow::anyhow!(error));
                }
            }
        }
        let mut out = Vec::new();
        while let Some((&sequence, p)) = self.pending.first_key_value() {
            if !checkpoint && p.kind == Kind::Events && p.tick.saturating_add(2) > target {
                break;
            }
            let Some(values) = self.completed.remove(&sequence) else {
                break;
            };
            let p = self.pending.remove(&sequence).unwrap();
            self.free.push(p.slot);
            out.push((p.tick, p.kind, values));
        }
        Ok(out)
    }
}
