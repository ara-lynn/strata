use crate::particle_contacts::SolidQuery;
use crate::{
    fire::FireSystem,
    fracture::{self, Raster, Voxel},
    noise::Noise,
    physics::{BodyKind, Physics, PhysicsStep},
    terrain::{HEIGHT, WIDTH},
    vegetation::Forest,
    weapons::{Charge, Shot, Spark, Weapon},
    world::World,
};
pub const ENVIRONMENT_FEEDBACK_DELAY: u64 = 2;
pub const VIEW: [f32; 2] = [400.0, 300.0];
#[derive(Default)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub up: bool,
    pub down: bool,
    pub fire: bool,
    pub grab: bool,
    pub brush: bool,
    pub water: bool,
    pub spawn: Option<BodyKind>,
    pub flame: bool,
    pub detonate: bool,
    pub interact: bool,
    pub lamp: bool,
}
pub struct Player {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub grounded: bool,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Grain {
    /// Coal fuel after reignition; for leaves, accumulated waterlogging time.
    #[serde(default)]
    pub ember: f32,
    /// Leaf burn age, or normalized retained temperature for coal (material 17).
    #[serde(default)]
    pub burning: f32,
    #[serde(default)]
    pub color: u32,
    #[serde(default)]
    pub seed: u32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub mat: u8,
}
pub struct Simulation {
    pub motion_wind: crate::engine::air_wake::Wind,
    pub gpu_grains: crate::gpu_grains::Flights,
    pub thermal: crate::thermal::Sources,
    pub spark_water: crate::spark_water::SparkWater,
    pub enemies: crate::kikimora::Kikimoras,
    pub blood_trails: crate::enemy_debris::BloodTrails,
    pub insects: crate::insects::Insects,
    pub bubbles: crate::bubbles::Bubbles,
    particle_index: crate::particle_contacts::ParticleIndex,
    particle_rates: crate::particle_rates::ParticleRates,
    pub world: World,
    pub map_metadata: crate::editor::MapMetadata,
    pub buildings: crate::buildings::Buildings,
    pub scenery: crate::scenery::Scenery,
    pub physics: Physics,
    pub player: Player,
    pub facing: crate::actor::Facing,
    pub camera: [f32; 2],
    pub grains: Vec<Grain>,
    pub free_camera: bool,
    pub night: bool,
    pub tick: u64,
    pub water_pours: Vec<[i32; 4]>,
    pub fire: FireSystem,
    pub forest: Forest,
    pub vegetation: crate::flexible::Vegetation,
    pub grass: crate::grass::Grass,
    pub weather: crate::weather::Weather,
    grain_rest: crate::settling::GrainRest,
    tile_rest: crate::settling::TileRest,
    support_cache: crate::engine::region_cache::RegionCache,
    #[cfg(test)]
    reference_granular_work: bool,
    pub snow: crate::snow::Snow,
    pub weapon: Weapon,
    pub shots: Vec<Shot>,
    shot_buffer: Vec<Shot>,
    pub charges: Vec<Charge>,
    pub sparks: Vec<Spark>,
    pub leaf_water: crate::leaf_water::LeafWater,
    pub water_contacts: crate::water_contacts::WaterContacts,
    pub reactive_liquids: crate::reactive_liquids::ReactiveLiquids,
    pub effects: crate::effects::Effects,
    pub hp: f32,
    pub breath: f32,
    pub wind: f32,
    pub tool_animation: f32,
    cooldown: f32,
    interact_was_down: bool,
    spawn_cooldown: f32,
    foot_distance: f32,
}
impl Simulation {
    pub fn update_motion_wind(&mut self) {
        use crate::engine::{air_wake::Wind, refraction::Source};
        let mut air = Wind::default();
        let p = self.effects.motion_wind();
        if p.velocity_scale > 0.0 {
            for prop in &self.physics.props {
                let b = &self.physics.scene.bodies[prop.handle];
                if !prop.physics_enabled || !b.is_enabled() || !b.is_dynamic() || b.is_sleeping() {
                    continue;
                }
                let t = b.translation() * 16.0;
                let v = b.linvel() * 16.0;
                let a = b.rotation().angle();
                air.offer(
                    p,
                    Source {
                        center: [t.x, t.y],
                        velocity: [v.x, v.y],
                        half_size: prop.size.map(|v| v * 0.5),
                        rotation: [a.cos(), a.sin()],
                        phase: self.tick as f32 * 0.19 + prop.id as f32,
                    },
                    self.camera,
                    VIEW,
                );
            }
            if !self.free_camera {
                air.offer(
                    p,
                    Source {
                        center: [self.player.x, self.player.y + 9.5],
                        velocity: [self.player.vx, self.player.vy],
                        half_size: [4.0, 9.5],
                        rotation: [1.0, 0.0],
                        phase: self.tick as f32 * 0.19,
                    },
                    self.camera,
                    VIEW,
                );
            }
            let actor_defs = &crate::game_data::initial().actors;
            for e in self
                .enemies
                .entities
                .iter()
                .filter(|e| e.visible(self.camera, 100.0) && !e.shattered)
            {
                let def = &actor_defs[e.kind as usize + 1];
                let half = def.frame.map(|n| n as f32 * 0.5);
                air.offer(
                    p,
                    Source {
                        center: [
                            e.position[0] + half[0] - def.draw_offset[0],
                            e.position[1] + e.foot_adjust() as f32 + half[1] - def.draw_offset[1],
                        ],
                        velocity: e.velocity,
                        half_size: half,
                        rotation: [1.0, 0.0],
                        phase: self.tick as f32 * 0.19 + e.id as f32 * 2.17,
                    },
                    self.camera,
                    VIEW,
                );
            }
            for s in &self.shots {
                air.offer(
                    p,
                    Source {
                        center: [s.x, s.y],
                        velocity: [s.vx, s.vy],
                        half_size: [2.0, 2.0],
                        rotation: [1.0, 0.0],
                        phase: self.tick as f32 * 0.19 + s.x * 0.01,
                    },
                    self.camera,
                    VIEW,
                );
            }
        }
        self.motion_wind = air;
    }

    /// Exposed surface cells only: bounded work, exact ownership transfer.
    pub fn entrain_motion_wind(&mut self, dt: f32) {
        let p = self.effects.motion_wind();
        if self.motion_wind.is_empty() || p.entrain_budget == 0 || dt <= 0.0 {
            return;
        }
        let catalog = crate::catalog::get();
        let profiles = catalog.material_profiles();
        let count = self.motion_wind.info[0] as usize;
        let mut released = 0;
        for probe in 0..96u32 {
            if released >= p.entrain_budget || self.grains.len() >= 24000 {
                break;
            }
            let k = self.motion_wind.kernels[probe as usize % count];
            let h = Noise(self.world.terrain.seed ^ self.tick as u32).hash(probe as i32, 177);
            let a = (h & 65535) as f32 / 65535.0;
            let b = (h >> 16) as f32 / 65535.0;
            let along = -k.position[3] + a * (k.position[3] + k.shape[0]);
            let side = (b * 2.0 - 1.0) / k.position[2].sqrt();
            let x = (k.position[0] + along * k.velocity[0] - side * k.velocity[1]).floor() as i32;
            let y = (k.position[1] + along * k.velocity[1] + side * k.velocity[0]).floor() as i32;
            for yy in y - 2..=y + 2 {
                let Some(mat) = self.world.get(x, yy) else {
                    continue;
                };
                if !catalog.material(mat).loose || self.world.get(x, yy - 1) != Some(0) {
                    continue;
                }
                let point = [x as f32 + 0.5, yy as f32 - 0.05];
                let f = self.motion_wind.sample(point);
                let delta = f.delta_velocity(
                    [0.0; 2],
                    profiles[mat as usize].flow_response.linear_drag * dt,
                );
                if delta[0].hypot(delta[1]) < p.entrain_acceleration * dt {
                    continue;
                }
                if self.world.set(x, yy, 0) {
                    self.grains.push(Grain {
                        x: point[0],
                        y: point[1],
                        vx: 0.0,
                        vy: -12.0,
                        mat,
                        color: 0,
                        seed: h.max(1),
                        ember: 0.0,
                        burning: 0.0,
                    });
                    released += 1;
                    self.invalidate_gpu_cell_support(x, yy);
                }
                break;
            }
        }
    }

    pub(crate) fn invalidate_gpu_cell_support(&mut self, x: i32, y: i32) {
        let tx = x.div_euclid(32);
        let ty = y.div_euclid(32);
        self.support_cache
            .invalidate([tx - 2, ty - 2], [tx + 2, ty + 2]);
    }
    pub fn wake_gpu_cell_rect(&mut self, r: [i32; 4]) {
        for ty in r[1].div_euclid(32)..=(r[1] + r[3] - 1).div_euclid(32) {
            for tx in r[0].div_euclid(32)..=(r[0] + r[2] - 1).div_euclid(32) {
                self.tile_rest.invalidate((tx, ty));
            }
        }
    }
    /// Confirm a GPU-selected, supported whole pixel against the current CPU world.
    /// Failure leaves ownership with the caller; never overwrite another material.
    pub fn commit_gpu_deposit(&mut self, g: &Grain) -> bool {
        use crate::particle_contacts::SolidQuery;
        let x = g.x.floor() as i32;
        let y = g.y.floor() as i32;
        if !self.physics.fields.is_empty()
            || !self.physics.flows.is_empty()
            || self.world.get(x, y) != Some(0)
            || !self
                .world
                .get(x, y + 1)
                .is_some_and(crate::reactive_liquids::solid_material)
            || self.physics.cell_overlap(x, y)
            || !crate::catalog::get().material(g.mat).loose
            || crate::granular::downhill(&self.world, &self.physics, x, y, g.mat, false, 1)
                .is_some()
        {
            return false;
        }
        if !self.world.set(x, y, g.mat) {
            return false;
        }
        let tx = x.div_euclid(32);
        let ty = y.div_euclid(32);
        self.support_cache
            .invalidate([tx - 2, ty - 2], [tx + 2, ty + 2]);
        true
    }
    fn use_weapon(&mut self, aim: [f32; 2], force_flame: bool) {
        let weapon = if force_flame {
            Weapon::Flamethrower
        } else {
            self.weapon
        };
        let source = [self.player.x, self.player.y + 8.0];
        let dx = aim[0] - source[0];
        let dy = aim[1] - source[1];
        let length = dx.hypot(dy).max(0.001);
        let dir = [dx / length, dy / length];
        let muzzle = [source[0] + dir[0] * 13.0, source[1] + dir[1] * 13.0];
        let muzzle = crate::raycast::trace(source, muzzle, |c| self.world.solid(c[0], c[1]))
            .map_or(muzzle, |hit| {
                [
                    hit.point[0] + hit.normal[0] * 0.01,
                    hit.point[1] + hit.normal[1] * 0.01,
                ]
            });
        self.cooldown = weapon.cooldown();
        self.tool_animation = 0.2;
        match weapon {
            Weapon::GravityGun => {}
            Weapon::Freezer => self.thermal.emit(muzzle, dir),
            Weapon::Flamethrower => {
                self.fire.jet(
                    source[0],
                    source[1],
                    dir[0],
                    dir[1],
                    self.buildings
                        .target_at(aim[0], aim[1])
                        .or_else(|| self.physics.background_target(aim[0], aim[1])),
                );
                for n in 0..2 {
                    self.sparks.push(Spark {
                        water_id: 0,
                        x: muzzle[0],
                        y: muzzle[1],
                        vx: dir[0] * (105.0 + n as f32 * 14.0),
                        vy: dir[1] * 105.0 - 5.0,
                        life: 0.35,
                        kind: 49,
                    });
                }
            }
            Weapon::Shovel | Weapon::Pickaxe => {
                self.tool_animation = 0.2;
                self.dig(dir, weapon == Weapon::Pickaxe);
            }
            Weapon::Dynamite => {
                if self.charges.len() < 12 {
                    self.charges.push(Charge {
                        x: muzzle[0],
                        y: muzzle[1],
                    });
                }
            }
            _ => {
                if self.shots.len() < 256 {
                    let (speed, lifetime) = weapon.projectile();
                    self.effects.muzzle(muzzle);
                    self.shots.push(Shot {
                        barrel: Some(source),
                        x: source[0] + dir[0] * 10.0,
                        y: source[1] + dir[1] * 10.0,
                        vx: dir[0] * speed,
                        vy: dir[1] * speed,
                        life: lifetime,
                        kind: weapon,
                        target: self
                            .buildings
                            .target_at(aim[0], aim[1])
                            .or_else(|| self.physics.background_target(aim[0], aim[1])),
                    });
                }
            }
        }
    }
    fn dig(&mut self, dir: [f32; 2], pick: bool) {
        self.physics.compact_rocks(&mut self.world, 48, true);
        if pick {
            self.physics.wake_rocks(
                &mut self.world,
                [
                    self.player.x + dir[0] * 22.0,
                    self.player.y + 9.0 + dir[1] * 22.0,
                ],
                6.0,
                true,
            );
        }
        let origin = [self.player.x, self.player.y + 9.0];
        self.enemies.strike(
            [origin[0] + dir[0] * 22.0, origin[1] + dir[1] * 22.0],
            if pick { 5.0 } else { 6.0 },
            if pick { 14.0 } else { 5.0 },
        );
        self.buildings.damage(
            &mut self.world,
            &mut self.physics,
            [origin[0] + dir[0] * 22.0, origin[1] + dir[1] * 22.0],
            if pick { 4.0 } else { 2.5 },
            pick,
            !pick,
        );
        let mut hit = None;
        for d in 5..=25 {
            let x = origin[0] + dir[0] * d as f32;
            let y = origin[1] + dir[1] * d as f32;
            if pick
                && let Some(id) = self
                    .physics
                    .props
                    .iter()
                    .find(|p| {
                        matches!(p.kind, BodyKind::Outcrop | BodyKind::StoneFragment)
                            && !p.passable
                            && self.physics.background_hit(p.id, x, y)
                    })
                    .map(|p| p.id)
            {
                let chips = self.physics.damage_outcrop(id, x, y, 4.0);
                self.physics.released_pixels.extend(chips);
                return;
            }
            if self
                .world
                .get(x.floor() as i32, y.floor() as i32)
                .is_some_and(crate::reactive_liquids::solid_material)
            {
                hit = Some([x, y]);
                break;
            }
        }
        if let Some(id) = self
            .physics
            .background_target(origin[0] + dir[0] * 22.0, origin[1] + dir[1] * 22.0)
        {
            let point = [origin[0] + dir[0] * 22.0, origin[1] + dir[1] * 22.0];
            if pick
                && self
                    .physics
                    .props
                    .iter()
                    .any(|p| p.id == id && p.kind == BodyKind::Stalactite)
            {
                self.physics.uproot(id);
            }
            let stone = self
                .physics
                .props
                .iter()
                .any(|p| p.id == id && p.kind == BodyKind::Outcrop);
            let chips = if stone && !pick {
                Vec::new()
            } else {
                self.physics
                    .damage_wood(id, point[0], point[1], if pick { 4.0 } else { 2.5 })
            };
            self.physics.released_pixels.extend(chips);
            self.physics.shed_leaves(id, point[0], point[1], 9.0);
            self.forest.shake(id, 0.04);
        }
        let Some(hit) = hit else { return };
        if pick
            && self
                .world
                .get(hit[0].floor() as i32, hit[1].floor() as i32)
                .is_some_and(|m| crate::catalog::get().material(m).stone_structure.is_some())
        {
            self.chip_stones(hit, 5.0, true);
            self.release_detached();
            return;
        }
        let radius = if pick { 4 } else { 5 };
        let mut count = 0;
        for y in hit[1] as i32 - radius..=hit[1] as i32 + radius {
            for x in hit[0] as i32 - radius..=hit[0] as i32 + radius {
                if count >= 40
                    || self.grains.len() >= 24000
                    || (x as f32 - hit[0]).hypot(y as f32 - hit[1]) > radius as f32
                {
                    continue;
                }
                let Some(mat) = self.world.get(x, y) else {
                    continue;
                };
                if crate::catalog::get()
                    .material(mat)
                    .stone_structure
                    .is_some()
                    || !crate::reactive_liquids::solid_material(mat)
                    || (!pick && matches!(mat, 1 | 2 | 6 | 8 | 9 | 20))
                {
                    continue;
                }
                if self.world.set(x, y, 0) {
                    count += 1;
                    let mut launch = [x as f32 + 0.5, y as f32 + 0.5];
                    let mut velocity = [-dir[0] * 55.0, -dir[1] * 25.0 - 40.0];
                    if !pick {
                        let facing = if dir[0].abs() > 0.15 {
                            dir[0].signum()
                        } else if self.player.vx.abs() > 3.0 {
                            self.player.vx.signum()
                        } else {
                            1.0
                        };
                        // Trace the whole shoulder path so soil never teleports through a wall.
                        for distance in 1..=14 {
                            let q = [
                                origin[0] - facing * distance as f32,
                                origin[1] - 4.0 - distance as f32 * 0.1,
                            ];
                            if self.world.solid(q[0].floor() as i32, q[1].floor() as i32)
                                || self.physics.point_solid(q[0], q[1])
                            {
                                break;
                            }
                            if distance >= 7 {
                                launch = q;
                            }
                        }
                        let seed = Noise(self.tick as u32).hash(x, y);
                        let scatter = (seed & 255) as f32 / 255.0;
                        let speed = match fracture::debris(mat) {
                            3 => 1.15,
                            4 => 0.8,
                            7 => 0.85,
                            11 => 0.65,
                            _ => 1.0,
                        };
                        velocity = [
                            -facing * (125.0 + scatter * 30.0) * speed,
                            -(170.0 + (1.0 - scatter) * 35.0) * speed,
                        ];
                    }
                    self.grains.push(Grain {
                        ember: 0.0,
                        burning: 0.0,
                        color: 0,
                        seed: 0,
                        x: launch[0],
                        y: launch[1],
                        vx: velocity[0],
                        vy: velocity[1],
                        mat: fracture::debris(mat),
                    });
                }
            }
        }
        self.release_detached();
    }
    fn step_shots(&mut self, dt: f32) {
        if !self.shots.is_empty() {
            self.physics.compact_rocks(&mut self.world, 48, true);
        }
        let mut explosions = Vec::new();
        let mut shots = std::mem::take(&mut self.shot_buffer);
        std::mem::swap(&mut shots, &mut self.shots);
        for mut shot in shots.drain(..) {
            shot.life -= dt;
            if shot.kind == Weapon::Grenade {
                shot.vy += 250.0 * dt;
            }
            let end = [shot.x + shot.vx * dt, shot.y + shot.vy * dt];
            if let Some(source) = shot.barrel.take() {
                shot.x = source[0];
                shot.y = source[1];
            }
            let bubble_start = [shot.x, shot.y];
            let movement = [end[0] - shot.x, end[1] - shot.y];
            let steps = (movement[0].hypot(movement[1]) / 0.65).ceil().max(1.0) as usize;
            let mut hit = false;
            for _ in 0..steps {
                let nx = shot.x + movement[0] / steps as f32;
                let ny = shot.y + movement[1] / steps as f32;
                let terrain_hit = crate::raycast::trace([shot.x, shot.y], [nx, ny], |c| {
                    self.world.solid(c[0], c[1])
                });
                let prop_hit = self.physics.point_solid(nx, ny);
                if let Some((id, point, t)) = self.enemies.trace([shot.x, shot.y], [nx, ny]) {
                    let wall_first = terrain_hit.is_some_and(|h| {
                        (h.point[0] - shot.x).hypot(h.point[1] - shot.y)
                            <= ((nx - shot.x).hypot(ny - shot.y) * t) + 0.0001
                    });
                    if !wall_first && !prop_hit {
                        shot.x = point[0];
                        shot.y = point[1];
                        if shot.kind == Weapon::Grenade {
                            shot.vx *= -0.3;
                            shot.vy = -shot.vy.abs() * 0.3;
                            break;
                        }
                        self.enemies.damage(
                            id,
                            if shot.kind == Weapon::MachineGun {
                                18.0
                            } else {
                                20.0
                            },
                            [shot.vx * 0.18, -35.0],
                        );
                        hit = true;
                        break;
                    }
                }
                if let Some(id) = shot.target
                    && self.buildings.hit_target(id, nx, ny)
                {
                    shot.x = nx;
                    shot.y = ny;
                    hit = true;
                    break;
                }
                if let Some(id) = shot.target
                    && self.physics.background_hit(id, nx, ny)
                {
                    if self
                        .physics
                        .props
                        .iter()
                        .any(|p| p.id == id && p.kind == BodyKind::Stalactite)
                    {
                        self.physics.uproot(id);
                    }
                    self.forest.shake(id, 0.04);
                    self.physics.shed_leaves(id, nx, ny, 8.0);
                    let chips = self.physics.damage_wood(
                        id,
                        nx,
                        ny,
                        if shot.kind == Weapon::MachineGun {
                            2.2
                        } else {
                            7.0
                        },
                    );
                    self.physics.released_pixels.extend(chips);
                    hit = true;
                    break;
                }
                if terrain_hit.is_some() || prop_hit {
                    if shot.kind != Weapon::Grenade
                        && let Some(contact) = terrain_hit
                    {
                        shot.x = contact.cell[0] as f32 + 0.5;
                        shot.y = contact.cell[1] as f32 + 0.5;
                    }
                    if shot.kind == Weapon::Grenade {
                        if self.world.solid(nx.floor() as i32, shot.y.floor() as i32)
                            || self.physics.point_solid(nx, shot.y)
                        {
                            shot.vx *= -0.35;
                        } else {
                            shot.vy *= -0.3;
                            shot.vx *= 0.75;
                        }
                        break;
                    }
                    hit = true;
                    break;
                }
                shot.x = nx;
                shot.y = ny;
            }
            self.bubbles.trail(
                &self.world,
                bubble_start,
                [shot.x, shot.y],
                [shot.vx, shot.vy],
                self.tick,
            );
            if (hit || shot.life <= 0.0) && shot.kind != Weapon::Grenade {
                if hit {
                    explosions.push((shot.x, shot.y, shot.kind.blast_radius()));
                }
            } else if shot.life <= 0.0 {
                explosions.push((shot.x, shot.y, Weapon::Grenade.blast_radius()));
            } else {
                self.shots.push(shot);
            }
        }
        self.shot_buffer = shots;
        for (x, y, radius) in explosions {
            self.blast(x, y, radius);
        }
    }
    pub fn new(seed: u32) -> Self {
        Self::from_world(World::new(seed))
    }
    pub(crate) fn from_terrain(terrain: crate::terrain::Terrain) -> Self {
        Self::from_world(World::with_terrain(terrain))
    }
    fn from_world(mut world: World) -> Self {
        let seed = world.terrain.seed;
        let start = crate::game_data::initial().world.spawn_x;
        let y = (start - 4..start + 4)
            .map(|x| world.terrain.surface(x))
            .min()
            .unwrap() as f32
            - 19.0;
        world.bootstrap(start, y as i32);
        let mut physics = Physics::new(start as f32, y);
        physics
            .fields
            .replace(crate::game_data::initial().world.field_sources.clone())
            .expect("validated initial field sources");
        physics
            .flows
            .replace(crate::game_data::initial().world.flow_sources.clone())
            .expect("validated initial flow sources");
        for object in &crate::game_data::initial().world.starter_objects {
            let (kind, x) = (object.kind, object.x);
            let size = kind.size();
            let floor = ((x - size[0] as i32 / 2)..=(x + size[0] as i32 / 2))
                .map(|xx| world.terrain.surface(xx))
                .min()
                .unwrap() as f32;
            physics.spawn(kind, x as f32, floor - size[1] * 0.5 - 1.0);
        }
        Self {
            motion_wind: Default::default(),
            gpu_grains: Default::default(),
            thermal: Default::default(),
            spark_water: Default::default(),
            enemies: Default::default(),
            blood_trails: Default::default(),
            insects: Default::default(),
            world,
            map_metadata: crate::editor::MapMetadata {
                fog: crate::game_data::initial().appearance.fog.clone(),
                ..Default::default()
            },
            buildings: crate::buildings::Buildings::default(),
            scenery: crate::scenery::Scenery::default(),
            physics,
            player: Player {
                x: start as f32,
                y,
                vx: 0.0,
                vy: 0.0,
                grounded: false,
            },
            facing: Default::default(),
            camera: [(start as f32 - 190.0).max(0.0), y - 165.0],
            grains: Vec::new(),
            particle_index: Default::default(),
            particle_rates: crate::particle_rates::ParticleRates::new(1.0 / 60.0),
            free_camera: false,
            night: false,
            tick: 0,
            water_pours: Vec::new(),
            fire: FireSystem::default(),
            forest: Forest::new(seed),
            vegetation: crate::flexible::Vegetation::default(),
            grass: crate::grass::Grass::default(),
            weather: crate::weather::Weather::default(),
            grain_rest: Default::default(),
            tile_rest: Default::default(),
            support_cache: Default::default(),
            #[cfg(test)]
            reference_granular_work: false,
            snow: Default::default(),
            weapon: Weapon::Launcher,
            shots: Vec::new(),
            shot_buffer: Vec::new(),
            charges: Vec::new(),
            sparks: Vec::new(),
            bubbles: Default::default(),
            leaf_water: Default::default(),
            water_contacts: Default::default(),
            reactive_liquids: Default::default(),
            effects: crate::effects::Effects::default(),
            hp: 100.0,
            breath: 10.0,
            wind: 8.0,
            tool_animation: 0.0,
            cooldown: 0.0,
            interact_was_down: false,
            spawn_cooldown: 0.0,
            foot_distance: 0.0,
        }
    }
    pub fn teleport(&mut self, x: f32, y: f32) {
        self.player.x = x;
        self.player.y = y;
        self.player.vx = 0.0;
        self.player.vy = 0.0;
        self.physics.teleport_player(x, y);
    }
    pub fn blast(&mut self, x: f32, y: f32, radius: f32) -> crate::blast_residue::Report {
        let impulse_scale = crate::weapons::blast_impulse(radius);
        let first_grain = self.grains.len();
        let first_flake = self.snow.flakes.len();
        self.snow
            .blast(&self.physics, [x, y], radius, &mut self.grains);
        self.snow.sync_physics(&mut self.physics);
        for _ in 0..6 {
            if self.physics.compact_rocks(&mut self.world, 48, true) == 0 {
                break;
            }
        }
        self.physics
            .wake_rocks(&mut self.world, [x, y], radius + 8.0, true);
        // Budget compaction above is not destruction by this explosion.
        let first_released = self.physics.released_pixels.len();
        self.effects.impact([x, y], radius);
        self.enemies.blast([x, y], radius);
        self.vegetation.blast(x, y, radius);
        self.grass.impulse(x, y, radius * 2.5, 1.0);
        let trees: Vec<_> = self
            .physics
            .props
            .iter()
            .filter(|p| {
                p.passable
                    || p.kind == BodyKind::Outcrop
                    || p.raster
                        .as_ref()
                        .is_some_and(|r| r.cells.iter().any(|m| matches!(m, 8 | 15)))
            })
            .filter_map(|p| {
                let b = &self.physics.scene.bodies[p.handle];
                let local = b
                    .position()
                    .inverse_transform_point(rapier2d::prelude::Vector::new(x / 16.0, y / 16.0))
                    * 16.0;
                let r = radius + 10.0;
                if local.x.abs() < p.size[0] * 0.5 + r && local.y.abs() < p.size[1] * 0.5 + r {
                    Some(p.id)
                } else {
                    None
                }
            })
            .collect();
        for id in trees {
            if self
                .physics
                .props
                .iter()
                .any(|p| p.id == id && p.kind == BodyKind::Stalactite)
            {
                self.physics.uproot(id);
            }
            self.forest.shake(id, 0.09);
            self.physics.shed_leaves(id, x, y, radius);
            let chips = self.physics.damage_wood(id, x, y, radius * 0.6);
            self.physics.released_pixels.extend(chips);
        }
        if !self.gpu_grains.leases.is_empty() {
            let impulse = [x, y, radius, 140.0 * impulse_scale];
            self.gpu_grains.blasts.push(impulse);
            self.gpu_grains.history.push((self.tick, impulse));
        }
        let catalog_lease = crate::catalog::get();
        let blast_responses = catalog_lease.particle_blast_responses();
        for g in &mut self.grains {
            let dx = g.x - x;
            let dy = g.y - y;
            let d = dx.hypot(dy).max(1.0);
            if d < radius * 3.0 {
                let force = (1.0 - d / (radius * 3.0))
                    * 140.0
                    * blast_responses[usize::from(g.mat)]
                    * impulse_scale;
                g.vx += dx / d * force;
                g.vy += dy / d * force;
            }
        }
        crate::spark_physics::explosion(
            &mut self.sparks,
            [x, y],
            radius,
            self.world.terrain.seed,
            self.tick,
        );
        let distance = (self.player.x - x).hypot(self.player.y + 9.5 - y);
        if distance < radius * 1.8 {
            self.hp = (self.hp - (1.0 - distance / (radius * 1.8)) * 38.0).max(0.0);
        }
        self.physics.blast_scaled(x, y, radius, impulse_scale);
        let crushed =
            self.physics
                .crack_rocks(x, y, radius, 24000usize.saturating_sub(self.grains.len()));
        self.grains.extend(crushed.into_iter().map(|p| Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0,
            seed: 0,
            x: p.x,
            y: p.y,
            vx: p.vx,
            vy: p.vy,
            mat: p.mat,
        }));
        self.chip_stones([x, y], radius, false);
        let mut rock = Vec::new();
        let noise = Noise(self.world.terrain.seed);
        let catalog_lease = crate::catalog::get();
        let material_table = catalog_lease.material_table();
        for yy in (y - radius).floor() as i32..=(y + radius).ceil() as i32 {
            for xx in (x - radius).floor() as i32..=(x + radius).ceil() as i32 {
                let dx = xx as f32 - x;
                let dy = yy as f32 - y;
                let d = (dx * dx + dy * dy).sqrt();
                if self.buildings.contains(xx, yy)
                    || d > radius
                    || self.grains.len() + rock.len() >= 24000
                {
                    continue;
                }
                if let Some(mat) = self.world.get(xx, yy)
                    && crate::reactive_liquids::solid_material(mat)
                {
                    if material_table[mat as usize].stone_structure.is_some() {
                        continue;
                    }
                    let resistance = material_table[mat as usize].blast_resistance;
                    if 1.0 - d / radius < resistance {
                        continue;
                    }
                    // Every removed cell becomes debris; rock breaks into gravel.
                    if self.world.set(xx, yy, 0) {
                        let speed = (45.0 + (1.0 - d / radius) * 85.0)
                            * (radius / 22.0).sqrt().clamp(1.0, 1.6);
                        if mat == 2 {
                            rock.push(Voxel { x: xx, y: yy, mat });
                            continue;
                        }
                        self.grains.push(Grain {
                            ember: 0.0,
                            burning: 0.0,
                            color: 0,
                            seed: 0,
                            x: xx as f32,
                            y: yy as f32,
                            vx: dx / d.max(1.0) * speed + (noise.hash(xx, yy) % 15) as f32 - 7.0,
                            vy: dy / d.max(1.0) * speed - 65.0,
                            mat: material_table[mat as usize].debris,
                        });
                    }
                }
            }
        }
        for r in fracture::impact_pieces(rock) {
            if r.count() >= 20
                && let Some(id) = self.physics.spawn_raster(r.clone())
            {
                self.physics.kick_fragment(id, [x, y]);
                continue;
            }
            self.raster_debris(&r, [x, y]);
        }
        self.buildings.damage(
            &mut self.world,
            &mut self.physics,
            [x, y],
            radius,
            true,
            false,
        );
        self.release_detached();
        let mut residue = crate::blast_residue::Filter::default();
        let catalog_lease = crate::catalog::get();
        let params = catalog_lease.material_table();
        let ratio = |mat: u8| params[mat as usize].blast_residue;
        residue.tail(&mut self.grains, first_grain, |g| g.mat, ratio);
        residue.tail(
            &mut self.snow.flakes,
            first_flake,
            |_| crate::snow::SNOW,
            ratio,
        );
        residue.tail(
            &mut self.physics.released_pixels,
            first_released,
            |g| g.mat,
            ratio,
        );
        for burst in self.enemies.bursts.drain(..) {
            self.blood_trails
                .spawn(burst, &mut self.physics, &mut self.grains);
        }
        self.blood_trails.ignite_new(&mut self.fire);
        residue.finish()
    }
    /// Commit complete block fragments transactionally; unavailable budgets leave matter in place.
    pub fn chip_stones(&mut self, point: [f32; 2], radius: f32, pick: bool) -> usize {
        let pieces = crate::stone_structure::impact(
            &self.world,
            point,
            radius,
            pick,
            if pick { 1 } else { 24 },
        );
        let mut changed = 0;
        for r in pieces {
            let count = r.count();
            if let Some(id) = (count >= 8)
                .then(|| self.physics.spawn_raster(r.clone()))
                .flatten()
            {
                let p = self.physics.props.iter_mut().find(|p| p.id == id).unwrap();
                p.kind = BodyKind::StoneFragment;
                p.fracture_cooldown = 0.12;
                for v in r.voxels() {
                    self.world.set(v.x, v.y, 0);
                }
                self.physics.kick_fragment(id, point);
                changed += count;
            } else if count <= 24000usize.saturating_sub(self.grains.len()) {
                for v in r.voxels() {
                    self.world.set(v.x, v.y, 0);
                }
                self.raster_debris(&r, point);
                changed += count;
            }
        }
        changed
    }
    fn raster_debris(&mut self, r: &Raster, source: [f32; 2]) {
        for p in r.voxels() {
            let dx = p.x as f32 - source[0];
            let dy = p.y as f32 - source[1];
            let d = dx.hypot(dy).max(1.0);
            self.grains.push(Grain {
                ember: 0.0,
                burning: 0.0,
                color: 0,
                seed: 0,
                x: p.x as f32 + 0.5,
                y: p.y as f32 + 0.5,
                vx: dx / d * 35.0 + (Noise(self.world.terrain.seed).hash(p.x, p.y) % 17) as f32
                    - 8.0,
                vy: dy / d * 35.0 - 25.0
                    + (Noise(self.world.terrain.seed).hash(p.x, p.y + 17) % 19) as f32
                    - 9.0,
                mat: fracture::debris(p.mat),
            });
        }
    }
    pub fn release_detached(&mut self) {
        if !self.world.structural_changes.is_empty() {
            self.thermal.ice.changed(self.tick);
        }
        self.world
            .structural_changes
            .retain(|&(x, y)| !self.buildings.contains(x, y));
        if self.world.structural_changes.is_empty() {
            return;
        }
        let changes = std::mem::take(&mut self.world.structural_changes);
        for r in fracture::detached(&self.world, &changes) {
            let capacity = 24000usize.saturating_sub(self.grains.len());
            let slender =
                r.width.min(r.height) < 3 && r.width.max(r.height) > r.width.min(r.height) * 4;
            let soft = r.cells.iter().all(|m| matches!(*m, 0 | 1 | 6 | 10 | 12));
            let body = r.count() >= 16
                && !(slender && soft)
                && self.physics.spawn_raster(r.clone()).is_some();
            if !body && r.count() > capacity {
                continue;
            }
            for v in r.voxels() {
                self.world.set(v.x, v.y, 0);
            }
            if !body {
                self.raster_debris(
                    &r,
                    [
                        r.origin[0] as f32 + r.width as f32 * 0.5,
                        r.origin[1] as f32 + r.height as f32,
                    ],
                );
            }
        }
        // Extraction is one structural transaction, not a new explosion which
        // recursively scans neighbouring platforms on the following frame.
        self.world.structural_changes.clear();
    }
    pub fn disturb_ground(&mut self, dt: f32) {
        if self.free_camera || !self.player.grounded || self.player.vx.abs() < 5.0 {
            return;
        }
        self.foot_distance += self.player.vx.abs() * dt;
        if self.foot_distance < 1.6 {
            return;
        }
        self.foot_distance %= 1.6;
        let direction = self.player.vx.signum();
        let floor = (self.player.y + 19.0).floor() as i32;
        let mut moved = 0;
        for dx in [-3, 0, 3] {
            for dy in -1..=3 {
                let x = self.player.x.floor() as i32 + dx;
                let y = floor + dy;
                if self.buildings.contains(x, y)
                    || self.world.get(x, y - 2) != Some(0)
                    || self.grains.len() >= 24000
                {
                    continue;
                }
                let Some(mat) = self
                    .world
                    .get(x, y)
                    .filter(|m| matches!(m, 3 | 4 | 5 | 6 | 7 | 11 | 17 | 21))
                else {
                    continue;
                };
                let cohesive = matches!(mat, 5..=7);
                if cohesive && moved >= 1 {
                    break;
                }
                let scatter = crate::catalog::get().material(mat).foot_scatter;
                self.world.set(x, y, 0);
                let n = Noise(self.world.terrain.seed).hash(x, y ^ self.tick as i32);
                self.grains.push(Grain {
                    ember: 0.0,
                    burning: 0.0,
                    color: 0,
                    seed: 0,
                    x: x as f32 + 0.5,
                    y: y as f32 - 0.2,
                    vx: direction * (if moved % 2 == 0 { -42.0 } else { 28.0 }) * scatter
                        + self.player.vx * 0.08,
                    vy: -(26.0 + (n % 17) as f32) * scatter.sqrt(),
                    mat: if mat == 6 { 7 } else { mat },
                });
                if mat == 11 {
                    self.sparks.push(Spark {
                        water_id: 0,
                        x: x as f32,
                        y: y as f32 - 1.0,
                        vx: -direction * 8.0,
                        vy: -12.0,
                        life: 0.65,
                        kind: 11,
                    });
                }
                moved += 1;
                break;
            }
        }
    }
    fn emit_material_plasma(&mut self) {
        let room = 256usize.saturating_sub(self.fire.sources.len());
        if room == 0 || self.world.material_emitters.is_empty() {
            return;
        }
        let mut groups: std::collections::BTreeMap<(i32, i32, u8), (f32, f32, u32)> =
            Default::default();
        for _ in 0..self.world.material_emitters.len().min(4096) {
            let (x, y, id) = self.world.material_emitters.pop_front().unwrap();
            if (x as f32) < self.camera[0] - 16.0
                || (x as f32) > self.camera[0] + 416.0
                || (y as f32) < self.camera[1] - 16.0
                || (y as f32) > self.camera[1] + 316.0
            {
                self.world.material_emitters.push_back((x, y, id));
                continue;
            }
            if self.world.get(x, y) != Some(id) {
                continue;
            }
            let key = (x.div_euclid(4), y.div_euclid(4), id);
            if groups.len() >= room && !groups.contains_key(&key) {
                self.world.material_emitters.push_back((x, y, id));
                continue;
            }
            self.world.set(x, y, 0);
            let group = groups.entry(key).or_default();
            group.0 += x as f32 + 0.5;
            group.1 += y as f32 + 0.5;
            group.2 += 1;
        }
        for ((_, _, id), (x, y, n)) in groups {
            self.fire.sources.push(crate::fire::FireSource {
                position: [
                    x / n as f32,
                    y / n as f32,
                    (2.0 + (n as f32).sqrt()).min(8.0),
                    1.4,
                ],
                flow: [0.0, -30.0, id as f32, 0.0],
            });
        }
    }
    pub fn step(&mut self, input: &Input, aim: [f32; 2], dt: f32) {
        self.gpu_grains
            .history
            .retain(|(tick, _)| tick.saturating_add(4) >= self.tick);
        if self.thermal.ice.input(
            input.fire && self.weapon == Weapon::Freezer && !input.flame,
            self.tick,
        ) {
            self.thermal.cold.clear();
        }
        if !self.free_camera && !self.physics.scene.bodies[self.physics.player].is_enabled() {
            self.world
                .bootstrap(self.player.x as i32, self.player.y as i32);
        }
        if !self.free_camera {
            self.facing.update(
                input.right as i32 - input.left as i32,
                input.fire || input.flame,
                aim[0] - self.player.x,
            );
        }
        self.physics
            .stream_bodies_in_world(&self.world, self.camera);
        self.physics.stream_grains(&mut self.grains, self.camera);
        if self.tick.is_multiple_of(15) {
            self.physics
                .compact_grains(&mut self.world, &mut self.grains);
            self.physics.compact_rocks(&mut self.world, 0, false);
            self.physics.wake_rocks(
                &mut self.world,
                [self.camera[0] + 200.0, self.camera[1] + 150.0],
                230.0,
                false,
            );
        }
        if !self.free_camera && self.player.vx.abs() > 5.0 {
            self.physics.wake_rocks(
                &mut self.world,
                [self.player.x, self.player.y + 19.0],
                7.0,
                true,
            );
        }
        if self.tick.is_multiple_of(3) {
            let contacts: Vec<_> = self
                .physics
                .props
                .iter()
                .filter_map(|p| {
                    let b = &self.physics.scene.bodies[p.handle];
                    if p.passable || b.linvel().length() * 16.0 < 16.0 {
                        return None;
                    }
                    let t = b.translation() * 16.0;
                    Some(([t.x, t.y], (p.size[0].max(p.size[1]) * 0.5 + 5.0).min(64.0)))
                })
                .take(4)
                .collect();
            for (point, radius) in contacts {
                self.physics
                    .wake_rocks(&mut self.world, point, radius, true);
            }
        }
        if input.grab {
            self.physics.wake_rocks(
                &mut self.world,
                [self.player.x, self.player.y + 9.0],
                22.0,
                true,
            );
        }
        self.effects.step(dt);
        self.release_detached();
        self.physics.crumble_soft_slivers();
        if input.interact && !self.interact_was_down {
            self.buildings.interact(&mut self.world, &self.player);
        }
        self.interact_was_down = input.interact;
        self.buildings.step(
            &mut self.world,
            &mut self.physics,
            &self.player,
            self.camera,
            self.tick,
        );
        self.scenery
            .step(&mut self.world, &mut self.physics, self.camera);
        self.tick += 1;
        self.water_contacts.begin(self.tick);
        self.thermal
            .step(&self.world, &mut self.water_contacts, self.tick, dt);
        self.bubbles
            .begin_tick(&self.world, self.camera, self.tick, dt);
        self.update_motion_wind();
        self.entrain_motion_wind(dt);
        self.vegetation.step_with_forces(
            &self.world,
            &self.player,
            self.camera,
            self.tick,
            self.wind,
            crate::engine::fields::ForceSources {
                fields: &self.physics.fields,
                flows: &self.physics.flows,
            },
        );
        self.forest.interact_with_air(
            &mut self.physics,
            if self.free_camera {
                None
            } else {
                Some(&self.player)
            },
            self.camera,
            self.tick,
            &self.motion_wind,
            self.effects.motion_wind().canopy_response,
        );
        self.forest.update(
            &self.world,
            &mut self.physics,
            self.camera,
            self.tick,
            self.wind,
            &mut self.sparks,
        );
        if self.free_camera {
            self.camera[0] += ((input.right as i32 - input.left as i32) as f32) * 220.0 * dt;
            self.camera[1] += ((input.down as i32 - input.up as i32) as f32) * 220.0 * dt;
        }
        self.disturb_ground(dt);
        self.physics
            .swim(self.fire.player_water, input.jump, input.down);
        self.physics
            .update_drag([self.player.x, self.player.y], input.grab, &self.world, dt);
        self.physics.update_gravity_gun(
            [self.player.x, self.player.y + 8.0],
            aim,
            self.weapon == Weapon::GravityGun
                && !self.free_camera
                && !input.flame
                && !input.grab
                && self.physics.grab_info().is_none(),
            input.fire,
            &self.world,
            dt,
        );
        self.enemies
            .populate(&self.world, &self.physics, self.camera);
        self.snow.sync_physics(&mut self.physics);
        self.enemies.before_physics_with_water(
            &self.world,
            &mut self.physics,
            (!self.free_camera).then_some(&self.player),
            self.camera,
            self.tick,
            dt,
            &mut self.water_contacts,
        );
        let impact = self.player.vy;
        self.physics.step(
            &self.world,
            &mut self.player,
            PhysicsStep {
                camera: self.camera,
                direction: (input.right as i32 - input.left as i32) as f32,
                jump: input.jump,
                free_camera: self.free_camera,
                tick: self.tick,
                dt,
            },
        );
        let enemy_damage = self.enemies.after_physics(
            &self.world,
            &self.physics,
            (!self.free_camera).then_some(&self.player),
            self.camera,
            self.tick,
        );
        self.hp = (self.hp - enemy_damage).max(0.0);
        self.blood_trails
            .step(&self.physics, &mut self.sparks, self.camera, self.tick, dt);
        self.bubbles.bodies(
            &self.world,
            &self.physics,
            (!self.free_camera).then_some(&self.player),
            self.tick,
        );
        self.scenery.after_physics(&mut self.physics);
        self.grass.step(
            &self.world,
            &self.physics,
            if self.free_camera {
                None
            } else {
                Some(&self.player)
            },
            self.camera,
            self.wind,
            self.tick,
            dt,
        );
        if !self.free_camera
            && self.player.grounded
            && impact > 300.0
            && self.fire.player_water < 0.3
        {
            self.hp = (self.hp - (impact - 300.0) * 0.03).max(0.0);
        }
        if !self.free_camera {
            self.camera[0] = (self.player.x - 200.0).max(0.0);
            let target_y = (self.player.y - 165.0).clamp(0.0, HEIGHT as f32 - VIEW[1]);
            self.camera[1] = crate::camera::follow_y(self.camera[1], target_y, self.player.vy, dt);
            // The quiet band must not clip the player at the world's edges.
            let lower = (self.player.y + 20.0 - VIEW[1]).clamp(0.0, HEIGHT as f32 - VIEW[1]);
            let upper = (self.player.y - 5.0).clamp(0.0, HEIGHT as f32 - VIEW[1]);
            self.camera[1] = self.camera[1].clamp(lower, upper.max(lower));
        }
        self.camera[0] = self.camera[0].clamp(0.0, WIDTH as f32 - VIEW[0]);
        self.camera[1] = self.camera[1].clamp(0.0, HEIGHT as f32 - VIEW[1]);
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.physics.grab_info().is_none()
            && !input.grab
            && (self.weapon != Weapon::GravityGun || input.flame)
            && (input.fire || input.flame)
            && self.cooldown == 0.0
        {
            self.use_weapon(aim, input.flame);
        }
        if input.detonate && !self.charges.is_empty() {
            let charges = std::mem::take(&mut self.charges);
            for charge in charges {
                self.blast(charge.x, charge.y, Weapon::Dynamite.blast_radius());
            }
        }
        self.step_shots(dt);
        self.tool_animation = if self.physics.grab_info().is_some() {
            0.14
        } else {
            (self.tool_animation - dt).max(0.0)
        };
        self.reactive_liquids.step(
            &mut self.world,
            &mut self.physics,
            &mut self.fire,
            &mut self.water_pours,
            self.camera,
            self.tick,
        );
        for pos in &self.reactive_liquids.bubbling {
            self.bubbles
                .request(&self.world, *pos, [0.0, -16.0], self.tick);
        }
        self.fire.step_with_grass(
            &mut self.world,
            &mut self.physics,
            &mut self.grains,
            Some(&self.grass),
            self.camera,
            [self.player.x, self.player.y + 8.0],
            dt,
        );
        self.emit_material_plasma();
        self.enemies.emit_effects(
            &mut self.sparks,
            &mut self.fire.sources,
            &mut self.grains,
            self.camera,
            self.tick,
        );
        let liquid_room = 256usize.saturating_sub(self.fire.sources.len());
        self.fire.sources.extend(
            self.reactive_liquids
                .sources
                .iter()
                .copied()
                .take(liquid_room),
        );
        let room = 256usize.saturating_sub(self.fire.sources.len());
        self.fire
            .sources
            .extend(self.effects.smoke_sources().take(room));
        for jet in self.fire.jets.clone() {
            if let Some(id) = jet.target
                && id & crate::buildings::TARGET != 0
            {
                let index = (id & !crate::buildings::TARGET) as usize;
                if let Some(h) = self.buildings.houses.get_mut(index)
                    && let Some(i) = h.index(jet.x, jet.y)
                    && h.plan.structure[i] == 8
                {
                    let x = jet.x.floor() as i32;
                    let y = jet.y.floor() as i32;
                    h.ignite(&mut self.world, &mut self.physics);
                    self.fire.ignite(crate::fire::Fuel::Terrain(x, y));
                }
            }
        }
        self.hp = (self.hp - (self.fire.player_heat - 0.25).max(0.0) * dt * 8.0).max(0.0);
        if self.fire.head_water > 0.6 {
            self.breath = (self.breath - dt).max(0.0);
            if self.breath == 0.0 {
                self.hp = (self.hp - dt * 10.0).max(0.0);
            }
        } else {
            self.breath = (self.breath + dt * 3.0).min(10.0);
        }
        self.physics
            .flush_debris(&mut self.grains, self.tick, self.world.terrain.seed);
        self.spawn_cooldown = (self.spawn_cooldown - dt).max(0.0);
        if input.lamp
            && self.spawn_cooldown == 0.0
            && !self.world.solid(aim[0] as i32, aim[1] as i32)
        {
            self.scenery
                .add_lamp(&mut self.physics, aim[0] as i32, aim[1] as i32);
            self.spawn_cooldown = 0.3;
        }

        if self.spawn_cooldown == 0.0
            && let Some(kind) = input.spawn
            && !self.world.solid(aim[0] as i32, aim[1] as i32)
        {
            self.physics.spawn(kind, aim[0], aim[1]);
            self.spawn_cooldown = 0.3;
        }
        if input.brush {
            for dx in -2..=2 {
                if self.world.get(aim[0] as i32 + dx, aim[1] as i32) == Some(0)
                    && self.grains.len() < 24000
                {
                    self.grains.push(Grain {
                        ember: 0.0,
                        burning: 0.0,
                        color: 0,
                        seed: 0,
                        x: aim[0] + dx as f32,
                        y: aim[1],
                        vx: 0.0,
                        vy: 15.0,
                        mat: 3,
                    });
                }
            }
        }
        if input.water && self.water_pours.len() < 64 {
            self.water_pours
                .push([aim[0].floor() as i32, aim[1].floor() as i32, 4, 1024]);
        }
        self.particle_index.rebuild(&self.physics);
        let contacts = self.particle_index.contacts(&self.physics);
        self.bubbles.deflect(&self.world, &contacts, dt);
        self.insects.populate(&self.world, self.camera, &contacts);
        self.insects.conditions(
            &self.world,
            &self.physics,
            &self.weather,
            &mut self.fire,
            self.camera,
            self.wind,
            self.tick,
            dt,
        );
        for pos in self.insects.ashes.drain(..) {
            if self.grains.len() < 24000 {
                self.grains.push(Grain {
                    x: pos[0],
                    y: pos[1],
                    vx: 0.0,
                    vy: 10.0,
                    mat: 16,
                    color: 0,
                    seed: self.tick as u32,
                    ember: 0.0,
                    burning: 0.0,
                });
            }
        }
        self.insects.step_with_forces(
            &self.world,
            &contacts,
            if self.free_camera || self.fire.player_water > 0.2 {
                None
            } else {
                Some(&self.player)
            },
            self.camera,
            (self.wind, dt),
            Some(crate::insects::FlightForces {
                fields: &self.physics.fields,
                flows: &self.physics.flows,
            }),
        );
        self.leaf_water
            .prepare(&self.grains, &self.sparks, self.camera, self.tick);
        self.spark_water.begin(&mut self.sparks);
        for spark in &mut self.sparks {
            spark.life -= dt;
            if spark.kind == 14 {
                if self.grains.len() < 24000 {
                    let leaf = Grain {
                        ember: 0.0,
                        burning: 0.0,
                        color: 0,
                        seed: Noise(self.world.terrain.seed ^ self.tick as u32)
                            .hash(spark.x as i32, spark.y as i32)
                            .max(1),
                        x: spark.x,
                        y: spark.y,
                        vx: spark.vx,
                        vy: spark.vy,
                        mat: 14,
                    };
                    if self.leaf_water.is_wet(&leaf, &self.world, self.tick) {
                        self.grains.push(leaf);
                        spark.life = 0.0;
                        continue;
                    }
                }
                let curl = (spark.x * 0.09 + spark.y * 0.07 + self.tick as f32 * 0.05).sin();
                spark.vx += (self.wind + curl * 14.0 - spark.vx) * dt * 2.0;
                spark.vy += (10.0 + curl * 8.0 - spark.vy) * dt * 1.3;
                let f = self.motion_wind.sample([spark.x, spark.y]);
                let delta = f.delta_velocity(
                    [spark.vx, spark.vy],
                    crate::catalog::get().material_profiles()[14]
                        .flow_response
                        .linear_drag
                        * dt,
                );
                spark.vx += delta[0];
                spark.vy += delta[1];
            } else if spark.kind == 49 {
                if spark.life <= 0.0 {
                    continue;
                }
                if spark.x < self.camera[0] - 64.0
                    || spark.x > self.camera[0] + 464.0
                    || spark.y < self.camera[1] - 64.0
                    || spark.y > self.camera[1] + 364.0
                {
                    spark.life = 0.0;
                    continue;
                }
                crate::spark_physics::step_with_water(
                    spark,
                    &self.world,
                    &contacts,
                    self.wind,
                    dt,
                    &mut self.spark_water,
                );
                continue;
            } else {
                spark.vx += self.wind * dt * 0.7;
                spark.vy += 32.0 * dt;
            }
            let nx = spark.x + spark.vx * dt;
            let ny = spark.y + spark.vy * dt;
            spark.x = nx;
            spark.y = ny;
        }
        self.sparks.retain(|s| s.life > 0.0);
        if self.sparks.len() > 2048 {
            self.sparks.drain(..self.sparks.len() - 2048);
        }

        self.weather.step_with_forces(
            &self.world,
            |x, y| contacts.rain_solid(x, y),
            self.camera,
            (self.tick, self.wind),
            &mut self.water_pours,
            Some(crate::engine::fields::ForceSources {
                fields: &self.physics.fields,
                flows: &self.physics.flows,
            }),
        );
        self.fire.rain(&self.weather.wet_cells);
        self.snow.set_player(
            (!self.free_camera).then_some(&self.player),
            self.facing.right,
        );
        self.snow.step_with_water(
            &mut self.world,
            &self.physics,
            self.camera,
            self.tick,
            self.wind,
            &self.fire.sources,
            &mut self.water_pours,
            &mut self.water_contacts,
        );
        let water_possible = self
            .water_contacts
            .region_possible(&self.world, self.camera);
        // Only the viewport plus one chunk is active. Offscreen grains retain state.
        let cam = self.camera;
        #[cfg(test)]
        let reference_work = self.reference_granular_work;
        #[cfg(not(test))]
        let reference_work = false;
        let cache_origin = [
            ((cam[0] - 128.0).floor() as i32).div_euclid(32),
            ((cam[1] - 128.0).floor() as i32).div_euclid(32),
        ];
        let cache_end = [
            ((cam[0] + 528.0).floor() as i32).div_euclid(32),
            ((cam[1] + 428.0).floor() as i32).div_euclid(32),
        ];
        self.support_cache.reset(
            cache_origin,
            [
                (cache_end[0] - cache_origin[0] + 1) as usize,
                (cache_end[1] - cache_origin[1] + 1) as usize,
            ],
        );
        self.particle_rates.update_dt(dt);
        let rates = &self.particle_rates;
        let catalog_lease = crate::catalog::get();
        let material_table = catalog_lease.material_table();
        let flutter_profiles = catalog_lease.particle_flutter_table();
        let flutter_time = self.tick as f32 / 60.0;
        let profiles = catalog_lease.material_profiles();
        let fields = &self.physics.fields;
        let has_fields = !fields.is_empty();
        let flows = &self.physics.flows;
        let flow_rates = if flows.is_empty() && self.motion_wind.is_empty() {
            None
        } else {
            Some(std::array::from_fn::<_, 256, _>(|i| {
                profiles[i].flow_response.linear_drag * dt
            }))
        };
        let mut i = 0;
        while i < self.grains.len() {
            let g = &mut self.grains[i];
            if g.x < cam[0] - 128.0
                || g.x > cam[0] + 528.0
                || g.y < cam[1] - 128.0
                || g.y > cam[1] + 428.0
            {
                i += 1;
                continue;
            }
            if water_possible && g.mat == crate::snow::SNOW {
                self.water_contacts.prefetch_motion(
                    &self.world,
                    [g.x, g.y],
                    [g.vx, g.vy],
                    self.tick,
                );
                match self.water_contacts.melt_point(
                    &self.world,
                    [g.x, g.y],
                    self.tick,
                    &mut self.water_pours,
                ) {
                    crate::water_contacts::Melt::Melted => {
                        self.grains.swap_remove(i);
                        continue;
                    }
                    crate::water_contacts::Melt::Pending => {
                        i += 1;
                        continue;
                    }
                    crate::water_contacts::Melt::Dry => (),
                }
            }
            if g.seed == 0 {
                g.seed = Noise(self.world.terrain.seed ^ self.tick as u32)
                    .hash((g.x * 17.0) as i32 ^ i as i32, (g.y * 31.0) as i32)
                    .max(1);
            }
            if self.gpu_grains.eligible(g)
                && !has_fields
                && flows.is_empty()
                && [-2.0, 0.0, 2.0].iter().all(|dx| {
                    [-2.0, 0.0, 2.0].iter().all(|dy| {
                        !self
                            .world
                            .solid((g.x + dx).floor() as i32, (g.y + dy).floor() as i32)
                            && !contacts.point_solid(g.x + dx, g.y + dy)
                    })
                })
            {
                let grain = self.grains.swap_remove(i);
                if let Err(grain) = self.gpu_grains.enroll(grain) {
                    self.grains.push(grain);
                    i += 1;
                }
                continue;
            }
            let field_acceleration = if has_fields {
                fields.acceleration([g.x, g.y], profiles[g.mat as usize].field_response, None)
            } else {
                [0.0; 2]
            };
            let motion_flow = self.motion_wind.sample([g.x, g.y]);
            let motion_delta = motion_flow.delta_velocity(
                [g.vx, g.vy],
                profiles[g.mat as usize].flow_response.linear_drag * dt,
            );
            let flow = if flow_rates.as_ref().is_some_and(|r| r[g.mat as usize] > 0.0) {
                flows.sample([g.x, g.y], None)
            } else {
                Default::default()
            };
            let flow_delta = flow.delta_velocity(
                [g.vx, g.vy],
                flow_rates.as_ref().map_or(0.0, |r| r[g.mat as usize]),
            );
            let flow_active = flow_delta[0].abs()
                + flow_delta[1].abs()
                + motion_delta[0].abs()
                + motion_delta[1].abs()
                > 0.01;
            let field_active =
                field_acceleration[0].abs() + field_acceleration[1].abs() > 0.01 || flow_active;
            let random = |salt: i32| Noise(g.seed).hash(salt, 71) as f32 / u32::MAX as f32;
            if g.mat == 14
                && !field_active
                && !self.leaf_water.is_wet(g, &self.world, self.tick)
                && g.vx.abs() < 0.2
                && g.vy.abs() < 0.2
                && self.wind.abs() < 12.0
                && (self
                    .world
                    .solid(g.x.floor() as i32, (g.y + 0.75).floor() as i32)
                    || contacts.point_solid(g.x, g.y + 0.75))
            {
                g.vx = 0.0;
                g.vy = 0.0;
                i += 1;
                continue;
            }
            if self
                .world
                .get(g.x.floor() as i32, g.y.floor() as i32)
                .is_some_and(crate::reactive_liquids::solid_material)
                || contacts.point_solid(g.x, g.y)
            {
                let mut clear = false;
                for up in 1..=12 {
                    let yy = g.y - up as f32 * 0.5;
                    if self.world.get(g.x.floor() as i32, yy.floor() as i32) == Some(0)
                        && !contacts.point_solid(g.x, yy)
                    {
                        g.y = yy;
                        clear = true;
                        break;
                    }
                }
                if !clear {
                    g.y -= 0.75;
                    g.vy = 0.0;
                    i += 1;
                    continue;
                }
            }
            if g.mat == crate::snow::SNOW && self.snow.hot(g.x, g.y) && self.water_pours.len() < 64
            {
                self.water_pours
                    .push([g.x.floor() as i32, g.y.floor() as i32, 0, 256]);
                self.grains.swap_remove(i);
                continue;
            }
            let stamp =
                if g.vx.abs() <= 0.1 && g.vy.abs() <= 0.1 && material_table[g.mat as usize].loose {
                    crate::settling::grain_support_stamp(
                        &self.world,
                        &contacts,
                        &mut self.support_cache,
                        [g.x, g.y],
                        reference_work,
                    )
                } else {
                    0
                };
            let load_stamp = |stamp: u64| {
                if field_active {
                    stamp
                        ^ u64::from(field_acceleration[0].to_bits()).rotate_left(17)
                        ^ u64::from(field_acceleration[1].to_bits()).rotate_left(39)
                        ^ if flow_active {
                            u64::from(flow.velocity[0].to_bits()).rotate_left(9)
                                ^ u64::from(flow.velocity[1].to_bits()).rotate_left(31)
                                ^ u64::from(flow.coverage.to_bits()).rotate_left(51)
                        } else {
                            0
                        }
                } else {
                    stamp
                }
            };
            if self.grain_rest.resting(
                g,
                load_stamp(stamp),
                (!self.free_camera).then_some(&self.player),
                self.wind,
                self.tick,
            ) {
                i += 1;
                continue;
            }
            let material = &material_table[g.mat as usize];
            let acceleration = material.acceleration[0]
                + if material.acceleration[1] == 0.0 {
                    0.0
                } else {
                    random(3) * material.acceleration[1]
                };
            let terminal = material.terminal_speed[0]
                + if material.terminal_speed[1] == 0.0 {
                    0.0
                } else {
                    random(5) * material.terminal_speed[1]
                };
            let mut air = self.wind;
            let individual_drag = if let Some(profile) = &flutter_profiles[g.mat as usize] {
                let flutter = profile.sample(
                    flutter_time,
                    dt,
                    [random(7), random(11), random(13), random(17), random(19)],
                );
                air += flutter.lateral_air_velocity;
                g.vy += flutter.vertical_delta_velocity;
                Some(flutter.air_drag)
            } else {
                None
            };
            g.vx += (air - g.vx) * rates.air_with_override(g.mat, individual_drag);
            g.vy = (g.vy + acceleration * dt).min(terminal);
            if field_active {
                g.vx += field_acceleration[0] * dt;
                g.vy += field_acceleration[1] * dt;
            }
            if let Some(rates) = &flow_rates {
                let delta = flow.delta_velocity([g.vx, g.vy], rates[g.mat as usize]);
                g.vx += delta[0];
                g.vy += delta[1];
            }
            let delta = motion_flow.delta_velocity(
                [g.vx, g.vy],
                profiles[g.mat as usize].flow_response.linear_drag * dt,
            );
            g.vx += delta[0];
            g.vy += delta[1];
            if g.mat == 14 {
                self.leaf_water
                    .apply(g, &self.world, self.wind, self.tick, dt);
            }
            let steps = ((g.vx.abs().max(g.vy.abs()) * dt / 0.45).ceil() as i32).max(1);
            let blocked = |x: f32, y: f32| {
                self.world.solid(x.floor() as i32, y.floor() as i32) || contacts.point_solid(x, y)
            };
            let mut rest = false;
            let mut melted = false;
            let mut melt_pending = false;
            for _ in 0..steps {
                let nx = (g.x + g.vx * dt / steps as f32).clamp(0.0, (WIDTH - 1) as f32);
                let ny = (g.y + g.vy * dt / steps as f32).clamp(0.0, (HEIGHT - 1) as f32);
                if water_possible && g.mat == crate::snow::SNOW {
                    match self.water_contacts.melt_point(
                        &self.world,
                        [nx, ny],
                        self.tick,
                        &mut self.water_pours,
                    ) {
                        crate::water_contacts::Melt::Melted => {
                            melted = true;
                            break;
                        }
                        crate::water_contacts::Melt::Pending => {
                            melt_pending = true;
                            break;
                        }
                        crate::water_contacts::Melt::Dry => (),
                    }
                }
                if !blocked(nx, ny) {
                    g.x = nx;
                    g.y = ny;
                    continue;
                }
                // Resolve the normal only. Floor contact must retain tangential momentum.
                let wall = blocked(nx, g.y);
                let floor = blocked(g.x, ny);
                if !wall {
                    g.x = nx;
                }
                if !floor && wall {
                    g.y = ny;
                    g.vx = 0.0;
                } else if g.vy >= 0.0 {
                    g.vy = 0.0;
                    rest = true;
                } else {
                    g.vy = 0.0;
                }
            }
            if melted {
                self.grains.swap_remove(i);
                continue;
            }
            if melt_pending {
                i += 1;
                continue;
            }
            let mut deposited = false;
            if rest {
                if let Some(v) = contacts.contact_velocity(g.x, g.y + 0.75) {
                    g.vx += (v[0] - g.vx) * 0.5;
                }
                g.vx *= rates.floor(g.mat);
                if g.mat == 14 {
                    if self.wind.abs() < 12.0 && g.vx.abs() < 3.0 {
                        g.vx = 0.0;
                        g.vy = 0.0;
                    }
                } else {
                    let x = g.x.floor() as i32;
                    let y = g.y.floor() as i32;
                    let parity = if g.vx.abs() > 1.0 {
                        g.vx.signum() as i32
                    } else if g.seed & 1 == 0 {
                        1
                    } else {
                        -1
                    };
                    if let Some(side) = crate::granular::downhill(
                        &self.world,
                        &contacts,
                        x,
                        y,
                        g.mat,
                        false,
                        parity,
                    ) {
                        g.vx += side as f32 * 100.0 * dt;
                        g.vy = 8.0;
                    } else if g.vx.abs() < 8.0 && !(g.mat == 17 && g.burning > 0.05) {
                        deposited = crate::granular::deposit(
                            &mut self.world,
                            &contacts,
                            [g.x, g.y],
                            g.mat,
                            self.tick,
                        );
                    }
                }
            }
            if rest && !deposited {
                let stamp = if stamp == 0 {
                    crate::settling::grain_support_stamp(
                        &self.world,
                        &contacts,
                        &mut self.support_cache,
                        [g.x, g.y],
                        reference_work,
                    )
                } else {
                    stamp
                };
                self.grain_rest.observe(g, load_stamp(stamp), self.tick);
            }
            if deposited {
                // Deposition reaches at most five cells from this particle. Include
                // the adjacent tile plus the support signature's one-tile halo.
                let tx = (g.x.floor() as i32).div_euclid(32);
                let ty = (g.y.floor() as i32).div_euclid(32);
                self.support_cache
                    .invalidate([tx - 2, ty - 2], [tx + 2, ty + 2]);
                self.grains.swap_remove(i);
            } else {
                i += 1
            }
        }
        // Material-specific settling across chunk boundaries, restricted to camera.
        if self.tick.is_multiple_of(2) {
            let x0 = cam[0] as i32 - 8;
            let y0 = cam[1] as i32 - 8;
            let direction = if self.tick.is_multiple_of(4) { 1 } else { -1 };
            let tx0 = x0.div_euclid(32);
            let ty0 = y0.div_euclid(32);
            let nx = (x0 + 415).div_euclid(32) - tx0 + 1;
            let ny = (y0 + 315).div_euclid(32) - ty0 + 1;
            let mut active = [false; 224];
            let mut gpu_active = [0; 224];
            let gpu_cells = self.gpu_grains.enabled
                && self.gpu_grains.cells.enabled
                && !self.gpu_grains.checkpoint
                && !has_fields
                && flows.is_empty();
            for ry in 0..ny {
                for rx in 0..nx {
                    let tx = tx0 + rx;
                    let ty = ty0 + ry;
                    let stamp = crate::settling::support_stamp(&self.world, &contacts, tx, ty);
                    let near = !self.free_camera
                        && (self.player.x - tx as f32 * 32.0 - 16.0).abs() < 32.0
                        && (self.player.y + 19.0 - ty as f32 * 32.0 - 16.0).abs() < 32.0;
                    let hot =
                        !self.fire.sources.is_empty() || !self.reactive_liquids.sources.is_empty();
                    // Audit one sleeping region at a time without renewing its 30-tick activity window.
                    let water_audit = water_possible
                        && self.tick.is_multiple_of(6)
                        && (self.tick / 6).wrapping_add((tx + ty * 17) as u64) % 16 < 2;
                    active[(ry * nx + rx) as usize] =
                        self.tile_rest
                            .active((tx, ty), stamp, self.tick, near || hot)
                            || water_audit;
                    if gpu_cells
                        && active[(ry * nx + rx) as usize]
                        && crate::gpu_cells::safe_tile(self, tx, ty, &contacts)
                    {
                        gpu_active[(ry * nx + rx) as usize] = 1;
                    }
                }
            }
            self.gpu_grains.cells.batch = gpu_cells.then_some(crate::gpu_cells::Batch {
                tick: self.tick,
                rect: [x0, y0, 416, 316],
                tiles: [tx0, ty0, nx, ny],
                active: gpu_active,
            });
            let mut materials = [0; 416];
            let mut below = [0; 416];
            for y in (y0..y0 + 316).rev() {
                let row = (y.div_euclid(32) - ty0) * nx;
                if !active[row as usize..(row + nx) as usize].iter().any(|&v| v) {
                    continue;
                }
                self.world.material_row(x0, y, &mut materials, 0);
                // This pass only adds to the lower row. Its occupied cells stay
                // occupied; removals in the current row update `materials` below.
                self.world.material_row(x0, y + 1, &mut below, 0);
                let mut k = 0;
                while k < 416 {
                    let x = if direction == 1 { x0 + k } else { x0 + 415 - k };
                    if !active[(row + x.div_euclid(32) - tx0) as usize] {
                        k += if direction == 1 {
                            32 - x.rem_euclid(32)
                        } else {
                            x.rem_euclid(32) + 1
                        };
                        continue;
                    }
                    k += 1;
                    let mat = materials[(x - x0) as usize];
                    if gpu_active[(row + x.div_euclid(32) - tx0) as usize] != 0
                        && crate::gpu_cells::supported(mat)
                    {
                        continue;
                    }
                    if mat == crate::snow::SNOW
                        && water_possible
                        && self.tick.is_multiple_of(6)
                        && self.water_contacts.melt_surface(
                            &self.world,
                            [x, y],
                            self.tick,
                            &mut self.water_pours,
                        )
                    {
                        self.world.set(x, y, 0);
                        materials[(x - x0) as usize] = 0;
                        continue;
                    }
                    if mat == crate::snow::SNOW
                        && self.tick.is_multiple_of(6)
                        && self.snow.melt_cell(
                            &mut self.world,
                            x,
                            y,
                            self.tick,
                            &mut self.water_pours,
                        )
                    {
                        materials[(x - x0) as usize] = 0;
                        continue;
                    }
                    let column = (x - x0) as usize;
                    if !reference_work
                        && column > 0
                        && column + 1 < materials.len()
                        && crate::reactive_liquids::solid_material(materials[column - 1])
                        && crate::reactive_liquids::solid_material(materials[column + 1])
                        && crate::reactive_liquids::solid_material(below[column])
                    {
                        continue;
                    }
                    let period = match mat {
                        3 => 1,
                        4 => 2,
                        5 => 4,
                        7 => 12,
                        11 => 1,
                        17 => 2,
                        21 => 6,
                        8 => 4,
                        _ => {
                            // Reuse the active-tile scan. No new whole-world pass;
                            // generated/restored specks and support edits enter here.
                            if mat != 0
                                && fracture::cohesive(mat)
                                && !crate::reactive_liquids::solid_material(below[column])
                                && (column == 0
                                    || !crate::reactive_liquids::solid_material(
                                        materials[column - 1],
                                    ))
                                && (column + 1 == materials.len()
                                    || !crate::reactive_liquids::solid_material(
                                        materials[column + 1],
                                    ))
                                && !self.buildings.contains(x, y)
                                && fracture::isolated_ground(&self.world, x, y).is_some()
                                && !contacts.cell_overlap(x, y + 1)
                            {
                                if self.grains.len() < 24000 {
                                    let color = self.world.color(x, y);
                                    self.world.set(x, y, 0);
                                    materials[column] = 0;
                                    self.grains.push(Grain {
                                        x: x as f32 + 0.5,
                                        y: y as f32 + 0.5,
                                        vx: 0.0,
                                        vy: 0.0,
                                        mat: fracture::debris(mat),
                                        color,
                                        seed: 0,
                                        ember: 0.0,
                                        burning: 0.0,
                                    });
                                } else {
                                    self.tile_rest.keep_active(
                                        (x.div_euclid(32), y.div_euclid(32)),
                                        self.tick,
                                    );
                                }
                            }
                            continue;
                        }
                    };
                    if self.buildings.contains(x, y) {
                        continue;
                    }
                    if self.world.get(x, y + 1) == Some(0)
                        && !contacts.cell_overlap(x, y + 1)
                        && self.grains.len() < 24000
                    {
                        self.world.set(x, y, 0);
                        materials[column] = 0;
                        self.grains.push(Grain {
                            ember: 0.0,
                            burning: 0.0,
                            color: 0,
                            seed: 0,
                            x: x as f32 + 0.5,
                            y: y as f32 + 0.5,
                            vx: (Noise(self.world.terrain.seed).hash(x, y) % 11) as f32 - 5.0,
                            vy: (Noise(self.world.terrain.seed).hash(x, y + 19) % 9) as f32,
                            mat,
                        });
                        continue;
                    }
                    let exposed =
                        self.world.get(x - 1, y) == Some(0) || self.world.get(x + 1, y) == Some(0);
                    let touched = exposed
                        && ((!self.free_camera
                            && (x as f32 + 0.5 - self.player.x).abs() < 6.0
                            && y as f32 + 0.5 > self.player.y - 1.5
                            && (y as f32) < self.player.y + 21.0)
                            || contacts.moving_contact(x as f32 + 0.5, y as f32 + 0.5));
                    if self.grains.len() < 24000
                        && let Some(side) = crate::granular::downhill(
                            &self.world,
                            &contacts,
                            x,
                            y,
                            mat,
                            touched,
                            direction,
                        )
                    {
                        self.world.set(x, y, 0);
                        materials[column] = 0;
                        self.grains.push(Grain {
                            ember: 0.0,
                            burning: 0.0,
                            color: 0,
                            seed: 0,
                            x: x as f32 + 0.5 + side as f32 * 0.65,
                            y: y as f32 + 0.5,
                            vx: side as f32 * if touched { 38.0 } else { 22.0 },
                            vy: 12.0,
                            mat,
                        });
                        continue;
                    }
                    if !(self.tick / 2).is_multiple_of(period) {
                        continue;
                    }
                    for dx in [0, direction, -direction] {
                        if mat == 7 && dx != 0 {
                            continue;
                        }
                        if (dx == 0 || self.world.get(x + dx, y) == Some(0))
                            && self.world.get(x + dx, y + 1) == Some(0)
                            && !contacts.cell_overlap(x + dx, y + 1)
                        {
                            self.world.set(x, y, 0);
                            materials[column] = 0;
                            self.world.set(x + dx, y + 1, mat);
                            break;
                        }
                    }
                }
            }
        }
        let mut ice = std::mem::take(&mut self.thermal.ice);
        ice.step(self, dt);
        self.thermal.ice = ice;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mass(s: &Simulation) -> usize {
        s.world
            .chunks
            .values()
            .map(|c| c.cells.iter().filter(|&&m| m != 0).count())
            .sum::<usize>()
            + s.grains.len()
            + s.physics
                .props
                .iter()
                .filter(|p| p.kind == BodyKind::TerrainChunk)
                .filter_map(|p| p.raster.as_ref())
                .map(Raster::count)
                .sum::<usize>()
    }
    #[test]
    fn explosion_yield_is_accounted_and_settling_preserves_the_residue() {
        let mut s = Simulation::new(137);
        // Isolate blast conservation from weather and newly populated foliage.
        s.weather.enabled = false;
        s.snow.enabled = false;
        s.forest.sites.clear();
        s.buildings.central_placed = true;
        s.scenery.populate(&mut s.world, &mut s.physics, s.camera);
        let x = s.player.x;
        let y = s.world.terrain.surface(x as i32);
        let before = mass(&s);
        let report = s.blast(x, y as f32 + 4.0, 19.0);
        assert!(!s.grains.is_empty());
        assert_eq!(mass(&s) + report.lost_total(), before);
        for _ in 0..180 {
            s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0);
        }
        assert_eq!(mass(&s) + report.lost_total(), before);
    }
    #[test]
    fn dense_granular_cache_and_interior_skip_match_the_reference_after_support_edits() {
        fn scene(mat: u8, reference: bool) -> Simulation {
            let mut s = Simulation::new(137);
            s.free_camera = true;
            s.camera = [0.0; 2];
            s.wind = 0.0;
            s.weather.enabled = false;
            s.snow.enabled = false;
            s.reference_granular_work = reference;
            s.world.chunks.clear();
            s.physics = Physics::new(20.0, 220.0);
            for cy in 0..3 {
                for cx in 0..4 {
                    let mut c = s.world.terrain.generate(cx, cy);
                    c.cells.fill(0);
                    c.background.fill(0);
                    c.water.fill(0.0);
                    c.anchors.fill(0);
                    s.world.chunks.insert((cx, cy), c);
                }
            }
            for y in 240..300 {
                for x in 0..512 {
                    s.world.set(x, y, 2);
                }
            }
            for y in 170..240 {
                for x in 96..288 {
                    s.world.set(x, y, mat);
                }
            }
            s
        }
        for mat in [3, 7, 21] {
            let mut fast = scene(mat, false);
            let mut reference = scene(mat, true);
            for frame in 0..96 {
                if frame == 32 {
                    for s in [&mut fast, &mut reference] {
                        for y in 230..246 {
                            for x in 120..140 {
                                s.world.set(x, y, 0);
                            }
                        }
                    }
                }
                for s in [&mut fast, &mut reference] {
                    s.step(&Input::default(), [380.0, 100.0], 1.0 / 60.0);
                }
                for (&key, c) in &fast.world.chunks {
                    assert_eq!(
                        c.cells, reference.world.chunks[&key].cells,
                        "material={mat} frame={frame} chunk={key:?}"
                    );
                }
                let state = |s: &Simulation| {
                    s.grains
                        .iter()
                        .map(|g| {
                            (
                                g.x.to_bits(),
                                g.y.to_bits(),
                                g.vx.to_bits(),
                                g.vy.to_bits(),
                                g.mat,
                                g.seed,
                            )
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(
                    state(&fast),
                    state(&reference),
                    "particle mismatch material={mat} frame={frame}"
                );
                assert_eq!(fast.water_pours, reference.water_pours);
            }
        }
    }
    #[test]
    fn player_lands_and_jump_has_weight() {
        let mut s = Simulation::new(137);
        for _ in 0..120 {
            s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0)
        }
        assert!(s.player.grounded);
        let y = s.player.y;
        s.step(
            &Input {
                jump: true,
                ..Default::default()
            },
            [0.0, 0.0],
            1.0 / 60.0,
        );
        assert!(s.player.y < y);
        for _ in 0..120 {
            s.step(&Input::default(), [0.0, 0.0], 1.0 / 60.0)
        }
        assert!(s.player.grounded);
        assert!((s.player.y - y).abs() < 1.0);
    }
}
