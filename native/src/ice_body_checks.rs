//! End-to-end checks of complete floating pieces, welds and melting.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    engine::material::Phase,
    fracture::{Raster, Voxel},
    physics::PX,
    simulation::{Input, Simulation},
    weapons::Weapon,
};
const FIELD: usize = 1048576;
fn collect(g: &mut Renderer, s: &mut Simulation) -> Result<()> {
    g.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(30)),
    })?;
    g.environment.collect(&g.device, s)?;
    g.synchronize_environment(s)
}
fn steps(g: &mut Renderer, s: &mut Simulation, aim: [f32; 2], n: u64, fire: bool) -> Result<()> {
    for _ in 0..n {
        while !g.environment_ready(s)? {
            collect(g, s)?;
        }
        s.step(
            &Input {
                fire,
                ..Default::default()
            },
            aim,
            1.0 / 60.0,
        );
        g.advance_environment(s)?;
    }
    collect(g, s)
}
fn matter(g: &Renderer, s: &Simulation) -> Result<u64> {
    let data = capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.water.buffer,
        (FIELD * 7 * 4) as u64,
    )?;
    let at = |i: usize| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
    let grid = (0..FIELD)
        .map(|i| u64::from(at(i)) + u64::from(at(FIELD * 6 + i) & 65535))
        .sum::<u64>();
    let bodies = s
        .physics
        .props
        .iter()
        .filter_map(|p| p.thermal)
        .map(|t| {
            (t.mass()
                / f64::from(
                    strata_native::game_data::initial()
                        .world
                        .thermal
                        .reference_mass_per_cell,
                )
                * 4096.0)
                .round() as u64
        })
        .sum::<u64>();
    Ok(grid + bodies)
}
fn ice_ids(s: &Simulation) -> Vec<u32> {
    s.physics
        .props
        .iter()
        .filter(|p| p.thermal.is_some())
        .map(|p| p.id)
        .collect()
}
fn rect(s: &mut Simulation, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let voxels: Vec<_> = (0..h)
        .flat_map(|dy| {
            (0..w).map(move |dx| Voxel {
                x: x + dx,
                y: y + dy,
                mat: 13,
            })
        })
        .collect();
    let id = s
        .physics
        .spawn_raster(Raster::from_full_voxels(&voxels).unwrap())
        .unwrap();
    let catalog_lease = strata_native::catalog::get();
    let lib = catalog_lease.material_library();
    let m = lib
        .material(strata_native::catalog::get().material_index(13).unwrap())
        .unwrap();
    let curve = lib
        .substance(m.substance)
        .unwrap()
        .thermal
        .as_ref()
        .unwrap();
    let state = curve
        .at_temperature(
            f64::from(w * h),
            Phase::Solid,
            curve
                .boundary_temperature(Phase::Solid, Phase::Liquid)
                .unwrap(),
        )
        .unwrap();
    s.physics
        .props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .thermal = Some(state);
    id
}
pub fn run() -> Result<()> {
    let mut g = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    let [left, level] = strata_native::thermal::visit_lake(&mut s)?;
    let center = (left + 90) as f32;
    let position = [center, level as f32 - 40.0];
    s.teleport(position[0], position[1]);
    s.free_camera = true;
    s.weather.enabled = false;
    s.wind = 0.0;
    let aim = [center, level as f32 + 5.0];
    g.advance_environment(&mut s)?;
    let baseline = matter(&g, &s)?;
    s.weapon = Weapon::Freezer;
    steps(&mut g, &mut s, aim, 180, true)?;
    ensure!(
        ice_ids(&s).is_empty(),
        "piece floated before the mouse button was released"
    );
    ensure!(matter(&g, &s)? == baseline, "freezing changed total matter");
    let growth_radius = strata_native::game_data::initial()
        .world
        .thermal
        .freeze_radius;
    ensure!(
        s.world.chunks.iter().any(|(&(cx, _), c)| c
            .cells
            .iter()
            .enumerate()
            .any(|(i, &m)| m == 13
                && ((cx * 128 + (i % 128) as i32) as f32 - center).abs() > growth_radius + 2.0)),
        "ice did not grow outside the freezing core"
    );
    steps(&mut g, &mut s, aim, 90, false)?;
    let id = s
        .physics
        .props
        .iter()
        .filter(|p| p.thermal.is_some())
        .max_by_key(|p| p.raster.as_ref().unwrap().count())
        .map(|p| p.id)
        .ok_or_else(|| anyhow::anyhow!("unsupported ice never became a body"))?;
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let count = p.raster.as_ref().unwrap().count();
    ensure!(count >= 24, "ice was split into individual particles");
    ensure!(
        matter(&g, &s)? == baseline,
        "world-to-body handoff duplicated or lost matter"
    );
    let handle = p.handle;
    let old = s.physics.scene.bodies[handle].translation();
    s.physics.scene.bodies[handle]
        .set_translation(old + rapier2d::prelude::Vector::new(0.0, 10.0 / PX), true);
    steps(&mut g, &mut s, aim, 210, false)?;
    let risen = s.physics.scene.bodies[handle].translation().y * PX;
    ensure!(
        risen < (old.y * PX + 10.0) - 4.0,
        "submerged ice did not rise: {} -> {}",
        old.y * PX + 10.0,
        risen
    );
    println!(
        "ICE PIECE PASS: {} pixels in one body; held until mouse-up; rises from underwater; exact matter {}",
        count, baseline
    );
    // Two contacting ice pieces must bond under the actual freeze weapon.
    let a = rect(&mut s, left + 100, level, 8, 6);
    let b = rect(&mut s, left + 108, level, 8, 6);
    let mass = matter(&g, &s)?;
    s.teleport((left + 108) as f32, position[1]);
    s.free_camera = true;
    s.weapon = Weapon::Freezer;
    let aim = [(left + 108) as f32, level as f32 + 2.0];
    steps(&mut g, &mut s, aim, 90, true)?;
    steps(&mut g, &mut s, aim, 60, false)?;
    let bonds = s.physics.welds.specs();
    let mut connected = std::collections::BTreeSet::from([a]);
    for _ in 0..bonds.len() + 1 {
        for bond in &bonds {
            if let Some(b) = bond.b {
                if connected.contains(&bond.a) {
                    connected.insert(b);
                }
                if connected.contains(&b) {
                    connected.insert(bond.a);
                }
            }
        }
    }
    ensure!(
        connected.contains(&b),
        "freeze did not weld the contacting floating pieces"
    );
    ensure!(matter(&g, &s)? == mass, "welding changed matter");
    println!(
        "ICE WELD PASS: {} and {} belong to one constrained assembly ({} links)",
        a,
        b,
        bonds.len()
    );
    g.environment
        .water
        .flush(&g.device, &g.queue, &mut s.world)?;
    let thermal: Vec<_> = s
        .physics
        .props
        .iter()
        .filter_map(|p| p.thermal.map(|t| (p.id, t)))
        .collect();
    let snapshot = strata_native::save::Snapshot::capture(&s)?;
    let restored = snapshot.restore()?;
    ensure!(
        restored.physics.welds.specs().len() == bonds.len(),
        "welds did not survive save/load"
    );
    for (id, state) in thermal {
        ensure!(
            restored
                .physics
                .props
                .iter()
                .any(|p| p.id == id && p.thermal == Some(state)),
            "body thermal state did not round-trip"
        );
    }
    s = restored;
    s.free_camera = true;
    s.weather.enabled = false;
    g.environment.reset(&g.device, &g.queue, s.tick);
    g.advance_environment(&mut s)?;
    ensure!(
        matter(&g, &s)? == mass,
        "save/load changed material quantity"
    );
    println!("ICE SAVE PASS: bodies, thermal energy and welds round-trip");
    s.weapon = Weapon::Flamethrower;
    for _ in 0..600 {
        let target = s
            .physics
            .props
            .iter()
            .find(|p| p.id == a || p.id == b)
            .map(|p| s.physics.scene.bodies[p.handle].translation() * PX);
        let Some(target) = target else {
            break;
        };
        steps(&mut g, &mut s, [target.x, target.y], 1, true)?;
    }
    ensure!(
        !ice_ids(&s).contains(&a) && !ice_ids(&s).contains(&b),
        "floating ice did not melt under the flamethrower: {:?}",
        s.physics
            .props
            .iter()
            .filter(|p| p.id == a || p.id == b)
            .map(|p| (
                p.id,
                s.physics.scene.bodies[p.handle].translation() * PX,
                p.thermal
            ))
            .collect::<Vec<_>>()
    );
    ensure!(
        matter(&g, &s)? == mass,
        "melting a physical body changed matter"
    );
    println!(
        "ICE MELT PASS: floating welded pieces melt into exact liquid quantity; total {}",
        mass
    );
    Ok(())
}
