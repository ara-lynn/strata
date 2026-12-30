//! Game-side metadata and CPU/GPU ownership handoff. Positions of leased grains
//! are authoritative on GPU; this pool must never be advanced by CPU transport.
use crate::{engine::slot_pool::SlotPool, simulation::Grain};
pub const CAPACITY: usize = 16384;
#[derive(Default)]
pub struct Flights {
    pub cells: crate::gpu_cells::Cells,
    pub enabled: bool,
    pub region: Option<[f32; 4]>,
    pub checkpoint: bool,
    pub leases: SlotPool<Grain>,
    pub spawns: Vec<(u32, crate::engine::gpu_particles::Particle)>,
    pub blasts: Vec<[f32; 4]>,
    pub history: Vec<(u64, [f32; 4])>,
    pub returned: usize,
    pub settled: usize,
}
impl Flights {
    pub fn eligible(&self, g: &Grain) -> bool {
        self.enabled
            && self
                .region
                .is_some_and(|r| g.x >= r[0] && g.y >= r[1] && g.x < r[2] && g.y < r[3])
            && !self.checkpoint
            && matches!(g.mat, 3 | 4 | 5 | 7)
            && g.burning == 0.0
            && g.vx.abs().max(g.vy.abs()) > 12.0
            && g.vx.abs().max(g.vy.abs()) <= 10000.0
            && supported_profile(g.mat)
            && self.leases.len() < CAPACITY
    }
    pub fn enroll(&mut self, g: Grain) -> Result<(), Grain> {
        let motion = [g.x, g.y, g.vx, g.vy];
        let mat = g.mat;
        let color = g.color;
        let ticket = self.leases.insert(g, CAPACITY)?;
        self.spawns.push((
            ticket,
            crate::engine::gpu_particles::Particle {
                motion,
                meta: [u32::from(mat), ticket, 131072, color],
            },
        ));
        Ok(())
    }
    pub fn accept(&mut self, p: crate::engine::gpu_particles::Particle) -> Option<Grain> {
        let mut g = self.leases.take(p.meta[1])?;
        [g.x, g.y, g.vx, g.vy] = p.motion;
        self.returned += 1;
        Some(g)
    }
}

/// Compatibility accessor. Production batch paths borrow the dense table once.
pub fn blast_response(mat: u8) -> f32 {
    crate::catalog::get().particle_blast_responses()[usize::from(mat)]
}
impl Flights {
    pub fn late_impulses(&self, g: &mut Grain, after: u64) {
        self.late_impulses_with_response(g, after, blast_response(g.mat));
    }
    /// Caller supplies its frozen material response; no catalog access per grain
    /// or historical command in the GPU feedback loop.
    pub fn late_impulses_with_response(&self, g: &mut Grain, after: u64, response: f32) {
        for &(tick, b) in &self.history {
            if tick > after {
                let dx = g.x - b[0];
                let dy = g.y - b[1];
                let d = dx.hypot(dy).max(1.0);
                if d < b[2] * 3.0 {
                    let f = (1.0 - d / (b[2] * 3.0)) * b[3] * response;
                    g.vx += dx / d * f;
                    g.vy += dy / d * f;
                }
            }
        }
    }
}

pub(crate) fn supported_profile(mat: u8) -> bool {
    static PROFILES: std::sync::OnceLock<[bool; 256]> = std::sync::OnceLock::new();
    PROFILES.get_or_init(|| {
        let c = crate::catalog::get();
        std::array::from_fn(|i| {
            let m = c.material(i as u8);
            c.particle_flutter_table()[i].is_none()
                && m.acceleration[1] == 0.0
                && m.terminal_speed[1] == 0.0
                && c.materials
                    .iter()
                    .find(|m| usize::from(m.id) == i)
                    .is_some_and(|m| m.glow.intensity == 0.0)
        })
    })[usize::from(mat)]
}
