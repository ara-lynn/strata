//! Real GPU regression: independent water identities survive transport and saves.
use anyhow::{Context, Result, ensure};
use strata_native::{
    catalog,
    editor::{Editor, MapTool},
    physics::Physics,
    save::Snapshot,
    simulation::Simulation,
    terrain::AREA,
    world::World,
};
pub fn run() -> Result<()> {
    let id = catalog::get()
        .materials
        .iter()
        .find(|d| d.base == Some(255))
        .map(|d| d.id)
        .context("a library water material is required")?;
    let gpu = pollster::block_on(crate::renderer::Renderer::new(None))?;
    exercise(id, gpu)
}
fn exercise(id: u8, mut gpu: crate::renderer::Renderer) -> Result<()> {
    let mut sim = Simulation::new(137);
    sim.world.chunks.clear();
    sim.world.water_thermal.clear();
    sim.world.water_momentum.clear();
    sim.physics = Physics::new(185.0, 100.0);
    sim.teleport(185.0, 100.0);
    sim.camera = [0.0; 2];
    sim.free_camera = true;
    sim.night = true;
    sim.weather.enabled = false;
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = sim.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(6);
            c.anchors.fill(0);
            c.water.fill(0.0);
            sim.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 40..=330 {
        sim.world.set(x, 220, 2);
    }
    for y in 120..220 {
        for x in [40, 170, 200, 330] {
            sim.world.set(x, y, 2);
        }
    }
    let mut editor = Editor::default();
    editor.tool = MapTool::Rectangle;
    for (mat, x) in [(255, 41), (id, 201)] {
        editor.material = mat;
        editor.begin(&mut sim, [x as f32, 160.0]);
        editor.drag(&mut sim, [(x + 128) as f32, 219.0]);
        editor.end(&mut sim);
    }
    let volume = |w: &World| {
        w.chunks
            .values()
            .flat_map(|c| &c.water)
            .map(|v| (*v * 4096.0).round() as u64)
            .sum::<u64>()
    };
    let initial = volume(&sim.world);
    for _ in 0..80 {
        sim.tick += 1;
        gpu.prepare_with_environment(&mut sim, [185.0, 160.0], 0.0)?;
    }
    gpu.environment
        .water
        .flush(&gpu.device, &gpu.queue, &mut sim.world)?;
    ensure!(
        volume(&sim.world) == initial,
        "typed water changed total volume"
    );
    let check = |s: &Simulation| -> Result<()> {
        let mut wet = 0;
        for (&k, c) in s.world.chunks.iter() {
            for i in 0..AREA {
                if c.water[i] <= 0.04 {
                    continue;
                }
                let x = k.0 * 128 + (i % 128) as i32;
                let kind = s
                    .world
                    .water_thermal
                    .get(&k)
                    .map_or(0, |t| t[AREA + i] >> 24);
                if x < 171 {
                    ensure!(kind == 0, "default water acquired a variant ID");
                } else {
                    ensure!(kind == u32::from(id), "variant ID lost at {x}: {kind}");
                    wet += 1;
                }
            }
        }
        ensure!(wet > 1000, "missing custom water");
        Ok(())
    };
    check(&sim)?;
    let restored = Snapshot::capture(&sim)?.restore()?;
    check(&restored)?;
    ensure!(
        editor.sampled_material(&restored, [240.0, 200.0]) == Some(id),
        "picking loses material identity"
    );
    let frame = crate::capture::read_frame(&mut gpu, &mut sim, [185.0, 160.0])?;
    crate::capture::write_ppm("/tmp/strata-independent-water.ppm", 800, 600, &frame)?;
    if catalog::get().definition(id).glow.intensity > 0.0 {
        gpu.disable_bloom = true;
        let no_glow = crate::capture::read_frame(&mut gpu, &mut sim, [185.0, 160.0])?;
        ensure!(
            frame.iter().zip(&no_glow).any(|(a, b)| a > b),
            "custom water glow did not reach the framebuffer"
        );
        gpu.disable_bloom = false;
    }

    let fires: Vec<_> = catalog::get()
        .materials
        .iter()
        .filter(|d| catalog::get().plasma_material(d.id))
        .map(|d| d.id)
        .collect();
    if !fires.is_empty() {
        gpu.reset_world(sim.tick);
        for (n, &fire) in fires.iter().take(2).enumerate() {
            sim.world.set(90 + n as i32 * 150, 140, fire);
        }
        sim.step(&Default::default(), [185.0, 140.0], 1.0 / 60.0);
        ensure!(
            sim.fire
                .sources
                .iter()
                .any(|s| fires.contains(&(s.flow[2] as u8))),
            "authored fire did not produce a typed source"
        );
        gpu.prepare_with_environment(&mut sim, [185.0, 140.0], 0.0)?;
        let data = crate::capture::read_storage(
            &gpu.device,
            &gpu.queue,
            &gpu.environment.gas.field,
            512 * 512 * 16,
        )?;
        for &fire in fires.iter().take(2) {
            ensure!(
                data.chunks_exact(16)
                    .any(
                        |b| (u32::from_le_bytes(b[8..12].try_into().unwrap()) >> 16) & 255
                            == u32::from(fire)
                            && f32::from_le_bytes(b[4..8].try_into().unwrap()) > 0.05
                    ),
                "GPU gas lost fire material {fire}"
            );
        }
        println!(
            "LIBRARY PLASMA GPU PASS: two independent fire identities share the existing gas buffer"
        );
    }
    println!(
        "LIBRARY MATERIAL GPU PASS: water ID {id} and default water coexist · exact volume · GPU transport · chunk seams · checkpoint/picking · independent emission"
    );
    Ok(())
}

/// Introduce materials only after the GPU pipelines already exist.
pub fn hot() -> Result<()> {
    use strata_native::editor_assets::{MaterialVariant, read_json};
    let temp = tempfile::tempdir()?;
    std::fs::create_dir_all(temp.path().join("catalog"))?;
    let game = strata_native::game_data::initial();
    std::fs::write(temp.path().join("catalog/materials.json"), &game.materials)?;
    std::fs::write(temp.path().join("catalog/objects.json"), &game.objects)?;
    if let Some(root) = &game.root {
        for path in strata_native::editor_assets::files(root, "materials") {
            let destination = temp.path().join("library/materials");
            std::fs::create_dir_all(&destination)?;
            std::fs::copy(&path, destination.join(path.file_name().unwrap()))?;
        }
    }
    let before = catalog::get();
    let source = before.shader_constants();
    let base = serde_json::to_value(before.definition(255))?;
    let gpu = pollster::block_on(crate::renderer::Renderer::new(None))?;
    for (name, id, flame, color) in [
        ("live_water", 255, false, [180, 30, 210]),
        ("live_fire_blue", 8, true, [30, 100, 255]),
        ("live_fire_green", 8, true, [30, 240, 60]),
    ] {
        let mut definition = before.definition(id).clone();
        definition.name = name.into();
        definition.color = color;
        definition.glow.intensity = 1.5;
        definition.glow.color = color;
        MaterialVariant {
            version: 1,
            id: name.into(),
            runtime_id: None,
            flame,
            definition,
        }
        .save(temp.path())?;
    }
    let water: MaterialVariant = read_json(&temp.path().join("library/materials/live_water.json"))?;
    let id = water.runtime_id.unwrap();
    ensure!(!before.contains(id), "material existed before its save");
    catalog::reload_library(temp.path())?;
    ensure!(
        catalog::get().shader_constants() == source,
        "hot reload changed compiled shader source"
    );
    ensure!(
        serde_json::to_value(catalog::get().definition(255))? == base,
        "hot reload changed ordinary water"
    );
    exercise(id, gpu)?;
    println!(
        "HOT MATERIAL GPU PASS: new water/fire IDs introduced after pipeline creation · no renderer restart · original water unchanged"
    );
    Ok(())
}
