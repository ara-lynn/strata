use strata_native::{
    outcrops::{RockForm, RockPlane, rock_raster},
    particle_contacts::ParticleIndex,
    physics::{BodyKind, Physics},
    weather::{Drop, Weather},
    world::World,
};
fn world() -> World {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 200, 2);
    }
    w
}
fn drop_at(x: f32, y: f32, vx: f32, vy: f32) -> Drop {
    serde_json::from_value(serde_json::json!({"x":x,"y":y,"vx":vx,"vy":vy,"life":3.0})).unwrap()
}
fn rain(p: &Physics, wind: f32) -> Vec<[i32; 4]> {
    let world = world();
    let mut index = ParticleIndex::default();
    index.rebuild(p);
    let contacts = index.contacts(p);
    let mut weather = Weather {
        surface: Default::default(),
        enabled: false,
        wet_cells: Default::default(),
        drops: vec![drop_at(180.5, 20.0, wind * 1.3, 220.0)],
    };
    let mut pours = Vec::new();
    for tick in 0..60 {
        weather.step_with_objects(
            &world,
            |x, y| contacts.rain_solid(x, y),
            [0.0; 2],
            tick,
            wind,
            &mut pours,
        );
    }
    assert!(weather.drops.is_empty());
    assert_eq!(pours.len(), 1);
    assert_eq!(pours[0][3], 256);
    assert!(!contacts.rain_solid(pours[0][0] as f32 + 0.5, pours[0][1] as f32 + 0.5));
    pours
}
#[test]
fn rain_hits_crates_rocks_and_thin_rotated_beams_and_stays_outside_their_masks() {
    for kind in [BodyKind::Crate, BodyKind::Rock, BodyKind::Beam] {
        let mut p = Physics::new(20.0, 20.0);
        let id = p
            .spawn_custom(
                kind,
                180.0,
                110.0,
                if kind == BodyKind::Beam {
                    [180.0, 4.0]
                } else {
                    [48.0, 48.0]
                },
            )
            .unwrap();
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        p.scene.bodies[h].set_rotation(rapier2d::prelude::Rotation::new(0.35), false);
        let pours = rain(&p, 15.0);
        assert!(pours[0][1] < 140, "rain passed through {kind:?}");
    }
}
#[test]
fn rain_ignores_other_planes_and_disabled_physics_but_hits_actor_plane_rocks() {
    for plane in [
        RockPlane::Background,
        RockPlane::Actor,
        RockPlane::Foreground,
    ] {
        let mut p = Physics::new(20.0, 20.0);
        p.make_outcrop(
            rock_raster([180, 130], 100, 80, 137, RockForm::Boulder),
            plane,
            true,
        )
        .unwrap();
        let pours = rain(&p, 0.0);
        assert_eq!(pours[0][1] < 150, plane == RockPlane::Actor);
    }
    let mut p = Physics::new(20.0, 20.0);
    let id = p
        .spawn_custom(BodyKind::Crate, 180.0, 110.0, [48.0, 48.0])
        .unwrap();
    p.configure_behavior(id, false, true);
    assert!(rain(&p, 0.0)[0][1] >= 198);
    p.configure_behavior(id, true, true);
    assert!(rain(&p, 0.0)[0][1] < 110);
}
#[test]
fn rain_mesh_append_reuses_destination_and_matches_legacy_output() {
    let w = Weather {
        surface: Default::default(),
        enabled: false,
        wet_cells: Default::default(),
        drops: vec![
            drop_at(120.0, 70.0, 35.0, 220.0),
            drop_at(-1000.0, 70.0, 35.0, 220.0),
        ],
    };
    let legacy = w.pixels([0.0; 2]);
    let mut appended = vec![[99.0; 4]];
    w.write_pixels([0.0; 2], &mut appended);
    assert_eq!(&appended[1..], legacy);
    assert_eq!(legacy.len(), 3);
}
#[test]
fn rain_stops_at_a_thin_water_surface_and_injects_volume_there() {
    let mut w = world();
    for x in 40..180 {
        w.set(x, 61, 2);
        let (k, i) = World::location(x, 60);
        w.chunks.get_mut(&k).unwrap().water[i] = 1.0;
    }
    let mut weather = Weather {
        enabled: false,
        drops: vec![drop_at(80.5, 58.5, 0.0, 220.0)],
        ..Default::default()
    };
    let mut pours = vec![];
    weather.step(&w, [0.0; 2], 1, 0.0, &mut pours);
    assert!(weather.drops.is_empty());
    assert_eq!(weather.surface.impacts, 1);
    assert_eq!(pours, vec![[80, 60, 0, 256]]);
    assert!(!weather.surface.splashes.is_empty());
}
#[test]
fn gpu_rain_waits_for_authoritative_forecast_instead_of_using_stale_cpu_water() {
    let mut w = world();
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
        c.water.fill(1.0);
    }
    let mut weather = Weather {
        enabled: false,
        drops: vec![drop_at(80.5, 58.5, 0.0, 220.0)],
        ..Default::default()
    };
    let mut pours = vec![];
    weather.step(&w, [0.0; 2], 1, 0.0, &mut pours);
    assert_eq!(weather.drops[0].y, 58.5);
    assert!(pours.is_empty());
    let id = weather.surface.probes[0][2] as u32;
    weather.surface.feedback(id, true, [80.5, 60.0], 1);
    weather.step(&w, [0.0; 2], 3, 0.0, &mut pours);
    assert!(weather.drops.is_empty());
    assert_eq!(pours, vec![[80, 60, 0, 256]]);
}
