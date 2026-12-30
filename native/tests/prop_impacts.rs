use rapier2d::prelude::*;
use strata_native::{
    kikimora::{Kikimoras, Kind},
    physics::{BodyKind, PX, Physics, PhysicsStep},
    simulation::Player,
    world::World,
};
const DT: f32 = 1.0 / 60.0;
fn arena(speed: f32, y: f32, kind: BodyKind) -> (World, Physics, Player, Kikimoras, u32) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.background.fill(0);
            c.anchors.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        w.set(x, 180, 2);
    }
    let player = Player {
        x: 50.0,
        y: 161.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    let mut p = Physics::new(50.0, 161.0);
    let id = p.spawn(kind, 140.0, y).unwrap();
    let b = &mut p.scene.bodies[p.props[0].handle];
    b.set_gravity_scale(0.0, true);
    b.set_linvel(Vector::new(speed / PX, 0.0), true);
    let mut k = Kikimoras::default();
    k.spawn_kind(Kind::Kikimora, [200.0, 159.0]);
    (w, p, player, k, id)
}
fn tick(w: &World, p: &mut Physics, player: &mut Player, k: &mut Kikimoras, n: u64) {
    k.before_physics(w, p, None, [0.0; 2], n, DT);
    p.step(
        w,
        player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: false,
            tick: n,
            dt: DT,
        },
    );
    k.after_physics(w, p, None, [0.0; 2], n);
}
#[test]
fn fast_crate_rock_and_wood_damage_and_knock_the_enemy_in_the_impact_direction() {
    for kind in [
        BodyKind::Crate,
        BodyKind::Rock,
        BodyKind::WoodFragment,
        BodyKind::Beam,
    ] {
        let (w, mut p, mut player, mut k, _) = arena(360.0, 169.0, kind);
        let health = k.entities[0].health;
        let mut hit = false;
        for n in 1..=35 {
            tick(&w, &mut p, &mut player, &mut k, n);
            let e = &k.entities[0];
            if e.health < health {
                assert!(
                    e.knockback[0] > 0.0 || e.velocity[0] > 0.0,
                    "{kind:?}: no push"
                );
                assert!(e.hurt > 0.0);
                hit = true;
                break;
            }
        }
        assert!(hit, "{kind:?} missed");
    }
}
#[test]
fn slow_or_noncontacting_objects_do_not_damage_nearby_enemies() {
    for (speed, y) in [(0.0, 169.0), (30.0, 169.0), (360.0, 100.0)] {
        let (w, mut p, mut player, mut k, _) = arena(speed, y, BodyKind::Crate);
        let health = k.entities[0].health;
        for n in 1..=30 {
            tick(&w, &mut p, &mut player, &mut k, n);
        }
        assert_eq!(k.entities[0].health, health, "{speed}/{y}");
    }
}
#[test]
fn impact_energy_grows_with_mass_and_speed_and_ignores_separation() {
    use strata_native::engine::impact::energy;
    assert_eq!(energy(18.0, 55.0, -20.0, 5.0), 0.0);
    assert_eq!(energy(18.0, 55.0, 4.0, 5.0), 0.0);
    assert!(energy(40.0, 55.0, 20.0, 5.0) > energy(18.0, 55.0, 20.0, 5.0));
    assert!(energy(18.0, 55.0, 25.0, 5.0) > energy(18.0, 55.0, 20.0, 5.0));
}
#[test]
fn one_contact_pair_cannot_deal_damage_every_frame() {
    let (w, mut p, mut player, mut k, id) = arena(110.0, 169.0, BodyKind::Crate);
    let start = k.entities[0].health;
    let mut first = 0;
    for n in 1..=80 {
        tick(&w, &mut p, &mut player, &mut k, n);
        if k.entities[0].health < start {
            first = n;
            break;
        }
    }
    assert!(first > 0);
    let health = k.entities[0].health;
    assert!(health > 0.0);
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    for n in first + 1..=first + 10 {
        let e = &k.entities[0];
        let centre = Vector::new((e.position[0] - 12.5) / PX, (e.position[1] + 10.5) / PX);
        p.scene.bodies[h].set_translation(centre, true);
        p.scene.bodies[h].set_linvel(Vector::new(110.0 / PX, 0.0), true);
        tick(&w, &mut p, &mut player, &mut k, n);
        assert_eq!(k.entities[0].health, health);
    }
}
#[test]
fn impact_recipe_is_validated_and_older_catalogs_use_legacy_defaults() {
    use strata_native::catalog::{Catalog, MATERIALS_JSON, OBJECTS_JSON};
    let mut v: serde_json::Value = serde_json::from_str(OBJECTS_JSON).unwrap();
    v.as_object_mut().unwrap().remove("object_impact");
    assert_eq!(
        Catalog::parse(MATERIALS_JSON, &v.to_string())
            .unwrap()
            .object_impact,
        Default::default()
    );
    v["object_impact"] = serde_json::json!({"min_speed":80});
    assert!(Catalog::parse(MATERIALS_JSON, &v.to_string()).is_err());
    v["object_impact"] =
        serde_json::to_value(strata_native::prop_impacts::Settings::default()).unwrap();
    v["object_impact"]["push_scale"] = (-1).into();
    assert!(Catalog::parse(MATERIALS_JSON, &v.to_string()).is_err());
}
#[test]
fn a_fast_fallen_trunk_can_hit_from_the_side_without_making_slow_logs_barriers() {
    use strata_native::fracture::{Raster, Voxel};
    let (w, mut p, mut player, mut k, old) = arena(0.0, 169.0, BodyKind::Crate);
    p.delete_prop(old);
    let voxels: Vec<_> = (161..177)
        .flat_map(|y| (130..150).map(move |x| Voxel { x, y, mat: 8 }))
        .collect();
    let id = p
        .make_tree(
            Raster::from_full_voxels(&voxels).unwrap(),
            [140.0, 177.0],
            false,
        )
        .unwrap();
    p.uproot(id);
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].set_gravity_scale(0.0, true);
    p.scene.bodies[h].set_linvel(Vector::new(360.0 / PX, 0.0), true);
    let health = k.entities[0].health;
    let mut hit = false;
    for n in 1..=40 {
        tick(&w, &mut p, &mut player, &mut k, n);
        if k.entities[0].health < health {
            assert!(k.entities[0].knockback[0] > 0.0 || k.entities[0].velocity[0] > 0.0);
            hit = true;
            break;
        }
    }
    assert!(hit);
}
