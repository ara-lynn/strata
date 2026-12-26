use strata_native::{
    fire::FireSource,
    physics::{BodyKind, PX, Physics},
    snow::{Flake, SNOW, Snow},
    world::World,
};
fn arena() -> (World, Physics) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 180, 2);
    }
    (w, Physics::new(20.0, 161.0))
}
fn flake(x: f32, y: f32) -> Flake {
    Flake {
        x,
        y,
        vx: 0.0,
        vy: 30.0,
        seed: 1,
        life: 12.0,
    }
}
#[test]
fn material_and_legacy_catalog_are_compatible() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut m: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    m["materials"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v["id"] != 21);
    m["editor_palette"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != 21);
    let c = Catalog::parse(&m.to_string(), OBJECTS_JSON).unwrap();
    assert_eq!(c.definition(SNOW).key, "snow");
    assert!(c.material(SNOW).loose);
    assert!(c.shader_constants().contains("array<vec4<f32>,22>"));
}
#[test]
fn snowfall_deposits_real_material_and_follows_wind() {
    let (mut w, p) = arena();
    let mut s = Snow::default();
    s.enabled = false;
    s.flakes.push(flake(120.0, 177.0));
    let mut pours = Vec::new();
    for tick in 1..=30 {
        s.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut pours);
    }
    assert!((0..180).any(|y| w.get(120, y) == Some(SNOW)));
    s.flakes.push(flake(240.0, 100.0));
    for tick in 31..=90 {
        s.step(&mut w, &p, [0.0; 2], tick, 50.0, &[], &mut pours);
    }
    assert!(s.flakes[0].x > 250.0);
}
#[test]
fn snow_sticks_to_moving_crate_and_melts_to_water() {
    let (mut w, mut p) = arena();
    let id = p.spawn(BodyKind::Crate, 150.0, 160.0).unwrap();
    let prop = p.props.iter().find(|p| p.id == id).unwrap();
    let y = p.scene.bodies[prop.handle].translation().y * PX - prop.size[1] * 0.5;
    let mut s = Snow::default();
    s.enabled = false;
    s.flakes.push(flake(150.0, y - 1.0));
    let mut pours = Vec::new();
    for tick in 1..=10 {
        s.step(&mut w, &p, [0.0; 2], tick, 0.0, &[], &mut pours);
    }
    assert_eq!(s.caps.len(), 1);
    assert_eq!(s.caps[0].id, id);
    let first = s.caps[0].point(&p).unwrap();
    let handle = p.props.iter().find(|p| p.id == id).unwrap().handle;
    let q = p.scene.bodies[handle].translation();
    p.scene.bodies[handle].set_translation(q + rapier2d::prelude::Vector::new(1.0, 0.0), true);
    let after = s.caps[0].point(&p).unwrap();
    assert!((after[0] - first[0] - PX).abs() < 0.01);
    let source = FireSource {
        position: [after[0], after[1], 4.0, 1.0],
        flow: [0.0; 4],
    };
    s.step(&mut w, &p, [0.0; 2], 12, 0.0, &[source], &mut pours);
    assert!(s.caps.is_empty());
    assert_eq!(pours.len(), 1);
    assert_eq!(pours[0][3], 256);
}
#[test]
fn canopy_snow_tracks_bones_and_falls_when_foliage_is_destroyed() {
    use strata_native::{fracture::Raster, particle_contacts::ParticleIndex};
    let (mut w, mut p) = arena();
    let mut r = Raster {
        width: 40,
        height: 80,
        origin: [160, 100],
        cells: vec![0; 3200],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    for y in 20..35 {
        for x in 3..37 {
            r.cells[y * 40 + x] = 14;
        }
    }
    for y in 0..80 {
        for x in 18..22 {
            r.cells[y * 40 + x] = 8;
        }
    }
    let id = p.make_tree(r, [180.0, 179.0], false).unwrap();
    let mut index = ParticleIndex::default();
    index.rebuild_chemical(&p);
    let (pid, local) = index.contacts(&p).snow_at(170.0, 125.0).unwrap();
    assert_eq!(pid, id);
    let mut s = Snow::default();
    s.enabled = false;
    s.stick(id, local, [170.0, 125.0]);
    let old = s.caps[0].point(&p).unwrap();
    let prop = p.props.iter_mut().find(|p| p.id == id).unwrap();
    let rig = prop.skeleton.as_mut().unwrap();
    rig.bones[0].angle = 0.1;
    rig.pose();
    let moved = s.caps[0].point(&p).unwrap();
    assert!((moved[0] - old[0]).abs() > 1.0);
    p.props
        .iter_mut()
        .find(|p| p.id == id)
        .unwrap()
        .raster
        .as_mut()
        .unwrap()
        .cells
        .iter_mut()
        .filter(|m| **m == 14)
        .for_each(|m| *m = 0);
    s.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut Vec::new());
    assert!(s.caps.is_empty());
    assert!(!s.flakes.is_empty());
}
#[test]
fn melting_is_local_conservative_and_does_not_drop_water_on_full_queue() {
    let (mut w, p) = arena();
    let mut s = Snow::default();
    s.enabled = false;
    w.set(100, 179, SNOW);
    w.set(300, 179, SNOW);
    s.prepare_heat(&[FireSource {
        position: [100.0, 179.0, 4.0, 1.0],
        flow: [0.0; 4],
    }]);
    let mut pours = vec![[0; 4]; 64];
    assert!(!s.melt_cell(&mut w, 100, 179, 6, &mut pours));
    assert_eq!(w.get(100, 179), Some(SNOW));
    pours.clear();
    for tick in (6..600).step_by(6) {
        if s.melt_cell(&mut w, 100, 179, tick, &mut pours) {
            break;
        }
    }
    assert_eq!(w.get(100, 179), Some(0));
    assert_eq!(w.get(300, 179), Some(SNOW));
    assert_eq!(pours.len(), 1);
    let _ = p;
}
#[test]
fn test_region_is_seeded_once_and_snow_state_survives_saving() {
    use strata_native::{save::Snapshot, simulation::Simulation};
    let mut sim = Simulation::new(137);
    let x = 960;
    let y = sim.world.terrain.surface(x);
    sim.world.bootstrap(x, y - 20);
    sim.camera = [800.0, y as f32 - 170.0];
    for cy in ((y - 190) / 128)..=((y + 150) / 128) {
        for cx in 6..10 {
            sim.world
                .chunks
                .entry((cx, cy))
                .or_insert_with(|| sim.world.terrain.generate(cx, cy));
        }
    }
    sim.snow.step(
        &mut sim.world,
        &sim.physics,
        sim.camera,
        1,
        0.0,
        &[],
        &mut sim.water_pours,
    );
    assert_eq!(sim.world.get(x, y - 1), Some(SNOW));
    sim.world.set(x, y - 1, 0);
    sim.snow.step(
        &mut sim.world,
        &sim.physics,
        sim.camera,
        2,
        0.0,
        &[],
        &mut sim.water_pours,
    );
    assert_eq!(sim.world.get(x, y - 1), Some(0));
    let saved = Snapshot::capture(&sim).unwrap();
    let mut loaded = saved.restore().unwrap();
    assert!(loaded.snow.valid());
    assert!(!loaded.snow.flakes.is_empty());
    loaded.snow.step(
        &mut loaded.world,
        &loaded.physics,
        sim.camera,
        3,
        0.0,
        &[],
        &mut loaded.water_pours,
    );
    assert_eq!(loaded.world.get(x, y - 1), Some(0));
    assert!(
        !loaded
            .weather
            .raining_at(&loaded.world, [960.0, y as f32 - 100.0])
    );
}

#[test]
fn flamethrower_contact_heats_and_thaws_a_snow_bank() {
    use strata_native::fire::FireSystem;
    let (mut w, mut p) = arena();
    for y in 145..180 {
        w.set(120, y, SNOW);
    }
    let mut fire = FireSystem::default();
    let mut snow = Snow::default();
    snow.enabled = false;
    let mut grains = Vec::new();
    let mut pours = Vec::new();
    for tick in 1..=90 {
        fire.jet(100.0, 160.0, 1.0, 0.0, None);
        fire.step(
            &mut w,
            &mut p,
            &mut grains,
            [0.0; 2],
            [20.0, 100.0],
            1.0 / 60.0,
        );
        snow.prepare_heat(&fire.sources);
        for y in 145..180 {
            snow.melt_cell(&mut w, 120, y, tick, &mut pours);
        }
    }
    assert!(
        !pours.is_empty(),
        "flame hitting snow must produce meltwater"
    );
    assert!((145..180).any(|y| w.get(120, y) == Some(0)));
}
