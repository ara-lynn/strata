// Explicit v6 editor fixture: these tests place assets at the old first screen.
// New-map geography and the center spawn are tested separately in island_world.
#[allow(dead_code)]
pub fn legacy_scene() -> strata_native::simulation::Simulation {
    use strata_native::{physics::Physics, simulation::Simulation, terrain::Terrain, world::World};
    let mut s = Simulation::new(137);
    s.world = World::with_terrain(Terrain::with_version(137, 6).unwrap());
    let y = s.world.terrain.surface(43) as f32 - 19.0;
    s.world.bootstrap(43, y as i32);
    s.physics = Physics::new(43.0, y);
    s.teleport(43.0, y);
    s.camera = [0.0, y - 250.0];
    s
}
