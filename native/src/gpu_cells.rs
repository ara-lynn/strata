//! Game-side scheduling/confirmation for GPU cell proposals. World remains the
//! committed authority; failed/stale proposals must never subtract material.
use crate::{
    gpu_grains::supported_profile,
    particle_contacts::SolidQuery,
    simulation::{Grain, Simulation},
};
pub const EVENT_CAPACITY: usize = 4096;
#[derive(Clone)]
pub struct Batch {
    pub tick: u64,
    pub rect: [i32; 4],
    pub tiles: [i32; 4],
    pub active: [u32; 224],
}
#[derive(Default)]
pub struct Cells {
    pub enabled: bool,
    pub batch: Option<Batch>,
    pub released: u64,
    pub moved: u64,
    pub rejected: u64,
    pub overflow: u64,
}
pub fn supported(mat: u8) -> bool {
    static POLICIES: std::sync::OnceLock<[bool; 256]> = std::sync::OnceLock::new();
    matches!(mat, 3 | 4 | 5 | 7)
        && supported_profile(mat)
        && POLICIES.get_or_init(|| {
            std::array::from_fn(|i| {
                let catalog_lease = crate::catalog::get();
                let m = catalog_lease.material(i as u8);
                m.loose && m.slump_depth <= 16
            })
        })[usize::from(mat)]
}
pub fn period(mat: u8) -> u32 {
    match mat {
        3 => 1,
        4 => 2,
        5 => 4,
        7 => 12,
        _ => 1,
    }
}
pub fn safe_tile(s: &Simulation, tx: i32, ty: i32, contacts: &impl SolidQuery) -> bool {
    if !s.physics.fields.is_empty() || !s.physics.flows.is_empty() {
        return false;
    }
    let lo = [tx * 32 - 4, ty * 32 - 4];
    let hi = [tx * 32 + 35, ty * 32 + 51];
    if !s.free_camera
        && s.player.x >= lo[0] as f32 - 12.0
        && s.player.x <= hi[0] as f32 + 12.0
        && s.player.y + 21.0 >= lo[1] as f32
        && s.player.y - 20.0 <= hi[1] as f32
    {
        return false;
    }
    if s.buildings.houses.iter().any(|h| {
        h.x <= hi[0]
            && h.y <= hi[1]
            && h.x + h.plan.width as i32 > lo[0]
            && h.y + h.plan.height as i32 > lo[1]
    }) {
        return false;
    }
    !contacts.may_overlap_cells(lo, hi)
}
impl Simulation {
    pub fn confirm_gpu_cells(&mut self, values: Vec<crate::engine::gpu_particles::Particle>) {
        let mut safe = std::collections::HashMap::new();
        for p in values {
            let tile = (
                (p.motion[0] as i32).div_euclid(32),
                (p.motion[1] as i32).div_euclid(32),
            );
            let eligible = *safe
                .entry(tile)
                .or_insert_with(|| safe_tile(self, tile.0, tile.1, &self.physics));
            self.apply_gpu_cell(p, eligible);
        }
    }
    pub fn confirm_gpu_cell(&mut self, p: crate::engine::gpu_particles::Particle) {
        let eligible = safe_tile(
            self,
            (p.motion[0] as i32).div_euclid(32),
            (p.motion[1] as i32).div_euclid(32),
            &self.physics,
        );
        self.apply_gpu_cell(p, eligible);
    }
    fn apply_gpu_cell(&mut self, p: crate::engine::gpu_particles::Particle, eligible: bool) {
        let x = p.motion[0] as i32;
        let y = p.motion[1] as i32;
        if p.meta[2] == 4 {
            self.gpu_grains.cells.overflow += 1;
            self.wake_gpu_cell_rect([x, y, p.motion[2] as i32, p.motion[3] as i32]);
            return;
        }
        let mat = p.meta[0] as u8;
        let side = p.motion[2] as i32;
        let camera = self.camera.map(|v| v as i32 - 8);
        if x < camera[0] || y < camera[1] || x >= camera[0] + 416 || y >= camera[1] + 316 {
            self.wake_gpu_cell_rect([x, y, 1, 1]);
            self.gpu_grains.cells.rejected += 1;
            return;
        }
        if !supported(mat)
            || self.world.get(x, y) != Some(mat)
            || !eligible
            || self.buildings.contains(x, y)
        {
            self.gpu_grains.cells.rejected += 1;
            return;
        }
        let air = |xx, yy| self.world.get(xx, yy) == Some(0) && !self.physics.cell_overlap(xx, yy);
        let valid = match p.meta[2] {
            1 => air(x, y + 1),
            2 => {
                (side == -1 || side == 1)
                    && crate::granular::downhill(&self.world, &self.physics, x, y, mat, false, side)
                        == Some(side)
            }
            3 => (side == -1 || side == 1) && mat != 7 && air(x + side, y) && air(x + side, y + 1),
            _ => false,
        };
        if !valid {
            self.gpu_grains.cells.rejected += 1;
            return;
        }
        if p.meta[2] == 3 {
            self.world.set(x, y, 0);
            self.world.set(x + side, y + 1, mat);
            self.gpu_grains.cells.moved += 1;
        } else {
            let n = crate::noise::Noise(self.world.terrain.seed);
            let g = Grain {
                mat,
                ember: 0.0,
                burning: 0.0,
                color: self.world.color(x, y),
                seed: n.hash(x, y ^ (self.tick as i32)).max(1),
                x: x as f32
                    + 0.5
                    + if p.meta[2] == 2 {
                        side as f32 * 0.65
                    } else {
                        0.0
                    },
                y: y as f32 + 0.5,
                vx: if p.meta[2] == 2 {
                    side as f32 * 22.0
                } else {
                    (n.hash(x, y) % 11) as f32 - 5.0
                },
                vy: if p.meta[2] == 2 {
                    12.0
                } else {
                    (n.hash(x, y + 19) % 9) as f32
                },
            };
            // Reserve ownership first. Exhaustion leaves the source untouched.
            if self.gpu_grains.enroll(g).is_err() {
                self.wake_gpu_cell_rect([x, y, 1, 1]);
                return;
            }
            if let Some((_, state)) = self.gpu_grains.spawns.last_mut() {
                state.meta[2] = 0;
            }
            self.world.set(x, y, 0);
            self.gpu_grains.cells.released += 1;
        }
        self.invalidate_gpu_cell_support(x, y);
    }
}
