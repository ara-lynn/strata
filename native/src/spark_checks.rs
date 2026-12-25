//! Visual offscreen smoke test of deterministic ballistic sparks and actual bounces.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    particle_contacts::ParticleIndex,
    physics::{BodyKind, Physics},
    simulation::Simulation,
    spark_physics,
    world::World,
};
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 20.0);
    s.world = World::new(137);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.map_metadata.far_plan = Default::default();
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for y in 0..3 {
        for x in 0..4 {
            let mut c = s.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((x, y), c);
        }
    }
    for y in 240..280 {
        for x in 0..400 {
            s.world.set(x, y, 2);
        }
    }
    for y in 80..240 {
        s.world.set(330, y, 2);
    }
    let id = s
        .physics
        .spawn_custom(BodyKind::Beam, 260.0, 205.0, [80.0, 10.0])
        .unwrap();
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
    let mut index = ParticleIndex::default();
    index.rebuild(&s.physics);
    spark_physics::explosion(&mut s.sparks, [180.0, 180.0], 32.0, 137, 1);
    let mut bounces = 0;
    for tick in 1..=90 {
        s.tick = tick;
        for p in &mut s.sparks {
            let before = [p.vx, p.vy];
            p.life -= 1.0 / 60.0;
            spark_physics::step(p, &s.world, &index.contacts(&s.physics), 0.0, 1.0 / 60.0);
            if (before[1] > 30.0 && p.vy < -10.0)
                || (before[0].abs() > 30.0 && before[0] * p.vx < 0.0)
            {
                bounces += 1;
            }
            ensure!(
                !s.world.solid(p.x.floor() as i32, p.y.floor() as i32),
                "spark entered terrain"
            );
        }
        s.sparks.retain(|p| p.life > 0.0);
        if [8, 24, 40].contains(&tick) {
            // Contact snapshot borrows physics; capture synchronizes only world/GPU.
            let label = match tick {
                8 => "flight",
                24 => "bounce",
                _ => "settle",
            };
            let pixels = capture::read_frame(&mut gpu, &mut s, [380.0, 100.0])?;
            capture::write_ppm(
                &format!("/tmp/strata-sparks-{label}.ppm"),
                800,
                600,
                &pixels,
            )?;
        }
    }
    ensure!(bounces > 8, "not enough real impacts: {bounces}");
    ensure!(s.sparks.is_empty(), "sparks did not expire");
    println!(
        "GPU SPARK PASS: {} contacts · ballistic flight · rigid beam and terrain · glowing trails · finite settling/expiry",
        bounces
    );
    Ok(())
}
