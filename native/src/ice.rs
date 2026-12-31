//! Game adapter for phase-carrier ownership and connected solid bodies.
use crate::{
    engine::{connected_support, material::Phase, thermal::ThermalState},
    fracture::{Raster, Voxel},
    physics::Physics,
    simulation::Simulation,
    world::{Key, World},
};
use std::collections::{BTreeSet, HashSet};
#[derive(Default)]
pub struct IceSystem {
    contacts: crate::engine::thermal_contacts::ThermalContacts,
    held: bool,
    check_after: u64,
    dirty: bool,
    initialized: bool,
    chunks: usize,
    known: bool,
    camera: [i32; 2],
    revision: u64,
    fuse_release: bool,
    heat_sources: Vec<([f32; 2], f32, f32, f32)>,
    pub(crate) melt: BTreeSet<u32>,
}
impl IceSystem {
    pub fn holding(&self) -> bool {
        self.held
    }
    pub fn input(&mut self, down: bool, tick: u64) -> bool {
        let released = self.held && !down;
        if released {
            self.dirty = true;
            self.check_after = tick + 2;
            self.fuse_release = true;
        }
        if down {
            self.known = true;
        }
        self.held = down;
        released
    }
    pub fn changed(&mut self, tick: u64) {
        if self.known {
            self.dirty = true;
            self.check_after = tick + 2;
        }
    }
    fn components(&self, world: &World, camera: [f32; 2]) -> Vec<Vec<[i32; 2]>> {
        let solid = crate::game_data::initial().world.thermal.solid;
        let mut seeds = Vec::new();
        for (&(cx, cy), chunk) in world.chunks.iter() {
            if cx * 128 > camera[0] as i32 + 432
                || (cx + 1) * 128 < camera[0] as i32 - 32
                || cy * 128 > camera[1] as i32 + 332
                || (cy + 1) * 128 < camera[1] as i32 - 32
            {
                continue;
            }
            for (i, &m) in chunk.cells.iter().enumerate() {
                if m == solid {
                    seeds.push([cx * 128 + (i % 128) as i32, cy * 128 + (i / 128) as i32]);
                }
            }
        }
        seeds.sort_unstable();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut remaining: usize = 32768;
        for seed in seeds {
            if seen.contains(&seed) || remaining == 0 {
                continue;
            }
            let component = connected_support::collect(seed, remaining.min(16384), |p| {
                world.get(p[0], p[1]).map(|m| {
                    (
                        m == solid,
                        m != solid
                            && crate::reactive_liquids::solid_material(m)
                            && !crate::catalog::get().material(m).loose,
                    )
                })
            });
            remaining = remaining.saturating_sub(component.cells.len());
            seen.extend(component.cells.iter().copied());
            if component.complete && !component.held && !component.cells.is_empty() {
                out.push(component.cells);
            }
        }
        out
    }
    pub fn snapshot_keys(&mut self, sim: &Simulation) -> Option<Vec<Key>> {
        let camera = sim.camera.map(|v| (v as i32).div_euclid(128));
        if self.revision != sim.world.phase_revision {
            self.dirty = true;
            self.revision = sim.world.phase_revision;
        }
        if !self.initialized || camera != self.camera || self.chunks != sim.world.chunks.len() {
            self.chunks = sim.world.chunks.len();
            self.dirty = true;
            self.initialized = true;
            self.camera = camera;
        }
        if self.held || sim.tick < self.check_after || (!self.dirty && self.melt.is_empty()) {
            return None;
        }
        self.dirty = false;
        let pieces = self.components(&sim.world, sim.camera);
        self.known = !pieces.is_empty()
            || sim.world.chunks.values().any(|c| {
                c.cells
                    .contains(&crate::game_data::initial().world.thermal.solid)
            });
        let mut keys = BTreeSet::new();
        for piece in pieces {
            for [x, y] in piece {
                let key = World::location(x, y).0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        keys.insert((key.0 + dx, key.1 + dy));
                    }
                }
            }
        }
        for id in &self.melt {
            if let Some(p) = sim.physics.props.iter().find(|p| p.id == *id) {
                for position in points(&sim.physics, p.id) {
                    let key =
                        World::location(position[0].floor() as i32, position[1].floor() as i32).0;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            keys.insert((key.0 + dx, key.1 + dy));
                        }
                    }
                }
            }
        }
        if keys.is_empty() {
            None
        } else {
            Some(keys.into_iter().collect())
        }
    }
    /// Runs only after a GPU checkpoint made the selected carriers CPU-owned.
    pub fn detach(&mut self, sim: &mut Simulation) -> usize {
        let settings = &crate::game_data::initial().world.thermal;
        let catalog_lease = crate::catalog::get();
        let library = catalog_lease.material_library();
        let material = library
            .material(
                crate::catalog::get()
                    .material_index(settings.solid)
                    .unwrap(),
            )
            .unwrap();
        let curve = library
            .substance(material.substance)
            .unwrap()
            .thermal
            .as_ref()
            .unwrap();
        let melting = curve
            .boundary_temperature(Phase::Solid, Phase::Liquid)
            .unwrap();
        let mut released = 0;
        for cells in self.components(&sim.world, sim.camera) {
            if cells.iter().any(|p| {
                let key = World::location(p[0], p[1]).0;
                sim.world.chunks.get(&key).is_none_or(|c| c.water_on_gpu)
            }) {
                continue;
            }
            let voxels: Vec<_> = cells
                .iter()
                .map(|&[x, y]| Voxel {
                    x,
                    y,
                    mat: settings.solid,
                })
                .collect();
            let Some(raster) = Raster::from_full_voxels(&voxels) else {
                continue;
            };
            let mut energy = 0.0f64;
            let mut valid = true;
            for &[x, y] in &cells {
                let (key, i) = World::location(x, y);
                if let Some(data) = sim.world.water_thermal.get(&key) {
                    let quantity = data[crate::terrain::AREA + i] & 65535;
                    if quantity != 0 && quantity != 4096 {
                        valid = false;
                        break;
                    }
                    energy += f64::from(f32::from_bits(data[i]));
                }
            }
            if !valid {
                continue;
            }
            let mass = cells.len() as f64 * f64::from(settings.reference_mass_per_cell);
            let base = curve.at_temperature(mass, Phase::Solid, melting).unwrap();
            let Ok(state) = ThermalState::new(mass, base.enthalpy() + energy) else {
                continue;
            };
            let Some(id) = sim.physics.spawn_raster(raster) else {
                continue;
            };
            sim.physics
                .props
                .iter_mut()
                .find(|p| p.id == id)
                .unwrap()
                .thermal = Some(state);
            let positions: Vec<_> = cells
                .iter()
                .map(|p| [p[0] as f32 + 0.5, p[1] as f32 + 0.5])
                .collect();
            let mut targets = if self.fuse_release {
                touching(&sim.physics, &positions, id)
            } else {
                Vec::new()
            };
            for bond in sim.physics.welds.specs() {
                if bond
                    .anchor
                    .into_iter()
                    .chain(bond.anchors.iter().copied())
                    .any(|p| cells.contains(&[p[0], p[1]]))
                {
                    targets.push(bond.a);
                }
            }
            targets.sort_unstable();
            targets.dedup();
            for target in targets {
                weld(&mut sim.physics, id, Some(target), None);
            }
            for &[x, y] in &cells {
                sim.world.set(x, y, 0);
                let (key, i) = World::location(x, y);
                if let Some(c) = sim.world.chunks.get_mut(&key) {
                    c.anchors[i] = 0;
                }
                if let Some(data) = sim.world.water_thermal.get_mut(&key) {
                    data[i] = 0;
                    data[crate::terrain::AREA + i] = 0;
                }
            }
            released += 1;
        }
        sim.world.structural_changes.clear();
        self.fuse_release = false;
        self.melt_bodies(sim);
        self.dirty = false;
        self.revision = sim.world.phase_revision;
        released
    }
    pub fn step(&mut self, sim: &mut Simulation, dt: f32) {
        if !sim.physics.props.iter().any(|p| p.thermal.is_some())
            && (!self.held || sim.thermal.cold.is_empty())
        {
            self.melt.clear();
            return;
        }
        let settings = &crate::game_data::initial().world.thermal;
        let catalog_lease = crate::catalog::get();
        let library = catalog_lease.material_library();
        let m = library
            .material(
                crate::catalog::get()
                    .material_index(settings.solid)
                    .unwrap(),
            )
            .unwrap();
        let curve = library
            .substance(m.substance)
            .unwrap()
            .thermal
            .as_ref()
            .unwrap();
        let melting = curve
            .boundary_temperature(Phase::Solid, Phase::Liquid)
            .unwrap();
        self.heat_sources.clear();
        let sources = &mut self.heat_sources;
        for j in &sim.thermal.cold {
            sources.push((
                j.position,
                settings.freeze_radius,
                settings.freeze_temperature_k,
                settings.conductance,
            ));
        }
        for f in sim.fire.sources.iter().filter(|f| f.position[3] > 0.1) {
            sources.push((
                [f.position[0], f.position[1]],
                (f.position[2] + 4.0).clamp(4.0, 24.0),
                settings.flame_temperature_k,
                settings.conductance * f.position[3].clamp(0.1, 1.0),
            ));
        }
        for p in &mut sim.physics.props {
            let Some(mut state) = p.thermal else {
                continue;
            };
            let t = sim.physics.scene.bodies[p.handle].translation() * crate::physics::PX;
            if t.x < sim.camera[0] - 64.0
                || t.x > sim.camera[0] + 464.0
                || t.y < sim.camera[1] - 64.0
                || t.y > sim.camera[1] + 364.0
            {
                continue;
            }
            let mut pixels = None;
            for &(position, radius, target, k) in sources.iter() {
                let reach = radius + p.size[0].hypot(p.size[1]) * 0.5;
                let distance = (t.x - position[0]).hypot(t.y - position[1]);
                if distance >= reach {
                    continue;
                }
                let pixels = *pixels
                    .get_or_insert_with(|| p.raster.as_ref().map_or(1, |r| r.count()) as f32);
                let coverage = (1.0 - distance / reach).powi(2)
                    * (std::f32::consts::PI * radius * radius / pixels).min(1.0);
                let temperature = curve.sample(state).unwrap().temperature_k;
                let target_h = curve
                    .at_temperature(
                        state.mass(),
                        if f64::from(target) >= melting {
                            Phase::Liquid
                        } else {
                            Phase::Solid
                        },
                        f64::from(target),
                    )
                    .unwrap()
                    .enthalpy();
                let budget = target_h - state.enthalpy();
                let heat = ((f64::from(target) - temperature)
                    * f64::from(k * coverage * dt)
                    * state.mass())
                .clamp(budget.min(0.0), budget.max(0.0));
                curve.apply_energy(&mut state, heat).unwrap();
            }
            p.thermal = Some(state);
        }
        let props = &mut sim.physics.props;
        let camera = sim.camera;
        if settings.body_contact_conductance > 0.0 {
            let bodies = props
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    if p.thermal.is_none() || !p.physics_enabled {
                        return false;
                    }
                    let t = sim.physics.scene.bodies[p.handle].translation() * crate::physics::PX;
                    true && t.x >= camera[0] - 64.0
                        && t.x <= camera[0] + 464.0
                        && t.y >= camera[1] - 64.0
                        && t.y <= camera[1] + 364.0
                })
                .map(|(i, p)| (p.id, p.handle, i));
            for &(a, b) in
                self.contacts
                    .rebuild(&sim.physics.scene, bodies, sim.physics.welds.body_pairs())
            {
                let (left, right) = props.split_at_mut(b);
                curve
                    .exchange_contact(
                        left[a].thermal.as_mut().unwrap(),
                        curve,
                        right[0].thermal.as_mut().unwrap(),
                        f64::from(settings.body_contact_conductance),
                        f64::from(dt),
                    )
                    .unwrap();
            }
        }
        // Reconcile after all heat transfers; a previously liquid body may have
        // been cooled again while its GPU ownership checkpoint was deferred.
        for p in props.iter().filter(|p| p.thermal.is_some()) {
            let sample = curve.sample(p.thermal.unwrap()).unwrap();
            if sample.lower == Phase::Liquid && sample.upper == Phase::Liquid {
                self.melt.insert(p.id);
            } else {
                self.melt.remove(&p.id);
            }
        }
        if self.held {
            let cold: Vec<_> = sim.thermal.cold.iter().map(|c| c.position).collect();
            weld_contacts(
                &mut sim.physics,
                &sim.world,
                &cold,
                settings.freeze_growth_radius,
            );
        }
    }
    fn melt_bodies(&mut self, sim: &mut Simulation) {
        let settings = &crate::game_data::initial().world.thermal;
        let catalog_lease = crate::catalog::get();
        let library = catalog_lease.material_library();
        let material = library
            .material(
                crate::catalog::get()
                    .material_index(settings.solid)
                    .unwrap(),
            )
            .unwrap();
        let curve = library
            .substance(material.substance)
            .unwrap()
            .thermal
            .as_ref()
            .unwrap();
        let temperature = curve
            .boundary_temperature(Phase::Solid, Phase::Liquid)
            .unwrap();
        let pending: Vec<_> = self.melt.iter().copied().collect();
        for id in pending {
            let Some(p) = sim.physics.props.iter().find(|p| p.id == id) else {
                self.melt.remove(&id);
                continue;
            };
            let Some(state) = p.thermal else {
                self.melt.remove(&id);
                continue;
            };
            let positions = points(&sim.physics, id);
            let n = positions.len();
            if n == 0 {
                continue;
            }
            let excess = state.enthalpy()
                - curve
                    .at_temperature(state.mass(), Phase::Liquid, temperature)
                    .unwrap()
                    .enthalpy();
            if excess < -0.00001 {
                self.melt.remove(&id);
                continue;
            }
            let mut plan = std::collections::BTreeMap::<[i32; 2], u32>::new();
            let mut valid = true;
            for q in positions {
                let cell = q.map(|v| v.floor() as i32);
                let mut placed = false;
                for dy in 0..=8 {
                    let at = [cell[0], cell[1] - dy];
                    let (key, i) = World::location(at[0], at[1]);
                    let Some(c) = sim.world.chunks.get(&key) else {
                        continue;
                    };
                    if c.water_on_gpu || sim.world.get(at[0], at[1]) != Some(0) {
                        continue;
                    }
                    let old = (c.water[i] * 4096.0).round() as u32;
                    let extra = plan.get(&at).copied().unwrap_or(0);
                    if old + extra + 4096 <= 32768 {
                        *plan.entry(at).or_default() += 4096;
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            for (at, quantity) in plan {
                let (key, i) = World::location(at[0], at[1]);
                let c = sim.world.chunks.get_mut(&key).unwrap();
                c.water[i] += quantity as f32 / 4096.0;
                c.modified = true;
                let heat = (excess * f64::from(quantity) / (n as f64 * 4096.0)) as f32;
                if heat != 0.0 {
                    let data = sim
                        .world
                        .water_thermal
                        .entry(key)
                        .or_insert_with(|| vec![0; crate::terrain::AREA * 2]);
                    data[i] = (f32::from_bits(data[i]) + heat).to_bits();
                }
            }
            sim.physics.delete_prop(id);
            self.melt.remove(&id);
        }
    }
}

fn points(physics: &Physics, id: u32) -> Vec<[f32; 2]> {
    let Some(p) = physics.props.iter().find(|p| p.id == id) else {
        return Vec::new();
    };
    let Some(r) = &p.raster else {
        return Vec::new();
    };
    let pose = physics.scene.bodies[p.handle].position();
    r.voxels()
        .iter()
        .map(|v| {
            let local = rapier2d::prelude::Vector::new(
                (v.x - r.origin[0]) as f32 + 0.5 - r.width as f32 * 0.5,
                (v.y - r.origin[1]) as f32 + 0.5 - r.height as f32 * 0.5,
            ) / crate::physics::PX;
            let p = pose.transform_point(local) * crate::physics::PX;
            [p.x, p.y]
        })
        .collect()
}
fn contains(physics: &Physics, id: u32, point: [f32; 2]) -> bool {
    let Some(p) = physics.props.iter().find(|p| p.id == id) else {
        return false;
    };
    let Some(r) = &p.raster else {
        return false;
    };
    let q = physics.scene.bodies[p.handle]
        .position()
        .inverse_transform_point(
            rapier2d::prelude::Vector::new(point[0], point[1]) / crate::physics::PX,
        )
        * crate::physics::PX;
    r.at(q.x, q.y) != 0
}
fn touching(physics: &Physics, points: &[[f32; 2]], exclude: u32) -> Vec<u32> {
    physics
        .props
        .iter()
        .filter(|p| p.id != exclude && p.physics_enabled && is_ice(physics, p.id))
        .filter(|p| {
            let center = physics.scene.bodies[p.handle].translation() * crate::physics::PX;
            points.iter().any(|q| {
                (q[0] - center.x).abs() <= p.size[0].hypot(p.size[1]) * 0.5 + 2.0
                    && (q[1] - center.y).abs() <= p.size[0].hypot(p.size[1]) * 0.5 + 2.0
                    && [[1.1, 0.0], [-1.1, 0.0], [0.0, 1.1], [0.0, -1.1]]
                        .iter()
                        .any(|d| contains(physics, p.id, [q[0] + d[0], q[1] + d[1]]))
            })
        })
        .map(|p| p.id)
        .collect()
}
fn weld(physics: &mut Physics, a: u32, b: Option<u32>, anchor: Option<[i32; 3]>) {
    let Some(ha) = physics.props.iter().find(|p| p.id == a).map(|p| p.handle) else {
        return;
    };
    let b = b.and_then(|id| {
        physics
            .props
            .iter()
            .find(|p| p.id == id)
            .map(|p| (id, p.handle))
    });
    physics.welds.connect(
        &mut physics.scene,
        a,
        ha,
        b,
        anchor,
        crate::game_data::initial().world.thermal.ice_bond_impulse,
    );
}
fn weld_contacts(physics: &mut Physics, world: &World, cold: &[[f32; 2]], radius: f32) {
    let ids: Vec<_> = physics
        .props
        .iter()
        .filter(|p| p.physics_enabled && is_ice(physics, p.id))
        .map(|p| p.id)
        .collect();
    for id in ids {
        let affected: Vec<_> = points(physics, id)
            .into_iter()
            .filter(|p| {
                cold.iter()
                    .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < radius + 1.0)
            })
            .collect();
        if affected.is_empty() {
            continue;
        }
        for other in touching(physics, &affected, id) {
            weld(physics, id, Some(other), None);
        }
        let mut anchors = Vec::new();
        for p in &affected {
            for d in [[1.1, 0.0], [-1.1, 0.0], [0.0, 1.1], [0.0, -1.1]] {
                let at = [(p[0] + d[0]).floor() as i32, (p[1] + d[1]).floor() as i32];
                if let Some(mat) = world.get(at[0], at[1])
                    && crate::reactive_liquids::solid_material(mat)
                    && !crate::catalog::get().material(mat).loose
                {
                    let anchor = [at[0], at[1], i32::from(mat)];
                    if anchors.len() < 256 && !anchors.contains(&anchor) {
                        anchors.push(anchor);
                    }
                }
            }
        }
        for anchor in anchors {
            weld(physics, id, None, Some(anchor));
        }
    }
}

pub fn is_ice(physics: &Physics, id: u32) -> bool {
    let solid = crate::game_data::initial().world.thermal.solid;
    physics.props.iter().any(|p| {
        p.id == id
            && p.raster
                .as_ref()
                .is_some_and(|r| r.cells.iter().all(|&m| m == 0 || m == solid))
    })
}
