//! A CPU-only fingerprint of actual generated art, useful for packet compatibility tests.
use anyhow::Result;
use strata_native::{
    fracture::Raster,
    vegetation::{TreeShape, shrub_raster, spruce_raster, tree_raster_variant},
};
fn feed(hash: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *hash = (*hash ^ u64::from(*b)).wrapping_mul(1099511628211);
    }
}
fn raster(hash: &mut u64, r: &Raster) {
    feed(hash, &r.width.to_le_bytes());
    feed(hash, &r.height.to_le_bytes());
    feed(hash, &r.cells);
    feed(hash, &r.trunk);
    for color in &r.colors {
        feed(hash, &color.to_le_bytes());
    }
}
pub fn run() -> Result<()> {
    let mut art = 14695981039346656037;
    for seed in [4, 42, 137] {
        for shape in [TreeShape::Straight, TreeShape::Bent, TreeShape::Forked] {
            raster(
                &mut art,
                &tree_raster_variant(200, 300, 180, seed, shape, false),
            );
        }
        raster(&mut art, &shrub_raster(200, 300, 50, seed));
        raster(&mut art, &spruce_raster(200, 300, 180, seed));
    }
    let mut world = strata_native::world::World::new(137);
    for cy in 0..3 {
        for cx in 0..3 {
            world
                .chunks
                .insert((cx, cy), world.terrain.generate(cx, cy));
        }
    }
    for x in 0..200 {
        world.set(x, 120, 12);
        if (25..35).contains(&x) {
            world.set_colored(x, 120, 12, 0x323020);
        }
        if x >= 100 {
            let (key, i) = strata_native::world::World::location(x, 119);
            world.chunks.get_mut(&key).unwrap().water[i] = 0.5;
        }
    }
    let mut grass = strata_native::grass::Grass::default();
    grass.refresh(&world, [0.0, 0.0], 0);
    let physics = strata_native::physics::Physics::new(-100.0, -100.0);
    let mut ground = 14695981039346656037;
    for pixel in grass.render_pixels(&world, &physics, [0.0, 0.0]) {
        for value in pixel {
            feed(&mut ground, &value.to_bits().to_le_bytes());
        }
    }
    let mut sim = strata_native::simulation::Simulation::new(137);
    let original_fog = sim.map_metadata.fog.clone();
    sim.map_metadata.fog.forest.color = [1, 2, 3];
    let snapshot = strata_native::save::Snapshot::capture(&sim)?;
    let mut value = serde_json::to_value(&snapshot)?;
    let restored = snapshot.restore()?;
    anyhow::ensure!(
        restored.map_metadata.fog.forest.color == [1, 2, 3],
        "saved map fog was overwritten by appearance defaults"
    );
    value.as_object_mut().unwrap().remove("map_metadata");
    let old = serde_json::from_value::<strata_native::save::Snapshot>(value)?.restore()?;
    anyhow::ensure!(
        old.map_metadata.fog == strata_native::appearance::legacy().fog,
        "old map atmosphere changed"
    );
    println!(
        "APPEARANCE ART {art:016x}; GRASS {ground:016x}; FOG {}",
        serde_json::to_string(&original_fog)?
    );
    Ok(())
}
