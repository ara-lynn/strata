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
struct Smoke {
    position: [f32; 2],
    radius: f32,
    life: f32,
    velocity: [f32; 2],
}
pub struct Effects {
    presets: crate::effect_data::CompiledEffects,
    pub flashes: Vec<Flash>,
    pub shockwaves: Vec<Shockwave>,
    smoke: Vec<Smoke>,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            presets: crate::game_data::live().effects,
            flashes: Vec::new(),
            shockwaves: Vec::new(),
            smoke: Vec::new(),
        }
    }
}
impl Effects {
    pub fn motion_wind(&self) -> crate::engine::air_wake::Profile {
        self.presets.data().motion_wind
    }
    pub fn motion_air(&self) -> &crate::engine::refraction::Profile {
        &self.presets.data().motion_air
    }
    /// Future emissions use this validated snapshot; live effects retain their
    /// original lifetime, radiance, shape and smoke velocity.
    pub fn set_presets(&mut self, presets: crate::effect_data::CompiledEffects) {
        self.presets = presets;
    }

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
        let preset = self.presets.data().muzzle;
        let f = preset.flash;
        self.flash(p, preset.radius, f.color, f.energy, f.duration);
    }
    pub fn impact(&mut self, p: [f32; 2], radius: f32) {
        let preset = self.presets.data().impact;
        let large = radius > preset.large_threshold;
        let f = if large {
            preset.large_flash
        } else {
            preset.small_flash
        };
        self.flash(
            p,
            if large {
                radius * preset.large_radius_scale
            } else {
                preset.small_radius
            },
            f.color,
            f.energy,
            f.duration,
        );
        if large {
            if self.shockwaves.len() >= 8 {
                self.shockwaves.remove(0);
            }
            let w = preset.wave;
            self.shockwaves.push(Shockwave {
                position: p,
                radius: (radius * w.radius_scale).clamp(w.radius_range[0], w.radius_range[1]),
                age: 0.0,
                duration: w.duration,
                strength: (radius * w.strength_scale)
                    .clamp(w.strength_range[0], w.strength_range[1]),
            });
        }
        if large && self.smoke.len() < 32 {
            let s = preset.smoke;
            self.smoke.push(Smoke {
                position: p,
                radius: radius * s.radius_scale,
                life: s.duration,
                velocity: s.velocity,
            });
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
            s.life -= dt;
            s.life > 0.0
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
        self.smoke.iter().map(|s| FireSource {
            position: [s.position[0], s.position[1], s.radius, 0.0],
            flow: [s.velocity[0], s.velocity[1], 0.0, 0.0],
        })
    }
}
