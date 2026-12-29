use strata_native::{
    catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON},
    engine::{material::SurfaceProperties, surface_motion},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
#[test]
fn catalog_surfaces_validate_and_old_data_keeps_normal_traction() {
    let mut data: serde_json::Value = serde_json::from_str(MATERIALS_JSON).unwrap();
    let c = Catalog::parse(MATERIALS_JSON, OBJECTS_JSON).unwrap();
    assert_eq!(c.material(13).friction, 0.03);
    assert_eq!(c.material_profile(13).surface.friction, 0.03);
    assert_ne!(
        c.material(13).collision_class,
        c.material(2).collision_class
    );
    for m in data["materials"].as_array_mut().unwrap() {
        m.as_object_mut().unwrap().remove("friction");
    }
    let c = Catalog::parse(&data.to_string(), OBJECTS_JSON).unwrap();
    assert_eq!(c.material(13).friction, 0.85);
    for mu in [-0.1, 2.1, f32::NAN] {
        assert!(!SurfaceProperties { friction: mu }.valid());
    }
    data["materials"][0]["friction"] = (-0.1).into();
    assert!(Catalog::parse(&data.to_string(), OBJECTS_JSON).is_err());
}
fn scene(mat: u8) -> World {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        for y in 200..216 {
            w.set(x, y, mat);
        }
    }
    w
}
fn step(p: &mut Physics, w: &World, actor: &mut Player, n: u64, free: bool) {
    p.step(
        w,
        actor,
        PhysicsStep {
            camera: [0.0, 80.0],
            direction: 0.0,
            jump: false,
            free_camera: free,
            tick: n,
            dt: 1.0 / 60.0,
        },
    );
}
#[test]
fn real_rapier_object_slides_farther_on_ice_than_stone() {
    let mut travel = Vec::new();
    for mat in [2, 13] {
        let w = scene(mat);
        let mut p = Physics::new(20.0, 20.0);
        let mut actor = Player {
            x: 20.0,
            y: 20.0,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        };
        p.spawn_custom(BodyKind::Crate, 100.0, 191.0, [16.0; 2])
            .unwrap();
        let h = p.props[0].handle;
        for n in 0..60 {
            step(&mut p, &w, &mut actor, n, true);
        }
        let start = p.scene.bodies[h].translation().x * PX;
        p.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::new(100.0 / PX, 0.0), true);
        for n in 60..120 {
            step(&mut p, &w, &mut actor, n, true);
        }
        travel.push(p.scene.bodies[h].translation().x * PX - start);
    }
    assert!(
        travel[1] > travel[0] + 35.0,
        "stone / ice travel: {travel:?}"
    );
}
#[test]
fn actor_coasts_on_ice_after_releasing_movement() {
    let mut velocity = Vec::new();
    for mat in [2, 13] {
        let w = scene(mat);
        let mut p = Physics::new(100.0, 180.5);
        let mut actor = Player {
            x: 100.0,
            y: 180.5,
            vx: 0.0,
            vy: 0.0,
            grounded: false,
        };
        for n in 0..30 {
            step(&mut p, &w, &mut actor, n, false);
        }
        p.scene.bodies[p.player].set_linvel(rapier2d::prelude::Vector::new(76.0 / PX, 0.0), true);
        step(&mut p, &w, &mut actor, 31, false);
        velocity.push(p.scene.bodies[p.player].linvel().x * PX);
    }
    assert!(
        velocity[0].abs() < 1.0 && velocity[1] > 70.0,
        "stone / ice: {velocity:?}"
    );
    assert_eq!(surface_motion::approach(10.0, 0.0, 0.0, 1200.0, 1.0), 10.0);
}
