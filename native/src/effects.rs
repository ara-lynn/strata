//! Bounded transient lights and smoke; cosmetic effects never modify world mass.
use crate::fire::FireSource;
#[derive(Clone)]
pub struct Flash {
    pub position: [f32; 2],
    pub radius: f32,
    pub color: [f32; 3],
    pub energy: f32,
    pub life: f32,
    duration: f32,
}
#[derive(Clone, Debug)]
pub struct Shockwave {
    pub position: [f32; 2],
    pub radius: f32,
    pub age: f32,
    pub duration: f32,
    pub strength: f32,
}
#[derive(Default)]
pub struct Effects {
    pub flashes: Vec<Flash>,
    pub shockwaves: Vec<Shockwave>,
    smoke: Vec<([f32; 2], f32, f32)>,
}
impl Effects {
    pub fn flash(
        &mut self,
        position: [f32; 2],
        radius: f32,
        color: [f32; 3],
        energy: f32,
        duration: f32,
    ) {
        if self.flashes.len() >= 32 {
            self.flashes.remove(0);
        }
        self.flashes.push(Flash {
            position,
            radius,
            color,
            energy,
            life: duration,
            duration,
        });
    }
    pub fn muzzle(&mut self, p: [f32; 2]) {
        self.flash(p, 48.0, [1.0, 0.69, 0.3], 2.8, 0.065);
    }
    pub fn impact(&mut self, p: [f32; 2], radius: f32) {
        let large = radius > 6.0;
        self.flash(
            p,
            if large { radius * 5.0 } else { 24.0 },
            [1.0, 0.46, 0.12],
            if large { 6.0 } else { 1.6 },
            if large { 0.28 } else { 0.075 },
        );
        if large {
            if self.shockwaves.len() >= 8 {
                self.shockwaves.remove(0);
            }
            self.shockwaves.push(Shockwave {
                position: p,
                radius: (radius * 7.0).clamp(40.0, 256.0),
                age: 0.0,
                duration: 0.42,
                strength: (radius * 0.18).clamp(1.5, 5.0),
            });
        }
        if large && self.smoke.len() < 32 {
            self.smoke.push((p, radius * 0.45, 0.32));
        }
    }
    pub fn step(&mut self, dt: f32) {
        self.shockwaves.retain_mut(|w| {
            w.age += dt;
            w.age < w.duration
        });
        self.flashes.retain_mut(|f| {
            f.life -= dt;
            f.life > 0.0
        });
        self.smoke.retain_mut(|s| {
            s.2 -= dt;
            s.2 > 0.0
        });
    }
    pub fn lights(&self, camera: [f32; 2]) -> Vec<[f32; 8]> {
        self.flashes
            .iter()
            .rev()
            .filter(|f| {
                f.position[0] + f.radius > camera[0]
                    && f.position[0] - f.radius < camera[0] + 400.0
                    && f.position[1] + f.radius > camera[1]
                    && f.position[1] - f.radius < camera[1] + 300.0
            })
            .take(6)
            .map(|f| {
                let fade = (f.life / f.duration).clamp(0.0, 1.0).powf(1.6);
                [
                    f.position[0],
                    f.position[1],
                    f.radius,
                    f.energy * fade,
                    f.color[0],
                    f.color[1],
                    f.color[2],
                    if f.radius > 60.0 && f.duration > 0.1 {
                        3.0
                    } else {
                        2.0
                    },
                ]
            })
            .collect()
    }
    pub fn smoke_sources(&self) -> impl Iterator<Item = FireSource> + '_ {
        self.smoke.iter().map(|(p, r, _)| FireSource {
            position: [p[0], p[1], *r, 0.0],
            flow: [0.0, -24.0, 0.0, 0.0],
        })
    }
}
