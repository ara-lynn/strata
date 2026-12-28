//! Exact sprite fragments use existing Rapier rasters; blood is bounded cosmetic feedback.
use crate::{
    fracture::Raster,
    physics::{PX, Physics},
    simulation::Grain,
    weapons::Spark,
};
use rapier2d::prelude::Vector;
#[derive(Clone)]
pub struct Burst {
    pub kind: crate::kikimora::Kind,
    pub position: [f32; 2],
    pub frame: u32,
    pub right: bool,
    pub source: [f32; 2],
    pub radius: f32,
}
impl Burst {
    pub fn pieces(&self) -> Vec<Raster> {
        let fox = self.kind == crate::kikimora::Kind::Fox;
        let atlas = match self.kind {
            crate::kikimora::Kind::Fox => crate::fox::atlas(),
            crate::kikimora::Kind::Leshy => crate::leshy::atlas(),
            crate::kikimora::Kind::Kikimora => crate::kikimora::atlas(),
            crate::kikimora::Kind::Poludnitsa => crate::poludnitsa::atlas(),
            crate::kikimora::Kind::Hare => crate::hare::atlas(),
            crate::kikimora::Kind::Wolf => crate::wolf::atlas(),
            crate::kikimora::Kind::Raven => crate::raven::atlas(),
            crate::kikimora::Kind::Magpie => crate::magpie::atlas(),
        };
        let [width, height] = self.kind.frame_size();
        let foot = self.kind.foot_adjust(self.frame) as i32;
        let seeds = if fox {
            [[5, 5], [12, 7], [19, 7], [5, 11], [13, 11], [16, 4]]
        } else if self.kind == crate::kikimora::Kind::Poludnitsa {
            [[14, 7], [14, 18], [5, 20], [23, 20], [10, 33], [20, 33]]
        } else {
            [[10, 4], [8, 11], [3, 15], [16, 14], [8, 23], [15, 7]]
        };
        let mut groups: [Vec<(usize, usize, u32)>; 6] = Default::default();
        for y in 0..height {
            for x in 0..width {
                let sx = if self.right { width - 1 - x } else { x };
                let rgba = atlas[self.frame as usize * width * height + y * width + sx];
                if rgba >> 24 == 0 {
                    continue;
                }
                let group = (0..6)
                    .min_by_key(|&i| {
                        (x as i32 - seeds[i][0]).pow(2) + (y as i32 - seeds[i][1]).pow(2)
                    })
                    .unwrap();
                groups[group].push((x, y, rgba & 0xffffff));
            }
        }
        groups
            .into_iter()
            .filter(|g| !g.is_empty())
            .map(|g| {
                let x0 = g.iter().map(|p| p.0).min().unwrap();
                let x1 = g.iter().map(|p| p.0).max().unwrap();
                let y0 = g.iter().map(|p| p.1).min().unwrap();
                let y1 = g.iter().map(|p| p.1).max().unwrap();
                let w = x1 - x0 + 1;
                let h = y1 - y0 + 1;
                let mut r = Raster {
                    width: w,
                    height: h,
                    origin: [
                        self.position[0].floor() as i32 - width as i32 / 2 + x0 as i32,
                        self.position[1].floor() as i32
                            - (height as i32 - self.kind.height() as i32)
                            + foot
                            + y0 as i32,
                    ],
                    cells: vec![0; w * h],
                    colors: vec![0; w * h],
                    trunk: Vec::new(),
                };
                for (x, y, c) in g {
                    let i = (y - y0) * w + x - x0;
                    r.cells[i] = 8;
                    r.colors[i] = c;
                }
                r
            })
            .collect()
    }
}
struct Trail {
    id: u32,
    left: f32,
}
#[derive(Default)]
pub struct BloodTrails {
    trails: Vec<Trail>,
    pending_ignitions: Vec<crate::fire::Fuel>,
}
impl BloodTrails {
    pub fn spawn(&mut self, burst: Burst, physics: &mut Physics, grains: &mut Vec<Grain>) {
        for (i, r) in burst.pieces().into_iter().enumerate() {
            let centre = [
                r.origin[0] as f32 + r.width as f32 * 0.5,
                r.origin[1] as f32 + r.height as f32 * 0.5,
            ];
            let d = [
                centre[0] - burst.source[0] + (i as f32 - 2.5) * 2.0,
                centre[1] - burst.source[1] - 5.0,
            ];
            let length = d[0].hypot(d[1]).max(1.0);
            let strength = (burst.radius * 7.5).clamp(180.0, 420.0);
            let velocity = [
                d[0] / length * strength,
                (d[1] / length * strength - 100.0).min(-140.0),
            ];
            if let Some(id) = physics.spawn_raster(r.clone()) {
                let p = physics.props.iter().find(|p| p.id == id).unwrap();
                let b = &mut physics.scene.bodies[p.handle];
                b.set_linvel(Vector::new(velocity[0] / PX, velocity[1] / PX), true);
                b.set_angvel((i as f32 - 2.5) * 2.2, true);
                if burst.kind == crate::kikimora::Kind::Poludnitsa {
                    let occupied: Vec<_> = r
                        .cells
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| **m != 0)
                        .map(|(i, _)| i)
                        .collect();
                    for fraction in [0, 1, 2] {
                        let at = occupied[(occupied.len() - 1) * fraction / 2];
                        self.pending_ignitions.push(crate::fire::Fuel::Body(
                            id,
                            (at % r.width) as i32,
                            (at / r.width) as i32,
                        ));
                    }
                }
                if self.trails.len() < 96 {
                    self.trails.push(Trail { id, left: 1.4 });
                }
            } else {
                for y in 0..r.height {
                    for x in 0..r.width {
                        let at = y * r.width + x;
                        if r.cells[at] == 0 || grains.len() >= 24000 {
                            continue;
                        }
                        grains.push(Grain {
                            x: (r.origin[0] + x as i32) as f32,
                            y: (r.origin[1] + y as i32) as f32,
                            vx: velocity[0],
                            vy: velocity[1],
                            mat: 7,
                            color: r.colors[at],
                            seed: (i * 123 + x + y * r.width) as u32 + 1,
                            ember: 0.0,
                            burning: 0.0,
                        });
                    }
                }
            }
        }
    }
    pub fn ignite_new(&mut self, fire: &mut crate::fire::FireSystem) {
        for fuel in self.pending_ignitions.drain(..) {
            fire.ignite(fuel);
        }
    }
    pub fn step(
        &mut self,
        physics: &Physics,
        sparks: &mut Vec<Spark>,
        camera: [f32; 2],
        tick: u64,
        dt: f32,
    ) {
        self.trails.retain_mut(|t| {
            t.left -= dt;
            if t.left <= 0.0 {
                return false;
            }
            let Some(p) = physics.props.iter().find(|p| p.id == t.id) else {
                return false;
            };
            let Some(b) = physics.scene.bodies.get(p.handle) else {
                return false;
            };
            let pos = b.translation() * PX;
            let v = b.linvel() * PX;
            if pos.x < camera[0] - 48.0
                || pos.x > camera[0] + 448.0
                || pos.y < camera[1] - 48.0
                || pos.y > camera[1] + 348.0
            {
                return false;
            }
            if (tick + t.id as u64).is_multiple_of(3) && sparks.len() < 2048 {
                sparks.push(Spark {
                    water_id: 0,
                    x: pos.x,
                    y: pos.y,
                    vx: v.x * 0.12 + (tick % 7) as f32 - 3.0,
                    vy: v.y * 0.12 + 12.0,
                    life: 0.3,
                    kind: 52,
                });
            }
            true
        });
    }
    pub fn len(&self) -> usize {
        self.trails.len()
    }
    pub fn is_empty(&self) -> bool {
        self.trails.is_empty()
    }
}
