use strata_native::engine::{
    material::Phase,
    thermal::{PhaseBoundary, ThermalCurve, ThermalDef, ThermalPhase, ThermalUnits},
    thermal_contacts::ThermalContacts,
};
fn curve(cp: f64) -> ThermalCurve {
    ThermalDef {
        version: 1,
        units: ThermalUnits::ReferenceMassEnergyV1,
        reference_temperature_k: 0.0,
        phases: vec![
            ThermalPhase {
                phase: Phase::Solid,
                specific_heat: cp,
            },
            ThermalPhase {
                phase: Phase::Liquid,
                specific_heat: cp * 2.0,
            },
        ],
        transitions: vec![PhaseBoundary {
            temperature_k: 300.0,
            latent_heat: 100.0,
        }],
    }
    .compile()
    .unwrap()
}
#[test]
fn contact_conserves_energy_across_unequal_masses_and_latent_heat_without_overshoot() {
    let ca = curve(2.0);
    let cb = curve(3.0);
    for (ma, mb) in [(1.0, 1.0), (1.0, 1000.0), (1000.0, 1.0)] {
        let mut a = ca.at_temperature(ma, Phase::Solid, 200.0).unwrap();
        let mut b = cb.at_temperature(mb, Phase::Liquid, 420.0).unwrap();
        let total = a.enthalpy() + b.enthalpy();
        let mut saw_latent = false;
        for _ in 0..500 {
            let ta = ca.sample(a).unwrap().temperature_k;
            let tb = cb.sample(b).unwrap().temperature_k;
            assert!(ta <= tb + 1e-9);
            ca.exchange_contact(&mut a, &cb, &mut b, 1e8, 0.1).unwrap();
            let sample = ca.sample(a).unwrap();
            saw_latent |= sample.upper_fraction > 0.0;
            assert!(sample.temperature_k + 1e-9 >= ta);
            assert!(cb.sample(b).unwrap().temperature_k <= tb + 1e-9);
            assert!(((a.enthalpy() + b.enthalpy()) - total).abs() < total.abs() * 1e-12);
        }
        if mb >= ma {
            assert!(saw_latent);
        }
    }
}
#[test]
fn invalid_contact_is_atomic_and_equal_temperature_does_no_work() {
    let c = curve(2.0);
    let mut a = c.at_temperature(1.0, Phase::Solid, 100.0).unwrap();
    let mut b = c.at_temperature(1.0, Phase::Solid, 200.0).unwrap();
    let before = (a, b);
    for (k, dt) in [
        (f64::NAN, 1.0),
        (-1.0, 1.0),
        (1.0, f64::INFINITY),
        (1.0, -1.0),
    ] {
        assert!(c.exchange_contact(&mut a, &c, &mut b, k, dt).is_err());
        assert_eq!((a, b), before);
    }
    b = a;
    assert_eq!(
        c.exchange_contact(&mut a, &c, &mut b, 5.0, 1.0).unwrap(),
        0.0
    );
}
#[test]
fn mechanical_graph_deduplicates_welds_and_manifolds_and_ignores_separation_and_sensors() {
    use rapier2d::prelude::*;
    let mut scene = PhysicsWorld::new();
    scene.gravity = Vector::ZERO;
    let (a, _) = scene.insert(
        RigidBodyBuilder::dynamic(),
        ColliderBuilder::cuboid(1.0, 1.0),
    );
    let (b, _) = scene.insert(
        RigidBodyBuilder::dynamic().translation(Vector::new(1.9, 0.0)),
        ColliderBuilder::cuboid(1.0, 1.0),
    );
    let (sensor, _) = scene.insert(
        RigidBodyBuilder::dynamic(),
        ColliderBuilder::cuboid(1.0, 1.0).sensor(true),
    );
    scene.step();
    let mut graph = ThermalContacts::default();
    assert_eq!(
        graph.rebuild(&scene, [(1, a, 0), (2, b, 1), (3, sensor, 2)], []),
        [(0, 1)]
    );
    assert_eq!(
        graph.rebuild(
            &scene,
            [(1, a, 0), (2, b, 1), (3, sensor, 2)],
            [(1, 2), (2, 1)]
        ),
        [(0, 1)]
    );
    scene.bodies[b].set_translation(Vector::new(30.0, 0.0), true);
    scene.step();
    assert!(graph.rebuild(&scene, [(1, a, 0), (2, b, 1)], []).is_empty());
    assert_eq!(
        graph.rebuild(&scene, [(1, a, 0), (2, b, 1)], [(1, 2)]),
        [(0, 1)]
    );
    scene.bodies[b].set_enabled(false);
    assert!(
        graph
            .rebuild(&scene, [(1, a, 0), (2, b, 1)], [(1, 2)])
            .is_empty()
    );
    assert!(graph.rebuild(&scene, [], []).is_empty());
}
#[test]
fn game_ice_bodies_exchange_through_saved_bonds_without_mechanical_wakeup() {
    use strata_native::{
        fracture::{Raster, Voxel},
        physics::PX,
        simulation::Simulation,
    };
    let mut sim = Simulation::new(137);
    sim.camera = [0.0, 0.0];
    let c = strata_native::catalog::get();
    let lib = c.material_library();
    let def = lib.material(c.material_index(13).unwrap()).unwrap();
    let curve = lib
        .substance(def.substance)
        .unwrap()
        .thermal
        .as_ref()
        .unwrap();
    let mut ids = Vec::new();
    for (x, temp) in [(80, 223.15), (88, 273.15)] {
        let voxels: Vec<_> = (0..6)
            .flat_map(|y| {
                (0..8).map(move |dx| Voxel {
                    x: x + dx,
                    y: 100 + y,
                    mat: 13,
                })
            })
            .collect();
        let id = sim
            .physics
            .spawn_raster(Raster::from_full_voxels(&voxels).unwrap())
            .unwrap();
        let p = sim.physics.props.iter_mut().find(|p| p.id == id).unwrap();
        p.thermal = Some(curve.at_temperature(48.0, Phase::Solid, temp).unwrap());
        sim.physics.scene.bodies[p.handle].sleep();
        ids.push((id, p.handle));
    }
    sim.physics.welds.connect(
        &mut sim.physics.scene,
        ids[0].0,
        ids[0].1,
        Some(ids[1]),
        None,
        [100.0; 2],
    );
    // Creating a mechanical joint may wake its endpoints. Put the assembly at rest.
    for &(_, h) in &ids {
        sim.physics.scene.bodies[h].sleep();
    }
    let before: Vec<_> = sim.physics.props.iter().filter_map(|p| p.thermal).collect();
    let poses: Vec<_> = ids
        .iter()
        .map(|&(_, h)| sim.physics.scene.bodies[h].translation() * PX)
        .collect();
    let mut ice = std::mem::take(&mut sim.thermal.ice);
    ice.step(&mut sim, 1.0 / 60.0);
    let after: Vec<_> = sim.physics.props.iter().filter_map(|p| p.thermal).collect();
    assert!(after[0].enthalpy() > before[0].enthalpy());
    assert!(after[1].enthalpy() < before[1].enthalpy());
    assert!(
        (after.iter().map(|s| s.enthalpy()).sum::<f64>()
            - before.iter().map(|s| s.enthalpy()).sum::<f64>())
        .abs()
            < 1e-9
    );
    for (i, &(_, h)) in ids.iter().enumerate() {
        assert!(sim.physics.scene.bodies[h].is_sleeping());
        assert_eq!(sim.physics.scene.bodies[h].translation() * PX, poses[i]);
    }
    let states: Vec<_> = sim.physics.props.iter().map(|p| p.thermal).collect();
    sim.camera = [5000.0, 5000.0];
    ice.step(&mut sim, 1.0);
    assert_eq!(
        states,
        sim.physics
            .props
            .iter()
            .map(|p| p.thermal)
            .collect::<Vec<_>>()
    );
    sim.camera = [0.0, 0.0];
    // A re-cooled body must leave a pending melt/ownership request immediately.
    let target = sim
        .physics
        .props
        .iter_mut()
        .find(|p| p.id == ids[0].0)
        .unwrap();
    target.thermal = Some(curve.at_temperature(48.0, Phase::Liquid, 300.0).unwrap());
    ice.step(&mut sim, 0.0);
    assert!(ice.snapshot_keys(&sim).is_some());
    sim.physics
        .props
        .iter_mut()
        .find(|p| p.id == ids[0].0)
        .unwrap()
        .thermal = Some(curve.at_temperature(48.0, Phase::Solid, 223.15).unwrap());
    ice.step(&mut sim, 0.0);
    assert!(ice.snapshot_keys(&sim).is_none());
}
