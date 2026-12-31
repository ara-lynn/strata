//! STRATA's heat-source adapter. Matter/energy and phase transitions live on GPU.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub body_contact_conductance: f32,
    pub freeze_growth_radius: f32,
    pub freeze_growth_conductance: f32,
    pub ice_bond_impulse: [f32; 2],
    pub solid: u8,
    pub liquid: u8,
    pub freeze_temperature_k: f32,
    pub flame_temperature_k: f32,
    pub conductance: f32,
    pub conductivity: f32,
    pub reference_mass_per_cell: f32,
    pub freeze_speed: f32,
    pub freeze_radius: f32,
    pub freeze_lifetime: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            body_contact_conductance: 5.0,
            freeze_growth_radius: 24.0,
            freeze_growth_conductance: 12.0,
            ice_bond_impulse: [100.0, 100.0],
            solid: 13,
            liquid: 255,
            freeze_temperature_k: 223.15,
            flame_temperature_k: 363.15,
            conductance: 7.0,
            conductivity: 5.0,
            reference_mass_per_cell: 1.0,
            freeze_speed: 190.0,
            freeze_radius: 8.0,
            freeze_lifetime: 0.75,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.body_contact_conductance.is_finite()
                && (0.0..=100.0).contains(&self.body_contact_conductance)
                && self.freeze_growth_radius.is_finite()
                && (1.0..=48.0).contains(&self.freeze_growth_radius)
                && self.freeze_growth_radius >= self.freeze_radius
                && self.freeze_growth_conductance.is_finite()
                && (0.0..=100.0).contains(&self.freeze_growth_conductance)
                && self
                    .ice_bond_impulse
                    .iter()
                    .all(|v| v.is_finite() && (0.001..=1000000.0).contains(v))
                && self.conductivity.is_finite()
                && (0.0..=100.0).contains(&self.conductivity)
                && self.reference_mass_per_cell.is_finite()
                && (0.001..=1000.0).contains(&self.reference_mass_per_cell)
                && self.solid != 0
                && self.liquid == 255
                && self.freeze_temperature_k.is_finite()
                && self.freeze_temperature_k >= 1.0
                && self.flame_temperature_k.is_finite()
                && self.flame_temperature_k > self.freeze_temperature_k
                && self.flame_temperature_k <= 5000.0
                && self.conductance.is_finite()
                && (0.01..=100.0).contains(&self.conductance)
                && self.freeze_speed.is_finite()
                && (1.0..=500.0).contains(&self.freeze_speed)
                && self.freeze_radius.is_finite()
                && (1.0..=24.0).contains(&self.freeze_radius)
                && self.freeze_lifetime.is_finite()
                && (0.01..=2.0).contains(&self.freeze_lifetime),
            "invalid thermal coupling"
        );
        Ok(())
    }
}
pub fn curve() -> anyhow::Result<[f32; 4]> {
    let catalog = crate::catalog::get();
    let settings = &crate::game_data::initial().world.thermal;
    compiled_curve(&catalog, settings)
}
pub fn compiled_curve(
    catalog: &crate::catalog::Catalog,
    settings: &Settings,
) -> anyhow::Result<[f32; 4]> {
    settings.validate()?;
    let library = catalog.material_library();
    let liquid = library
        .material(
            catalog
                .material_index(settings.liquid)
                .ok_or_else(|| anyhow::anyhow!("unknown thermal liquid"))?,
        )
        .unwrap();
    let solid = library
        .material(
            catalog
                .material_index(settings.solid)
                .ok_or_else(|| anyhow::anyhow!("unknown thermal solid"))?,
        )
        .unwrap();
    anyhow::ensure!(
        liquid.substance == solid.substance
            && liquid.phase == crate::engine::material::Phase::Liquid
            && solid.phase == crate::engine::material::Phase::Solid,
        "thermal phase substance mismatch"
    );
    let curve = library
        .substance(liquid.substance)
        .unwrap()
        .thermal
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("missing thermal profile"))?
        .solid_liquid_parameters()?;
    anyhow::ensure!(
        settings.freeze_temperature_k < curve[0] && settings.flame_temperature_k > curve[0],
        "thermal tools do not straddle transition"
    );
    Ok(curve)
}
pub fn validate_checkpoint(v: &[u32]) -> anyhow::Result<()> {
    let n = crate::terrain::AREA;
    anyhow::ensure!(
        v.len() == n * 2
            && v[..n].iter().all(|&q| f32::from_bits(q).is_finite())
            && v[n..].iter().all(|&m| m & !0xff03ffff == 0
                && ((m >> 24) == 0
                    || ((64..=254).contains(&(m >> 24))
                        && crate::catalog::get().contains((m >> 24) as u8)
                        && crate::catalog::get().is_water((m >> 24) as u8)))
                && (m & 65535) <= 32768
                && (m & 131072 == 0 || m & 65535 == 0)
                && (m & 0xffffff == 0 || m & 65535 > 0 || m & 131072 != 0)),
        "invalid thermal checkpoint"
    );
    Ok(())
}
/// Visit an existing generated lake. Does not regenerate or edit any terrain.
pub fn visit_lake(sim: &mut crate::simulation::Simulation) -> anyhow::Result<[i32; 2]> {
    let left = (180..crate::terrain::WIDTH)
        .find(|&x| sim.world.terrain.hydrology.surface_line(x).is_some())
        .ok_or_else(|| anyhow::anyhow!("на этой карте нет поверхностного озера"))?;
    let bank = left - 18;
    let floor = sim.world.terrain.surface(bank);
    sim.world.bootstrap(bank, floor);
    sim.teleport(bank as f32, floor as f32 - 19.0);
    sim.camera = [(left - 80).max(0) as f32, (floor - 170).max(0) as f32];
    sim.free_camera = false;
    sim.weapon = crate::weapons::Weapon::Freezer;
    for cy in
        (sim.camera[1] as i32).div_euclid(128) - 1..=(sim.camera[1] as i32).div_euclid(128) + 3
    {
        for cx in
            (sim.camera[0] as i32).div_euclid(128) - 1..=(sim.camera[0] as i32).div_euclid(128) + 4
        {
            sim.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| sim.world.terrain.generate(cx, cy));
        }
    }
    Ok([
        left,
        sim.world.terrain.hydrology.surface_line(left).unwrap(),
    ])
}
#[derive(Clone, Copy)]
pub struct ColdJet {
    pub position: [f32; 2],
    velocity: [f32; 2],
    life: f32,
}
#[derive(Default)]
pub struct Sources {
    pub cold: Vec<ColdJet>,
    pub ice: crate::ice::IceSystem,
}
impl Sources {
    pub fn emit(&mut self, position: [f32; 2], direction: [f32; 2]) {
        let s = &crate::game_data::initial().world.thermal;
        if self.cold.len() < 128 {
            self.cold.push(ColdJet {
                position,
                velocity: direction.map(|v| v * s.freeze_speed),
                life: s.freeze_lifetime,
            });
        }
    }
    pub fn step(
        &mut self,
        world: &crate::world::World,
        water: &mut crate::water_contacts::WaterContacts,
        tick: u64,
        dt: f32,
    ) {
        for jet in &mut self.cold {
            jet.life -= dt;
            let end = [
                jet.position[0] + jet.velocity[0] * dt,
                jet.position[1] + jet.velocity[1] * dt,
            ];
            // Query authoritative water patches ahead of the stream. Never test
            // the stale CPU checkpoint of a GPU-owned chunk.
            for n in 1..=4 {
                let future = [
                    jet.position[0] + jet.velocity[0] * dt * n as f32,
                    jet.position[1] + jet.velocity[1] * dt * n as f32,
                ];
                water.sample(world, future.map(|v| v.floor() as i32), tick);
            }
            match water.sample(world, end.map(|v| v.floor() as i32), tick) {
                Some(fill) if fill >= 0.15 => {
                    jet.position = end;
                    jet.velocity = [0.0; 2];
                    jet.life = jet.life.min(0.22);
                    continue;
                }
                None => continue,
                _ => (),
            }
            if let Some(hit) = crate::raycast::trace(jet.position, end, |c| world.solid(c[0], c[1]))
            {
                jet.position = [
                    hit.point[0] + hit.normal[0] * 0.3,
                    hit.point[1] + hit.normal[1] * 0.3,
                ];
                jet.velocity = [0.0; 2];
                jet.life = jet.life.min(0.18);
            } else {
                jet.position = end;
            }
        }
        self.cold.retain(|j| j.life > 0.0);
    }
}
