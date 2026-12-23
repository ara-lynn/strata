use strata_native::{
    buildings::{Blueprint, Plane},
    physics::{PX, Physics},
    save::Snapshot,
    simulation::{Input, Simulation},
};
fn scene(plane: Plane) -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    for y in 0..4 {
        for x in 0..4 {
            s.world
                .chunks
                .insert((x, y), s.world.terrain.generate(x, y));
        }
    }
    s.physics = Physics::new(190.0, 140.0);
    s.teleport(190.0, 140.0);
    s.camera = [0.0, 0.0];
    s.weather.enabled = false;
    s.buildings.place(
        &mut s.world,
        Blueprint::house(96, 42, 2, 8, plane).unwrap(),
        200,
        160,
    );
    s
}
#[test]
fn house_blueprint_has_side_doors_and_material_roles() {
    let p = Blueprint::house(96, 42, 2, 8, Plane::Foreground).unwrap();
    assert_eq!(p.doors.len(), 2);
    assert!(p.back.contains(&2));
    assert!(p.structure.contains(&8));
    assert!(Blueprint::house(20, 20, 2, 8, Plane::Foreground).is_err());
}
#[test]
fn foreground_door_opens_and_does_not_close_on_the_player() {
    let mut s = scene(Plane::Foreground);
    s.teleport(194.0, 141.0);
    s.buildings.interact(&mut s.world, &s.player);
    assert!(s.buildings.houses[0].plan.doors[0].open);
    s.teleport(206.0, 141.0);
    s.buildings.interact(&mut s.world, &s.player);
    assert!(s.buildings.houses[0].plan.doors[0].open);
}
#[test]
fn background_house_is_passable_until_entered_and_hides_its_facade() {
    let mut s = scene(Plane::Background);
    let h = &s.buildings.houses[0];
    let point = (h.x + 4, h.y + 22);
    assert_eq!(s.world.get(point.0, point.1), Some(0));
    s.teleport(248.0, 141.0);
    s.buildings.interact(&mut s.world, &s.player);
    assert!(s.buildings.houses[0].entered);
    assert_eq!(s.world.get(point.0, point.1), Some(2));
    s.buildings.interact(&mut s.world, &s.player);
    assert!(!s.buildings.houses[0].entered);
    assert_eq!(s.world.get(point.0, point.1), Some(0));
}
#[test]
fn destruction_preserves_blocks_and_rear_wall_debris_is_passable() {
    let mut s = scene(Plane::Background);
    let mass = s.buildings.houses[0].mass();
    s.buildings.damage(
        &mut s.world,
        &mut s.physics,
        [230.0, 135.0],
        13.0,
        true,
        false,
    );
    let h = &s.buildings.houses[0];
    assert!(h.ruined);
    assert!(h.plan.facade.iter().all(|&m| m == 0));
    assert_eq!(mass, h.mass() + s.physics.mineral_units());
    assert!(s.physics.props.iter().any(|p| p.construction[3] > 0.5));
    for p in &s.physics.props {
        assert!(p.construction[0] > 0.0);
        if p.construction[3] > 0.5 {
            let t = s.physics.scene.bodies[p.handle].translation() * PX;
            assert!(!s.physics.point_actor_solid(t.x, t.y));
        }
    }
    let restored = Snapshot::capture(&s).unwrap().restore().unwrap();
    assert!(restored.buildings.houses[0].ruined);
    assert_eq!(restored.physics.mineral_units(), s.physics.mineral_units());
}
#[test]
fn destroying_foundations_releases_the_roof_and_wall_courses() {
    let mut s = scene(Plane::Foreground);
    for y in 163..166 {
        for x in 200..296 {
            s.world.set(x, y, 0);
        }
    }
    for _ in 0..14 {
        s.step(&Input::default(), [250.0, 130.0], 1.0 / 60.0);
    }
    assert!(s.buildings.houses[0].ruined);
    assert!(s.physics.props.iter().any(|p| p.construction[2] == 2.0));
    assert!(s.buildings.houses[0].plan.structure.iter().all(|&m| m == 0));
}
