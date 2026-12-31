//! Local rain patches and cave drips. Water enters the same conservative GPU solver.
use crate::{noise::Noise, world::World};
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Drop {
    #[serde(skip)]
    id: u32,
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    #[serde(default, skip_serializing_if = "not_forced")]
    forced: bool,
    #[serde(skip)]
    forecast_velocity: [f32; 2],
}
fn not_forced(v: &bool) -> bool {
    !*v
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Weather {
    #[serde(skip)]
    pub surface: crate::rain_surface::RainSurface,
    pub enabled: bool,
    pub drops: Vec<Drop>,
    #[serde(skip)]
    pub wet_cells: std::collections::HashSet<(i32, i32)>,
}
impl Default for Weather {
    fn default() -> Self {
        Self {
            surface: Default::default(),
            enabled: true,
            drops: Vec::new(),
            wet_cells: Default::default(),
        }
    }
}
impl Weather {
    pub fn raining_at(&self, world: &World, position: [f32; 2]) -> bool {
        self.raining_at_profile(world, position, crate::weather_data::get())
    }
    fn raining_at_profile(
        &self,
        world: &World,
        position: [f32; 2],
        recipe: &crate::weather_data::CompiledWeather,
    ) -> bool {
        let p = &recipe.profile;
        let r = &p.rain;
        self.enabled
            && r.enabled
            && !crate::snow::region(position[0] as i32)
            && position[1] < (world.terrain.surface(position[0] as i32) + r.surface_margin) as f32
            && if world.terrain.generation_version() >= 6 && r.region.is_some() {
                let [a, b] = r.region.unwrap();
                position[0] >= a as f32 && position[0] < b as f32
            } else {
                Noise(world.terrain.seed ^ p.noise_salt)
                    .sample(position[0] as f64 * r.patch_scale, r.patch_y)
                    > r.patch_threshold
            }
    }
    pub fn reset_transient(&mut self) {
        self.surface = Default::default();
        for d in &mut self.drops {
            d.id = 0;
        }
    }
    pub fn step(
        &mut self,
        world: &World,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        pours: &mut Vec<[i32; 4]>,
    ) {
        self.step_with_objects(world, |_, _| false, camera, tick, wind, pours);
    }
    pub fn step_with_objects(
        &mut self,
        world: &World,
        object_solid: impl Fn(f32, f32) -> bool,
        camera: [f32; 2],
        tick: u64,
        wind: f32,
        pours: &mut Vec<[i32; 4]>,
    ) {
        self.step_with_forces(world, object_solid, camera, (tick, wind), pours, None);
    }
    pub fn step_with_forces(
        &mut self,
        world: &World,
        object_solid: impl Fn(f32, f32) -> bool,
        camera: [f32; 2],
        (tick, wind): (u64, f32),
        pours: &mut Vec<[i32; 4]>,
        forces: Option<crate::engine::fields::ForceSources<'_>>,
    ) {
        self.wet_cells.clear();
        self.surface.begin(tick);
        let recipe = crate::weather_data::get();
        let p = &recipe.profile;
        let rain_profile = &p.rain;
        let drips = &p.drips;
        let n = Noise(world.terrain.seed ^ p.noise_salt);
        if self.enabled && self.drops.len() < p.max_drops {
            for i in 0..rain_profile.attempts_per_tick as i32 {
                let h = n.hash(tick as i32, i);
                let x = camera[0] - 30.0 + (h % 460) as f32;
                let y = camera[1] - 5.0;
                let rain = self.raining_at_profile(world, [x, y], recipe);
                if rain
                    && y < (world.terrain.surface(x as i32) - rain_profile.spawn_clearance) as f32
                    && world.get(x as i32, y as i32) == Some(0)
                    && !object_solid(x, y)
                {
                    self.drops.push(Drop {
                        id: 0,
                        x,
                        y,
                        vx: wind * rain_profile.initial_wind_scale,
                        vy: rain_profile.initial_fall_speed
                            + (h % rain_profile.speed_variants) as f32,
                        life: rain_profile.lifetime,
                        forced: false,
                        forecast_velocity: [0.0; 2],
                    });
                }
            }
            if drips.enabled && tick.is_multiple_of(drips.period_ticks) {
                let h = n.hash(tick as i32, drips.hash_lane);
                let x = camera[0] + (h % 400) as f32;
                for dy in 0..300 {
                    let y = camera[1] as i32 + dy;
                    if y > world.terrain.surface(x as i32) + drips.min_depth
                        && world.get(x as i32, y) == Some(0)
                        && !object_solid(x, y as f32)
                        && world
                            .get(x as i32, y - 1)
                            .is_some_and(|m| recipe.supports_drip(m))
                    {
                        self.drops.push(Drop {
                            id: 0,
                            x,
                            y: y as f32,
                            vx: 0.0,
                            vy: drips.initial_fall_speed,
                            life: drips.lifetime,
                            forced: false,
                            forecast_velocity: [0.0; 2],
                        });
                        break;
                    }
                }
            }
        }
        for d in &mut self.drops {
            if d.id == 0 {
                self.surface.serial = self.surface.serial.wrapping_add(1).max(1);
                d.id = self.surface.serial;
            }
        }
        let catalog_lease = crate::catalog::get();
        let profile = catalog_lease.material_profile(255);
        let center = [camera[0] + 200.0, camera[1] + 150.0];
        let radial = forces.is_some_and(|f| {
            f.fields
                .intersects_circle(center, 360.0, profile.field_response, None)
        });
        let flowing = profile.flow_response.linear_drag > 0.0
            && forces.is_some_and(|f| f.flows.intersects_circle(center, 360.0, None));
        self.drops.retain_mut(|d| {
            d.life -= 1.0 / 60.0;
            let (key, _) = World::location(d.x.floor() as i32, d.y.floor() as i32);
            let gpu_owned = world.chunks.get(&key).is_some_and(|c| c.water_on_gpu);
            let sample = self
                .surface
                .samples
                .get(&d.id)
                .copied()
                .filter(|s| s.tick <= tick && tick - s.tick <= 6);
            let acceleration = if radial {
                self.surface.force_queries[0] += 1;
                forces
                    .unwrap()
                    .fields
                    .acceleration([d.x, d.y], profile.field_response, None)
            } else {
                [0.0; 2]
            };
            let medium = if flowing {
                self.surface.force_queries[1] += 1;
                forces.unwrap().flows.sample([d.x, d.y], None)
            } else {
                Default::default()
            };
            d.forced |= acceleration != [0.0; 2] || medium.coverage > 0.0;
            if d.forced {
                d.x = (d.x * 128.0).floor() / 128.0;
                d.y = (d.y * 128.0).floor() / 128.0;
                let mut velocity = [d.vx + (wind * 1.5 - d.vx) * 0.025, (d.vy + 3.5).min(220.0)];
                for i in 0..2 {
                    velocity[i] += acceleration[i] / 60.0;
                }
                let delta =
                    medium.delta_velocity(velocity, profile.flow_response.linear_drag / 60.0);
                d.forecast_velocity =
                    std::array::from_fn(|i| (velocity[i] + delta[i]).clamp(-240.0, 240.0));
                let from = [d.x, d.y];
                let alive = advance_forced(
                    d,
                    world,
                    &object_solid,
                    sample,
                    pours,
                    &mut self.surface,
                    camera,
                );
                crate::engine::grid_traversal::trace(from, [d.x, d.y], |q| {
                    self.wet_cells
                        .insert((q[0].div_euclid(4), q[1].div_euclid(4)));
                    false
                });
                return alive;
            }
            // Newly streamed drops wait for their first forecast above the viewport.
            // This keeps even a one-cell puddle from being crossed before readback.
            if gpu_owned && sample.is_none() {
                return d.life > 0.0;
            }

            d.vx += (wind * 1.5 - d.vx) * 0.025;
            d.vy = (d.vy + 3.5).min(220.0);
            let steps = (d.vx.hypot(d.vy) / 60.0).ceil().max(1.0) as usize;
            for _ in 0..steps {
                let x = d.x + d.vx / (60.0 * steps as f32);
                let y = d.y + d.vy / (60.0 * steps as f32);
                self.wet_cells
                    .insert(((x / 4.0).floor() as i32, (y / 4.0).floor() as i32));
                let mut water_hit = sample
                    .and_then(|s| s.hit)
                    .filter(|p| p[1] <= y + 0.05 && (p[0] - x).abs() < 3.5);
                let (key, offset) = World::location(x.floor() as i32, y.floor() as i32);
                if water_hit.is_none()
                    && let Some(c) = world.chunks.get(&key)
                    && !c.water_on_gpu
                    && c.water[offset] > 0.05
                {
                    let surface = y.floor() + 1.0 - c.water[offset].min(1.0);
                    if y >= surface {
                        water_hit = Some([x, surface]);
                    }
                }
                if let Some(point) = water_hit
                    && !world.solid(point[0].floor() as i32, point[1].floor() as i32)
                    && !object_solid(point[0], point[1])
                {
                    if pours.len() >= 64 {
                        return d.life > 0.0;
                    }
                    pours.push([point[0].floor() as i32, point[1].floor() as i32, 0, 256]);
                    self.surface.impact(point, d.vx);
                    return false;
                }
                if world.solid(x.floor() as i32, y.floor() as i32) || object_solid(x, y) {
                    if pours.len() < 64 {
                        // Deposit in a free water cell above/beside the impact,
                        // rather than injecting water inside a rotated prop.
                        let length = d.vx.hypot(d.vy).max(1.0);
                        for back in 0..=4 {
                            let px = (d.x - d.vx / length * back as f32).floor() as i32;
                            let py = (d.y - d.vy / length * back as f32).floor() as i32;
                            if world.get(px, py) == Some(0)
                                && !object_solid(px as f32 + 0.5, py as f32 + 0.5)
                            {
                                pours.push([px, py, 0, 256]);
                                break;
                            }
                        }
                    }
                    return false;
                }
                d.x = x;
                d.y = y;
            }
            d.life > 0.0
                && d.x >= camera[0] - 64.0
                && d.x <= camera[0] + 464.0
                && d.y <= camera[1] + 340.0
        });
        let count = self.drops.len();
        for d in self
            .drops
            .iter()
            .cycle()
            .skip(self.surface.cursor % count.max(1))
            .take(count.min(512))
        {
            let (key, _) = World::location(d.x.floor() as i32, d.y.floor() as i32);
            if d.forced {
                let request =
                    crate::rain_surface::encode_sweep([d.x, d.y], d.forecast_velocity, d.id);
                let [from, to] = crate::rain_surface::decode_sweep(request);
                if gpu_path(world, from, to) {
                    self.surface.probes.push(request);
                }
                continue;
            }
            if !world.chunks.get(&key).is_some_and(|c| c.water_on_gpu) {
                continue;
            }
            let dx = (d.vx * 4.0 / 60.0).round().clamp(-48.0, 48.0) as i32;
            let dy = (((d.vy + 14.0) * 4.0 / 60.0).ceil() as i32 + 2).clamp(4, 24);
            let flags = 4 | ((dx & 255) << 8) | ((dy & 255) << 16);
            self.surface
                .probes
                .push([d.x.floor() as i32, d.y.floor() as i32, d.id as i32, flags]);
        }
        self.surface.cursor = self.surface.cursor.wrapping_add(512);
    }
    pub fn pixels(&self, camera: [f32; 2]) -> Vec<[f32; 4]> {
        let mut out = Vec::new();
        self.write_pixels(camera, &mut out);
        out
    }
    pub fn write_pixels(&self, camera: [f32; 2], out: &mut Vec<[f32; 4]>) {
        self.write_motion_pixels(camera, |data, _| out.push(data));
    }
    pub fn write_motion_pixels(&self, camera: [f32; 2], mut emit: impl FnMut([f32; 4], [f32; 2])) {
        for s in &self.surface.splashes {
            if s.position[0] >= camera[0]
                && s.position[0] < camera[0] + 400.0
                && s.position[1] >= camera[1]
                && s.position[1] < camera[1] + 300.0
            {
                emit([s.position[0], s.position[1], 57.0, s.life], s.velocity);
            }
        }
        for d in &self.drops {
            for i in 0..3 {
                let x = d.x - d.vx / 180.0 * i as f32;
                let y = d.y - i as f32;
                if x >= camera[0]
                    && x < camera[0] + 400.0
                    && y >= camera[1]
                    && y < camera[1] + 300.0
                {
                    emit([x, y, 56.0, 0.0], [d.vx, d.vy]);
                }
            }
        }
    }
}

fn advance_forced(
    d: &mut Drop,
    world: &World,
    object_solid: &impl Fn(f32, f32) -> bool,
    sample: Option<crate::rain_surface::Sample>,
    pours: &mut Vec<[i32; 4]>,
    surface: &mut crate::rain_surface::RainSurface,
    camera: [f32; 2],
) -> bool {
    let alive = |d: &Drop| {
        d.life > 0.0
            && d.x >= camera[0] - 64.0
            && d.x <= camera[0] + 464.0
            && d.y >= camera[1] - 64.0
            && d.y <= camera[1] + 340.0
    };
    let from = [d.x, d.y];
    let to = crate::rain_surface::next_point(from, d.forecast_velocity);
    let gpu_owned = gpu_path(world, from, to);
    if gpu_owned && sample.is_none_or(|s| s.forecast.is_none()) {
        surface.forecast_waits += 1;
        return alive(d);
    }
    let mut water = None;
    let hit = crate::engine::grid_traversal::trace(from, to, |q| {
        let p = [q[0] as f32 + 0.5, q[1] as f32 + 0.5];
        if world.get(q[0], q[1]).is_none() || world.solid(q[0], q[1]) || object_solid(p[0], p[1]) {
            return true;
        }
        surface_wet(world, q, sample, &mut water)
    });
    if let Some(hit) = hit {
        if gpu_owned
            && !sample
                .unwrap()
                .forecast
                .unwrap()
                .covers_before(from, to, hit.cell)
        {
            surface.forecast_waits += 1;
            return alive(d);
        }
        if let Some(point) = water {
            if pours.len() >= 64
                || world.solid(point[0].floor() as i32, point[1].floor() as i32)
                || object_solid(point[0], point[1])
            {
                return alive(d);
            }
            pours.push([point[0].floor() as i32, point[1].floor() as i32, 0, 256]);
            surface.impact(point, d.forecast_velocity[0]);
        } else if pours.len() < 64 {
            let point = std::array::from_fn::<_, 2, _>(|i| hit.point[i] + hit.normal[i] * 0.25);
            let q = point.map(|v| v.floor() as i32);
            if world.get(q[0], q[1]) == Some(0) && !object_solid(point[0], point[1]) {
                pours.push([q[0], q[1], 0, 256]);
            }
        }
        d.x = hit.point[0];
        d.y = hit.point[1];
        return false;
    }
    if gpu_owned && !sample.unwrap().forecast.unwrap().covers(from, to) {
        surface.forecast_waits += 1;
        return alive(d);
    }
    d.x = to[0];
    d.y = to[1];
    d.vx = d.forecast_velocity[0];
    d.vy = d.forecast_velocity[1];
    alive(d)
}
fn surface_wet(
    world: &World,
    q: [i32; 2],
    sample: Option<crate::rain_surface::Sample>,
    water: &mut Option<[f32; 2]>,
) -> bool {
    if sample.is_some_and(|s| s.hit.is_some() && s.forecast.is_some_and(|f| f.stop == Some(q))) {
        *water = sample.and_then(|s| s.hit);
        return water.is_some();
    }
    let (key, index) = World::location(q[0], q[1]);
    if let Some(c) = world.chunks.get(&key)
        && !c.water_on_gpu
        && c.water[index] > 0.05
    {
        *water = Some([
            q[0] as f32 + 0.5,
            q[1] as f32 + 1.0 - c.water[index].min(1.0),
        ]);
        return true;
    }
    false
}

fn gpu_path(world: &World, from: [f32; 2], to: [f32; 2]) -> bool {
    crate::engine::grid_traversal::trace(from, to, |q| {
        let (key, _) = World::location(q[0], q[1]);
        world.chunks.get(&key).is_some_and(|c| c.water_on_gpu)
    })
    .is_some()
}
