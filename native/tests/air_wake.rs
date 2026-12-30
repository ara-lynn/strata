use rapier2d::prelude::*;
use strata_native::{
    effect_data::{EffectPresets, legacy},
    engine::{
        air_wake::{Kernel, LIMIT, Wind},
        refraction::Source,
    },
    physics::{BodyKind, Physics},
    simulation::{Grain, Input, Simulation},
    world::World,
};
fn source(speed: f32) -> Source {
    Source {
        center: [150.0, 100.0],
        velocity: [speed, 0.0],
        half_size: [8.0; 2],
        rotation: [1.0, 0.0],
        phase: 1.0,
    }
}
fn wind(speed: f32) -> Wind {
    let mut w = Wind::default();
    w.offer(
        legacy().data().motion_wind,
        source(speed),
        [0.0; 2],
        [400.0, 300.0],
    );
    w
}
#[test]
fn transport_is_local_directional_curled_and_material_selective() {
    let w = wind(520.0);
    let p = [145.0, 100.0];
    let f = w.sample(p);
    assert!(f.velocity[0] > 100.0 && f.coverage > 0.5);
    assert!(f.velocity[1].abs() > 1.0);
    assert_eq!(w.sample([150.0, 200.0]).coverage, 0.0);
    assert_eq!(w.sample([300.0, 100.0]).coverage, 0.0);
    assert!(w.sample([110.0, 100.0]).velocity[0] < f.velocity[0]);
    let leaf = f.delta_velocity([0.0; 2], 50.0 / 60.0);
    let stone = f.delta_velocity([0.0; 2], 1.0 / 60.0);
    assert!(leaf[0] > stone[0] * 20.0);
    assert_eq!(f.delta_velocity([0.0; 2], 0.0), [0.0; 2]);
}
#[test]
fn fixed_budget_idle_culling_validation_and_layout() {
    let mut w = wind(0.0);
    assert!(w.is_empty());
    let p = legacy().data().motion_wind;
    for i in 0..100 {
        let mut s = source(130.0 + i as f32 * 10.0);
        s.center[0] += i as f32;
        w.offer(p, s, [0.0; 2], [400.0, 300.0]);
    }
    assert_eq!(w.info[0], LIMIT as f32);
    assert!(w.kernels.iter().all(|k| k.velocity[2] <= p.max_velocity));
    assert_eq!(std::mem::size_of::<Kernel>(), 48);
    assert_eq!(std::mem::size_of::<Wind>(), 400);
    let mut empty = Wind::default();
    let mut bad = source(f32::NAN);
    empty.offer(p, bad, [0.0; 2], [400.0, 300.0]);
    bad = source(520.0);
    bad.center = [5000.0; 2];
    empty.offer(p, bad, [0.0; 2], [400.0, 300.0]);
    assert!(empty.is_empty());
    let mut disabled = p;
    disabled.velocity_scale = 0.0;
    empty.offer(disabled, source(520.0), [0.0; 2], [400.0, 300.0]);
    assert!(empty.is_empty());
}
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world = World::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.free_camera = true;
    s.camera = [0.0; 2];
    s.wind = 0.0;
    for y in 0..4 {
        for x in 0..5 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            c.background.fill(0);
            s.world.chunks.insert((x, y), c);
        }
    }
    s
}
#[test]
fn actual_flying_body_carries_leaf_and_ash_without_editing_static_flow_registry() {
    fn run(speed: f32) -> (f32, f32) {
        let mut s = scene();
        s.physics.spawn(BodyKind::Crate, 150.0, 100.0).unwrap();
        let h = s.physics.props[0].handle;
        s.physics.scene.bodies[h].set_linvel(Vector::new(speed / 16.0, 0.0), true);
        for mat in [11, 14] {
            s.grains.push(Grain {
                x: 126.0,
                y: 98.0,
                vx: 0.0,
                vy: 0.0,
                mat,
                seed: 17,
                color: 0,
                ember: 0.0,
                burning: 0.0,
            });
        }
        let rev = s.physics.flows.revision();
        let stamp = s.physics.flows.content_stamp();
        s.step(&Input::default(), [200.0, 80.0], 1.0 / 60.0);
        assert_eq!(s.physics.flows.revision(), rev);
        assert_eq!(s.physics.flows.content_stamp(), stamp);
        assert!(s.physics.flows.sources().is_empty());
        let ash = s.grains.iter().find(|g| g.mat == 11).unwrap().vx;
        let leaf = s.grains.iter().find(|g| g.mat == 14).unwrap().vx;
        (ash, leaf)
    }
    let still = run(0.0);
    let flying = run(520.0);
    assert!(flying.0 > still.0 + 10.0, "ash {flying:?} vs {still:?}");
    assert!(flying.1 > still.1 + 10.0, "leaf {flying:?} vs {still:?}");
}
#[test]
fn sources_stop_after_body_stops_and_restored_world_has_no_ephemeral_wind() {
    let mut s = scene();
    s.physics.spawn(BodyKind::Crate, 150.0, 100.0).unwrap();
    let h = s.physics.props[0].handle;
    s.physics.scene.bodies[h].set_linvel(Vector::new(520.0 / 16.0, 0.0), true);
    s.update_motion_wind();
    assert!(!s.motion_wind.is_empty());
    let restored = strata_native::save::Snapshot::capture(&s)
        .unwrap()
        .restore()
        .unwrap();
    assert!(restored.motion_wind.is_empty());
    s.physics.scene.bodies[h].set_linvel(Vector::ZERO, true);
    s.update_motion_wind();
    assert!(s.motion_wind.is_empty());
}
#[test]
fn recipe_validated_optional_independent_of_visual_strength() {
    let mut data = serde_json::to_value(legacy().data()).unwrap();
    data["motion_air"]["strength"] = 0.into();
    assert!(
        EffectPresets::parse(&data.to_string())
            .unwrap()
            .data()
            .motion_wind
            .velocity_scale
            > 0.0
    );
    data["motion_wind"]["max_velocity"] = 9999.into();
    assert!(EffectPresets::parse(&data.to_string()).is_err());
    data.as_object_mut().unwrap().remove("motion_wind");
    assert!(EffectPresets::parse(&data.to_string()).is_ok());
}
#[test]
fn canopy_springs_under_nearby_air_then_returns_without_erasing_leaves() {
    use strata_native::{fracture::Raster, vegetation::Forest};
    let mut p = Physics::new(20.0, 20.0);
    let mut raster = Raster {
        width: 40,
        height: 40,
        origin: [130, 80],
        cells: vec![14; 1600],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    raster.cells[1560..].fill(8);
    let id = p.spawn_raster(raster).unwrap();
    let mut forest = Forest::new(137);
    let air = wind(520.0);
    let response = legacy().data().motion_wind.canopy_response;
    for tick in 1..18 {
        forest.interact_with_air(&mut p, None, [0.0; 2], tick, &air, response);
    }
    let prop = p.props.iter().find(|p| p.id == id).unwrap();
    assert!(
        prop.foliage[4] > 0.2,
        "canopy must bend in the direction of the flow"
    );
    assert_eq!(
        prop.raster
            .as_ref()
            .unwrap()
            .cells
            .iter()
            .filter(|&&m| m != 0)
            .count(),
        1600
    );
    for tick in 20..300 {
        forest.interact_with_air(&mut p, None, [0.0; 2], tick, &Wind::default(), response);
    }
    assert_eq!(
        p.props.iter().find(|p| p.id == id).unwrap().foliage,
        [0.0; 8]
    );
}

#[test]
fn exposed_ash_is_lifted_locally_with_exact_mass_and_bounded_budget() {
    let mut s = scene();
    for y in 100..104 {
        for x in 70..190 {
            s.world.set(x, y, 11);
        }
    }
    let before = 480;
    let mut lifted = 0;
    for tick in 0..12 {
        s.tick = tick;
        s.motion_wind = wind(520.0);
        let old = s.grains.len();
        s.entrain_motion_wind(1.0 / 60.0);
        assert!(s.grains.len() - old <= legacy().data().motion_wind.entrain_budget as usize);
        lifted += s.grains.len() - old;
    }
    let remaining = s
        .world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m == 11).count())
        .sum::<usize>();
    assert!(lifted > 0);
    assert_eq!(remaining + lifted, before);
    assert!(s.grains.iter().all(|g| g.mat == 11));
    s.motion_wind = Wind::default();
    let n = s.grains.len();
    s.entrain_motion_wind(1.0 / 60.0);
    assert_eq!(n, s.grains.len());
}
