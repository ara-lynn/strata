//! Combined terrain erasure must expose the actual depth-tinted parallax layer.
use crate::{App, capture, studio_ui::Mode};
use anyhow::{Result, ensure};
use strata_native::{
    editor::{MapTool, TerrainLayer},
    far_plan::{Baker, FarGround, FarPlan},
    fog::{FogProfile, FogSettings},
    physics::Physics,
};
fn warm(app: &mut App) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let r = app.renderer.as_mut().unwrap();
        r.prepare_with_environment(&mut app.sim, [0.0; 2], 0.0)?;
        if r.far_layer
            .visible_ready(app.sim.camera, app.sim.map_metadata.far_plan.revision)
        {
            return Ok(());
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "cave background bake timeout"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
fn frame(app: &mut App) -> Result<Vec<u8>> {
    app.studio_present();
    warm(app)?;
    app.studio_present();
    capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [0.0; 2])
}
fn rgb(app: &App, pixels: &[u8], world: [f32; 2]) -> [u8; 3] {
    let l = app.layout();
    let p = l.point(world, app.sim.camera);
    let x = (p[0] * l.dpi) as usize;
    let y = (p[1] * l.dpi) as usize;
    let i = (y * app.renderer.as_ref().unwrap().config.width as usize + x) * 3;
    pixels[i..i + 3].try_into().unwrap()
}
fn rectangle(app: &mut App, point: [f32; 2], erase: bool, layer: TerrainLayer) {
    app.editor.tool = MapTool::Rectangle;
    app.editor.material = 2;
    app.editor.erase_rectangle = erase;
    app.editor.set_terrain_layer(layer);
    app.editor
        .begin(&mut app.sim, [point[0] - 20.0, point[1] - 20.0]);
    app.editor
        .drag(&mut app.sim, [point[0] + 20.0, point[1] + 20.0]);
    app.editor.end(&mut app.sim);
    app.editor.tool = MapTool::Select;
}
pub fn run(app: &mut App) -> Result<()> {
    app.editor.end(&mut app.sim);
    app.editor.clear_history();
    let surface = app.sim.world.terrain.surface(200);
    app.sim.camera = [0.0, (surface + 120) as f32];
    app.sim.physics = Physics::new(10.0, 10.0);
    app.sim.enemies.clear_runtime();
    app.sim.enemies.entities.clear();
    app.sim.forest.roots.clear();
    app.sim.scenery.lamps.clear();
    app.sim.weather.enabled = false;
    app.sim.night = false;
    app.sim.world.chunks.clear();
    app.sim.world.colors.clear();
    for y in surface.div_euclid(128)..=(surface + 500).div_euclid(128) {
        for x in 0..4 {
            let mut c = app.sim.world.terrain.generate(x, y);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            app.sim.world.chunks.insert((x, y), c);
        }
    }
    app.sim.map_metadata.far_plan = FarPlan {
        generated: true,
        revision: 99000,
        objects: Vec::new(),
        ground: Some(FarGround {
            points: vec![[0, 0], [16384, 0]],
        }),
    };
    let fog = FogSettings {
        forest: FogProfile {
            color: [40, 125, 205],
            rear: 0.4,
            front: 0.5,
        },
        caves: FogProfile {
            color: [200, 90, 50],
            rear: 0.4,
            front: 0.5,
        },
    };
    app.sim.map_metadata.fog = fog.clone();
    app.renderer.as_mut().unwrap().reset_world(app.sim.tick);
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Terrain, app);
    app.studio = Some(studio);
    let point = [200.0, app.sim.camera[1] + 150.0];
    rectangle(app, point, false, TerrainLayer::GroundAndBackground);
    rectangle(app, point, true, TerrainLayer::GroundOnly);
    let wall = frame(app)?;
    let wall_rgb = rgb(app, &wall, point);
    rectangle(app, point, true, TerrainLayer::GroundAndBackground);
    let erased = frame(app)?;
    let cave_rgb = rgb(app, &erased, point);
    ensure!(
        wall_rgb != cave_rgb,
        "combined erasure did not reveal another layer"
    );
    let (key, index) = strata_native::world::World::location(point[0] as i32, point[1] as i32);
    ensure!(
        app.sim.world.chunks[&key].cells[index] == 0
            && app.sim.world.chunks[&key].background[index] == 0,
        "combined erasure retained a foreground/backing cell"
    );
    let q = strata_native::far_plan::map_to_plane(point, app.sim.camera).map(|v| v as i32);
    let mut baker = Baker::default();
    let tile = baker.tile(&app.sim.map_metadata.far_plan, [q[0] / 128, q[1] / 128]);
    let pixel = tile[(q[1] % 128 * 128 + q[0] % 128) as usize];
    let albedo = std::array::from_fn::<_, 3, _>(|i| ((pixel >> (i * 8)) & 255) as f32 / 255.0);
    let lum = albedo[0] * 0.25 + albedo[1] * 0.60 + albedo[2] * 0.15;
    let fog_rgb = fog.caves.color.map(|v| v as f32 / 255.0);
    let peak = fog_rgb.into_iter().fold(0.001, f32::max);
    let haze = 0.8 + fog.caves.rear * 0.1;
    for i in 0..3 {
        let softened = 0.36 + (albedo[i] - 0.36) * 0.3;
        let toned = softened * fog_rgb[i] / peak;
        let expected =
            (toned * (1.0 - haze) + fog_rgb[i] * (0.44 + lum * 0.24) * haze) * 0.14 * 255.0;
        ensure!(
            (cave_rgb[i] as f32 - expected).abs() <= 2.0,
            "erased cave did not show tinted far atlas: actual {cave_rgb:?}, expected channel {expected}"
        );
    }
    ensure!(
        cave_rgb[0] > cave_rgb[2] * 2,
        "cave fog hue was not applied"
    );
    app.sim.map_metadata.fog.caves.color = [35, 70, 210];
    let blue = frame(app)?;
    let blue_rgb = rgb(app, &blue, point);
    ensure!(
        blue_rgb[2] > blue_rgb[0] * 2,
        "changing cave fog did not recolor exposed parallax"
    );
    app.sim.map_metadata.fog = fog;
    app.editor.undo(&mut app.sim);
    let restored = frame(app)?;
    ensure!(
        rgb(app, &restored, point) == wall_rgb,
        "Undo did not restore opaque cave backing"
    );
    app.editor.redo(&mut app.sim);
    let deep = frame(app)?;
    capture::write_ppm("/tmp/strata-studio-cave-parallax.ppm", 1600, 1000, &deep)?;
    app.sim.camera = [0.0, (surface - 200).max(0) as f32];
    let above_point = [200.0, app.sim.camera[1] + 100.0];
    let above = frame(app)?;
    let above_rgb = rgb(app, &above, above_point);
    ensure!(
        cave_rgb.iter().map(|v| *v as u32).sum::<u32>() * 2
            < above_rgb.iter().map(|v| *v as u32).sum::<u32>(),
        "underground far plane was not darker than its surface appearance"
    );
    println!(
        "CAVE PARALLAX PASS: erase both reveals far atlas · backing-only remains opaque · depth darkening · editable cave fog hue · Undo/Redo"
    );
    Ok(())
}
