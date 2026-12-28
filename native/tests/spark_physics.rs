use strata_native::{
    particle_contacts::ParticleIndex,
    physics::{BodyKind, PX, Physics},
    spark_physics,
    weapons::{Spark, Weapon, blast_impulse},
    world::World,
};
fn world() -> World {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..4 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            w.chunks.insert((x, y), c);
        }
    }
    w
}
fn spark(x: f32, y: f32, vx: f32, vy: f32) -> Spark {
    Spark {
        water_id: 0,
        x,
        y,
        vx,
        vy,
        life: 1.0,
        kind: 49,
    }
}
#[test]
fn fast_sparks_cannot_tunnel_through_a_single_pixel_wall_or_corner() {
    let mut w = world();
    for y in 0..250 {
        w.set(100, y, 2);
    }
    let p = Physics::new(0.0, 0.0);
    let index = ParticleIndex::default();
    let q = index.contacts(&p);
    let mut s = spark(95.5, 100.5, 1200.0, 0.0);
    spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
    assert!(s.vx < 0.0 && s.x < 100.0);
    assert!(s.vx.abs() < 1200.0);
    assert!(!w.solid(s.x.floor() as i32, s.y.floor() as i32));
    w.set(51, 50, 2);
    let mut s = spark(50.5, 50.5, 600.0, 580.0);
    spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
    assert!(s.vx < 0.0, "missed diagonal side contact");
}
#[test]
fn floor_impacts_lose_energy_and_soft_soil_absorbs_more_than_rock() {
    let p = Physics::new(0.0, 0.0);
    let index = ParticleIndex::default();
    let q = index.contacts(&p);
    let mut result = Vec::new();
    for mat in [5, 2] {
        let mut w = world();
        for x in 0..200 {
            w.set(x, 100, mat);
        }
        let mut s = spark(50.5, 97.0, 80.0, 300.0);
        spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
        assert!(s.vy < 0.0 && s.y < 100.0);
        assert!(s.vx.hypot(s.vy) < 80.0f32.hypot(320.0));
        result.push(s.vy.abs());
    }
    assert!(result[1] > result[0] * 1.5);
}
#[test]
fn sparks_hit_rotated_rigid_objects_and_inherit_a_moving_surface_velocity() {
    let w = world();
    for speed in [0.0, -100.0] {
        let mut p = Physics::new(0.0, 0.0);
        let id = p
            .spawn_custom(BodyKind::Beam, 100.0, 105.0, [70.0, 8.0])
            .unwrap();
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        p.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::new(0.0, speed / PX), false);
        let mut index = ParticleIndex::default();
        index.rebuild(&p);
        let q = index.contacts(&p);
        let mut s = spark(100.5, 98.0, 0.0, 300.0);
        spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
        assert!(s.vy < speed && s.y < 101.0);
        assert!(!strata_native::particle_contacts::SolidQuery::point_solid(
            &q, s.x, s.y
        ));
        p.scene.bodies[h].set_rotation(rapier2d::prelude::Rotation::new(0.35), false);
        index.rebuild(&p);
        let q = index.contacts(&p);
        let mut s = spark(100.5, 95.0, 0.0, 600.0);
        spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
        assert!(s.vy < 0.0);
    }
}
#[test]
fn gravity_drag_and_resting_contacts_are_bounded_and_zero_dt_is_exact() {
    let mut w = world();
    for x in 0..200 {
        w.set(x, 150, 2);
    }
    let p = Physics::new(0.0, 0.0);
    let index = ParticleIndex::default();
    let q = index.contacts(&p);
    let mut s = spark(80.5, 120.0, 120.0, -40.0);
    spark_physics::step(&mut s, &w, &q, 0.0, 0.0);
    assert_eq!(
        [s.x, s.y, s.vx, s.vy, s.life],
        [80.5, 120.0, 120.0, -40.0, 1.0]
    );
    spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
    assert!(s.vy > -40.0 && s.vx < 120.0);
    let mut s = spark(80.5, 149.9, 0.0, 0.0);
    for _ in 0..20 {
        s.life -= 1.0 / 60.0;
        spark_physics::step(&mut s, &w, &q, 0.0, 1.0 / 60.0);
        assert!(s.y < 150.0);
    }
    assert!(s.life <= 0.0);
}
#[test]
fn bursts_are_repeatable_varied_and_keep_new_sparks_at_the_cap() {
    let mut a = Vec::new();
    let mut b = Vec::new();
    spark_physics::explosion(&mut a, [10.0, 20.0], 32.0, 137, 55);
    spark_physics::explosion(&mut b, [10.0, 20.0], 32.0, 137, 55);
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(&b) {
        assert_eq!([a.vx, a.vy, a.life], [b.vx, b.vy, b.life]);
    }
    assert!(
        a.windows(2)
            .any(|p| (p[0].vx.hypot(p[0].vy) - p[1].vx.hypot(p[1].vy)).abs() > 20.0)
    );
    for _ in 0..100 {
        spark_physics::explosion(&mut a, [99.0, 20.0], 48.0, 137, 55);
    }
    assert!(a.len() <= spark_physics::MAX_SPARKS);
    assert_eq!(a.last().unwrap().x, 99.0);
}
#[test]
fn grenade_and_dynamite_are_stronger_without_changing_launcher_or_bullets() {
    assert!(Weapon::Grenade.blast_radius() > 22.0);
    assert!(
        Weapon::Dynamite.blast_radius() > 28.0
            && Weapon::Dynamite.blast_radius() > Weapon::Grenade.blast_radius()
    );
    assert_eq!(Weapon::Launcher.blast_radius(), 20.0);
    assert_eq!(Weapon::MachineGun.blast_radius(), 2.6);
    assert_eq!(blast_impulse(20.0), 1.0);
    assert!(blast_impulse(32.0) > 1.4);
    assert_eq!(blast_impulse(48.0), 2.0);
}
fn crater(radius: f32, mat: u8) -> usize {
    let mut s = strata_native::simulation::Simulation::new(137);
    s.world = world();
    s.physics = Physics::new(0.0, 0.0);
    for y in 100..280 {
        for x in 80..280 {
            s.world.set(x, y, mat);
        }
    }
    for c in s.world.chunks.values_mut() {
        c.anchors.fill(1);
    }
    let before: usize = s
        .world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m != 0).count())
        .sum();
    s.blast(180.0, 150.0, radius);
    let after: usize = s
        .world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m != 0).count())
        .sum();
    before - after
}
#[test]
fn larger_charges_excavate_more_material_and_stone_remains_tougher() {
    let soil_old = crater(22.0, 5);
    let soil_grenade = crater(Weapon::Grenade.blast_radius(), 5);
    assert!(
        soil_grenade > soil_old * 3 / 2,
        "grenade crater did not grow"
    );
    assert!(
        crater(Weapon::Dynamite.blast_radius(), 5) > crater(28.0, 5) * 2,
        "dynamite crater did not grow"
    );
    assert!(
        crater(Weapon::Grenade.blast_radius(), 2) < soil_grenade,
        "rock lost its higher resistance"
    );
}
#[test]
fn stronger_blasts_actually_increase_rigid_body_velocity() {
    let kick = |radius: f32| {
        let mut p = Physics::new(0.0, 0.0);
        let id = p
            .spawn_custom(BodyKind::Rock, 160.0, 150.0, [10.0, 10.0])
            .unwrap();
        let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
        p.blast(150.0, 150.0, radius);
        p.scene.bodies[h].linvel().length()
    };
    assert!(kick(Weapon::Grenade.blast_radius()) > kick(22.0) * 1.4);
    assert!(kick(Weapon::Dynamite.blast_radius()) > kick(28.0) * 1.7);
}
