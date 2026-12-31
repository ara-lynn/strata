//! Fixed-tick water/gas service. Does not import the renderer or presentation code.
use crate::{
    gas::{Feedback, GpuGas, HeatFeedback},
    water::GpuWater,
};
use anyhow::Result;
use std::collections::BTreeMap;
use strata_native::{physics::BodyInstance, simulation::Simulation, terrain::CHUNK};
pub struct GpuEnvironment {
    pub grains: Option<crate::gpu_grains_gpu::GpuGrains>,
    atlas: wgpu::Texture,
    gpu_grains_requested: bool,
    ice_snapshot: Option<Vec<strata_native::world::Key>>,
    ice_request: Option<Vec<strata_native::world::Key>>,
    ice_commit: Option<Vec<strata_native::world::Key>>,
    thermal_sources: Vec<[f32; 8]>,
    pub flows: strata_native::engine::gpu_flows::GpuFlows,
    pub fields: strata_native::engine::gpu_fields::GpuFields,
    pub water: GpuWater,
    pub gas: GpuGas,
    pub warning: Option<String>,
    reset_contacts: bool,
    pending_heat: BTreeMap<u64, Vec<HeatFeedback>>,
    pending_hydro: BTreeMap<u64, Vec<strata_native::physics::FluidSample>>,
}
impl GpuEnvironment {
    pub fn new(
        device: &wgpu::Device,
        atlas: &wgpu::Texture,
        bodies: &wgpu::Buffer,
        pixels: &wgpu::Buffer,
    ) -> Self {
        let flows = strata_native::engine::gpu_flows::GpuFlows::new(device);
        let fields = strata_native::engine::gpu_fields::GpuFields::new(device);
        let water = GpuWater::new(
            device,
            atlas,
            bodies,
            pixels,
            &flows.texture,
            &fields.texture,
        );
        let gas = GpuGas::new(device, atlas, &water, &flows.texture, &fields.texture);
        Self {
            gpu_grains_requested: std::env::args().any(|a| a == "--gpu-grains"),
            grains: None,
            atlas: atlas.clone(),
            ice_snapshot: None,
            ice_request: None,
            ice_commit: None,
            thermal_sources: Vec::new(),
            flows,
            fields,
            water,
            gas,
            warning: None,
            reset_contacts: true,
            pending_heat: Default::default(),
            pending_hydro: Default::default(),
        }
    }
    pub fn reset(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, tick: u64) {
        self.grains = None;
        self.ice_snapshot = None;
        self.ice_request = None;
        self.ice_commit = None;
        self.reset_contacts = true;
        self.warning = None;
        self.pending_heat.clear();
        self.pending_hydro.clear();
        self.water.reset(device, queue, tick);
        self.gas.reset(device, queue, tick);
        self.flows.reset();
        self.fields.reset();
    }
    /// Explicit fixed-tick environment update, independent of presentation.
    pub fn collect(&mut self, device: &wgpu::Device, sim: &mut Simulation) -> Result<()> {
        if std::mem::take(&mut self.reset_contacts) {
            sim.water_contacts = Default::default();
        }
        if let Err(error) = self.water.collect(device, &mut sim.world) {
            if error
                .downcast_ref::<crate::water::CheckpointReadError>()
                .is_none()
            {
                return Err(error);
            }
            self.warning = Some(error.to_string());
        }
        self.water.retry_failed();
        // Regular frame synchronization may run after CPU but before this tick's
        // GPU dispatch. Never mutate terrain here based on callback timing.
        if sim.gpu_grains.checkpoint {
            self.collect_grains(device, sim);
        }
        if self.ice_snapshot.is_some() && self.water.checkpoint_ready() {
            let keys = self.ice_snapshot.take().unwrap();
            let mut ice = std::mem::take(&mut sim.thermal.ice);
            ice.detach(sim);
            sim.thermal.ice = ice;
            self.ice_commit = Some(keys);
        }
        for sample in self.gas.collect()? {
            self.pending_heat
                .entry(sample.tick)
                .or_default()
                .push(sample);
        }
        for sample in self.water.collect_feedback()? {
            self.pending_hydro
                .entry(sample.tick)
                .or_default()
                .push(sample);
        }
        let target = sim.tick.saturating_add(1);
        let delay = strata_native::simulation::ENVIRONMENT_FEEDBACK_DELAY;
        while self
            .pending_heat
            .first_key_value()
            .is_some_and(|(tick, _)| tick.saturating_add(delay) <= target)
        {
            for sample in self.pending_heat.pop_first().unwrap().1 {
                match sample.payload {
                    Feedback::WaterPatch { origin, words } => {
                        sim.water_contacts.accept(origin, sample.tick, words)
                    }
                    Feedback::Spark(id, hit) => sim.spark_water.accept(id, hit),
                    Feedback::Enemy {
                        id,
                        position,
                        heat,
                        water,
                        velocity,
                    } => {
                        sim.enemies.feedback_current(
                            id,
                            position,
                            heat,
                            water,
                            velocity,
                            sample.tick,
                        );
                    }
                    Feedback::Insect {
                        id,
                        position,
                        heat,
                        water,
                    } => sim.insects.feedback(id, position, heat, water, sample.tick),
                    Feedback::RainSweep(request, hit, point, stop) => sim
                        .weather
                        .surface
                        .feedback_sweep(request, hit, point, stop, sample.tick),
                    Feedback::Rain(id, hit, point) => {
                        sim.weather.surface.feedback(id, hit, point, sample.tick)
                    }
                    Feedback::Bubble(id, water, surface, flow) => {
                        sim.bubbles.feedback_flow(id, water, surface, flow)
                    }
                    Feedback::Chemical(chemical) => sim.reactive_liquids.accept(chemical),
                    Feedback::Leaf(leaf, water) => {
                        sim.leaf_water.accept(strata_native::leaf_water::Sample {
                            position: leaf.position,
                            water,
                            surface: leaf.surface,
                            flow: leaf.flow,
                            tick: sample.tick,
                        })
                    }
                    Feedback::PlayerWater(water) => sim.physics.accept_player_current(water),
                    Feedback::Fire {
                        id,
                        heat,
                        water,
                        smoke,
                    } => sim.fire.feedback(id, heat, water, smoke),
                }
            }
        }
        while self
            .pending_hydro
            .first_key_value()
            .is_some_and(|(tick, _)| tick.saturating_add(delay) <= target)
        {
            for sample in self.pending_hydro.pop_first().unwrap().1 {
                sim.physics.accept_fluid(sample);
            }
        }
        Ok(())
    }
    pub fn begin_checkpoint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sim: &mut Simulation,
    ) {
        if let Some(grains) = &mut self.grains {
            grains.begin_checkpoint(device, sim);
        }
        self.water.begin_checkpoint(device, queue);
    }
    pub fn checkpoint_ready(&self, sim: &Simulation) -> bool {
        self.water.checkpoint_ready()
            && self.grains.as_ref().is_none_or(|g| g.checkpoint_ready(sim))
            && sim.gpu_grains.leases.is_empty()
    }
    pub fn ready(&mut self, device: &wgpu::Device, sim: &mut Simulation) -> Result<bool> {
        self.collect(device, sim)?;
        self.collect_grains(device, sim);
        let target = sim.tick.saturating_add(1);
        Ok(self.grains.as_ref().is_none_or(|g| g.ready(target))
            && self.ice_snapshot.is_none()
            && !self.water.feedback_due(target)
            && !self.gas.feedback_due(target))
    }
    fn collect_grains(&mut self, device: &wgpu::Device, sim: &mut Simulation) {
        if let Some(grains) = &mut self.grains
            && let Err(error) = grains.collect(device, sim)
        {
            self.warning = Some(format!("Повторяем чтение GPU-частиц: {error}"));
        }
    }
    pub fn synchronize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sim: &mut Simulation,
        bodies: &[BodyInstance],
    ) {
        if self.ice_snapshot.is_some() {
            return;
        }
        if let Some(keys) = self.ice_commit.take() {
            self.water.commit_resident(queue, &mut sim.world, &keys);
        }
        sim.reactive_liquids
            .prepare(&mut sim.world, sim.camera, sim.tick);
        let cx = (sim.camera[0] as i32).div_euclid(CHUNK);
        let cy = (sim.camera[1] as i32).div_euclid(CHUNK);
        for y in cy - 1..=cy + 3 {
            for x in cx - 1..=cx + 4 {
                self.water.sync_slot(device, queue, &mut sim.world, (x, y));
            }
        }
        self.water.acknowledge_thermal(queue, &sim.world);
        let response = &strata_native::game_data::initial().world.gas_flow;
        let catalog_lease = strata_native::catalog::get();
        let water_profile = catalog_lease.material_profile(255);
        let water_drag = water_profile.flow_response.linear_drag;
        // Cover the complete water rectangle and visible scene with the shared atlas.
        let origin = sim.camera.map(|v| (v as i32 - 16).div_euclid(64) * 64);
        if response.smoke.linear_drag > 0.0 || response.flame.linear_drag > 0.0 || water_drag > 0.0
        {
            self.flows.prepare(queue, &sim.physics.flows, origin);
        } else {
            self.flows.reset();
        }
        let field_response = &strata_native::game_data::initial().world.gas_fields;
        let affects_window = |r| {
            sim.physics.fields.intersects_circle(
                [origin[0] as f32 + 256.0, origin[1] as f32 + 256.0],
                363.0,
                r,
                None,
            )
        };
        let water_fields = affects_window(water_profile.field_response);
        let gas_fields = [field_response.smoke, field_response.flame]
            .into_iter()
            .any(affects_window);
        if water_fields || gas_fields {
            self.fields.prepare(queue, &sim.physics.fields, origin);
        } else {
            self.fields.reset();
        }
        self.thermal_sources.clear();
        let thermal = &strata_native::game_data::initial().world.thermal;
        for jet in sim.thermal.cold.iter().take(64) {
            self.thermal_sources.push([
                jet.position[0],
                jet.position[1],
                thermal.freeze_radius,
                thermal.freeze_temperature_k,
                thermal.conductance,
                thermal.freeze_growth_radius,
                thermal.freeze_growth_conductance,
                0.0,
            ]);
        }
        for s in sim
            .fire
            .sources
            .iter()
            .filter(|s| s.position[3] > 0.1)
            .take(128 - self.thermal_sources.len())
        {
            self.thermal_sources.push([
                s.position[0],
                s.position[1],
                (s.position[2] + 4.0).clamp(4.0, 24.0),
                thermal.flame_temperature_k,
                thermal.conductance * s.position[3].clamp(0.1, 1.0),
                0.0,
                0.0,
                0.0,
            ]);
        }
        self.water.set_thermal_sources(&self.thermal_sources);
        self.water.prepare(
            queue,
            sim.camera,
            sim.tick,
            &mut sim.water_pours,
            bodies,
            crate::water::WaterForcing {
                player: (!sim.free_camera).then_some([
                    sim.player.x,
                    sim.player.y + 9.5,
                    sim.player.vx,
                    sim.player.vy,
                ]),
                flow_origin: origin,
                flow_drag: if self.flows.active { water_drag } else { 0.0 },
                radial: (water_fields && self.fields.active)
                    .then_some(water_profile.field_response.magnetic),
            },
        );
        sim.water_contacts
            .set_gpu_possible(self.water.possible_contact_water());
        let mut air = sim.motion_wind;
        air.info[1] = response.smoke.linear_drag;
        air.info[2] = response.flame.linear_drag;
        self.gas.prepare(
            queue,
            sim.camera,
            sim.tick,
            &sim.fire.sources,
            [
                &sim.fire.probes,
                &sim.leaf_water.probes,
                &sim.reactive_liquids.probes,
                &sim.bubbles.probes,
                &sim.weather.surface.probes,
                &sim.insects.probes,
                &sim.enemies.probes,
                &sim.spark_water.probes,
                &sim.water_contacts.probes,
            ],
            crate::gas::GasForcing {
                air,
                wind: if self.flows.active {
                    [
                        sim.wind,
                        0.0,
                        response.smoke.linear_drag,
                        response.flame.linear_drag,
                    ]
                } else {
                    [sim.wind, 0.0, 0.0, 0.0]
                },
                origin,
                radial: (gas_fields && self.fields.active)
                    .then_some([field_response.smoke.magnetic, field_response.flame.magnetic]),
            },
        );
        let want_gpu = sim.gpu_grains.enabled || self.gpu_grains_requested;
        if want_gpu && !sim.gpu_grains.checkpoint {
            if self.grains.is_none() {
                match crate::gpu_grains_gpu::GpuGrains::new(
                    device,
                    queue,
                    &self.atlas,
                    &self.water,
                    sim.tick,
                ) {
                    Ok(g) => self.grains = Some(g),
                    Err(e) => self.warning = Some(e.to_string()),
                }
            }
            sim.gpu_grains.enabled = self.grains.is_some();
        }
        if let Some(grains) = &mut self.grains
            && let Err(error) = grains.prepare(sim, bodies)
        {
            self.warning = Some(error.to_string());
            grains.begin_checkpoint(device, sim);
        }
        if sim.thermal.ice.holding() {
            self.ice_request = None;
        }
        if self.ice_request.is_none() {
            let mut ice = std::mem::take(&mut sim.thermal.ice);
            self.ice_request = ice.snapshot_keys(sim);
            sim.thermal.ice = ice;
        }
    }
    pub fn advance(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.ice_snapshot.is_some() {
            return;
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        self.flows.encode(&mut encoder);
        self.fields.encode(&mut encoder);
        self.water.encode(&mut encoder);
        self.gas.encode(&mut encoder);
        if let Some(grains) = &mut self.grains {
            grains.encode(&mut encoder);
        }
        queue.submit([encoder.finish()]);
        self.water.request_feedback(device, queue);
        self.gas.request_feedback(device, queue);
        if let Some(grains) = &mut self.grains {
            grains.request(device);
        }
        if let Some(keys) = self.ice_request.take() {
            self.water.snapshot_resident(device, queue, &keys);
            self.ice_snapshot = Some(keys);
        }
    }
}
