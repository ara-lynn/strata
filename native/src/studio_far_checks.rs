//! Actual editor input plus GPU isolation for the editable parallax layer.
use crate::{App, capture, studio_ui::Mode};
use anyhow::{Result, ensure};
use strata_native::{
    far_plan::{self, Baker, FarGround, FarPlan},
    physics::Physics,
};
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton},
    keyboard::KeyCode,
};
fn press(app: &mut App, q: [f32; 2]) {
    let near = strata_native::camera::origin(app.sim.camera);
    let far = far_plan::camera_origin(app.sim.camera);
    app.studio_place([q[0] + near[0] - far[0], q[1] + near[1] - far[1]]);
}
fn motion(app: &mut App, q: [f32; 2]) {
    let l = app.layout();
    let p = l.point(q, far_plan::camera_origin(app.sim.camera));
    app.cursor = PhysicalPosition::new((p[0] * l.dpi) as f64, (p[1] * l.dpi) as f64);
    app.editor_motion();
}
pub fn run(app: &mut App) -> Result<()> {
    app.editor.end(&mut app.sim);
    app.editor.clear_history();
    app.sim.enemies.clear_runtime();
    app.sim.enemies.entities.clear();
    app.sim.physics = Physics::new(10.0, 10.0);
    app.sim.forest.roots.clear();
    app.sim.scenery.lamps.clear();
    app.sim.map_metadata.objects.clear();
    app.sim.world.chunks.clear();
    for y in 0..3 {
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
        revision: 8000,
        ground: Some(FarGround {
            points: vec![[0, 220], [1000, 220]],
        }),
        objects: Vec::new(),
    };
    app.sim.camera = [17.8, 32.9];
    app.sim.night = false;
    app.sim.free_camera = true;
    app.renderer.as_mut().unwrap().reset_world(app.sim.tick);
    let mut studio = app.studio.take().unwrap();
    studio.change_mode(Mode::Far, app);
    app.studio = Some(studio);
    app.studio_present();
    app.studio_present();
    ensure!(
        app.renderer.as_ref().unwrap().editor_far,
        "far editor did not isolate its layer"
    );
    app.editor_region = None;
    app.prepare_edit_region();
    ensure!(
        app.far_view_isolated() && app.editor_region.is_none(),
        "isolated far view activated physical edit region"
    );
    let count = app.sim.physics.props.len();
    let chunks = app.sim.world.chunks.len();
    app.editor_key(KeyCode::KeyP, true, false, None);
    press(app, [170.0, 200.0]);
    ensure!(
        app.sim.map_metadata.far_plan.objects.len() == 1,
        "P/place did not create far object"
    );
    ensure!(
        app.sim.map_metadata.far_plan.objects[0].position == [170, 221],
        "placement missed far ground"
    );
    let object = &app.sim.map_metadata.far_plan.objects[0];
    let r = object.spec.raster(object.position).unwrap();
    let sample = r
        .cells
        .iter()
        .enumerate()
        .find_map(|(i, m)| {
            let p = [
                r.origin[0] + (i % r.width) as i32,
                r.origin[1] + (i / r.width) as i32,
            ];
            (*m != 0 && p[0] > 14 && p[0] < 400 && p[1] > 25 && p[1] < 190).then_some(p)
        })
        .ok_or_else(|| anyhow::anyhow!("no visible far pick sample"))?;
    app.editor_key(KeyCode::KeyV, true, false, None);
    press(app, sample.map(|v| v as f32));
    ensure!(app.editor.dragging, "pixel pick did not start far drag");
    let revision = app.sim.map_metadata.far_plan.revision;
    let maprev = app.editor.map_revision();
    motion(app, [sample[0] as f32 + 16.0, sample[1] as f32]);
    ensure!(
        app.sim.map_metadata.far_plan.objects[0].position == [186, 221],
        "drag used ordinary camera instead of parallax"
    );
    ensure!(
        app.sim.map_metadata.far_plan.revision == revision && app.editor.map_revision() == maprev,
        "far drag restarted baker per pointer event"
    );
    app.studio_present();
    {
        let r = app.renderer.as_mut().unwrap();
        r.prepare_with_environment(&mut app.sim, [100.0, 100.0], 0.0)?;
        ensure!(
            r.editor_far_editing && r.far_layer.tags.iter().all(|t| t[2] == 0),
            "pending gesture was baked into a cold far cache"
        );
    }
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    app.editor.undo(&mut app.sim);
    ensure!(
        app.sim.map_metadata.far_plan.objects[0].position == [170, 221],
        "far move Undo failed"
    );
    app.editor.redo(&mut app.sim);
    // A sparse height profile receives brush knots and carries its attached tree.
    app.editor_key(KeyCode::KeyB, true, false, None);
    press(app, [200.0, 180.0]);
    ensure!(
        app.sim
            .map_metadata
            .far_plan
            .ground
            .as_ref()
            .unwrap()
            .height(200)
            == Some(180),
        "ground brush failed on sparse profile"
    );
    let g = app.sim.map_metadata.far_plan.ground.as_ref().unwrap();
    let o = &app.sim.map_metadata.far_plan.objects[0];
    ensure!(
        o.position[1] == g.height(o.position[0]).unwrap() + 1,
        "attached object did not follow edited ground"
    );
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    let plan = app.sim.map_metadata.far_plan.clone();
    let rev = app.editor.map_revision();
    press(app, [240.0, 120.0]);
    app.editor_key(KeyCode::Escape, true, false, None);
    ensure!(
        app.sim.map_metadata.far_plan == plan && app.editor.map_revision() == rev,
        "Esc did not cancel full background gesture"
    );
    ensure!(
        app.sim.physics.props.len() == count && app.sim.world.chunks.len() == chunks,
        "far editing created physical bodies/chunks"
    );
    ensure!(
        app.sim
            .world
            .chunks
            .values()
            .all(|c| c.cells.iter().all(|m| *m == 0) && c.background.iter().all(|m| *m == 0)),
        "far ground brush modified real terrain/background cells"
    );
    // Cover a background sample with real ground; isolated mode must ignore it.
    let q = [333, 274];
    let map = far_plan::map_to_plane([337.0, 282.0], app.sim.camera);
    ensure!(map == q.map(|v| v as f32), "fractional projection mismatch");
    for y in 272..290 {
        for x in 328..346 {
            app.sim.world.set(x, y, 1);
        }
    }
    app.studio_present();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let r = app.renderer.as_mut().unwrap();
        r.prepare_with_environment(&mut app.sim, [100.0, 100.0], 0.0)?;
        if r.far_layer
            .visible_ready(app.sim.camera, app.sim.map_metadata.far_plan.revision)
        {
            break;
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "far editor bake timeout"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.studio_present();
    let pixels = capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [100.0, 100.0])?;
    let mut baker = Baker::default();
    let tile = baker.tile(&app.sim.map_metadata.far_plan, [q[0] / 128, q[1] / 128]);
    let expected = tile[(q[1] % 128 * 128 + q[0] % 128) as usize];
    let l = app.layout();
    let p = l.point(q.map(|v| v as f32), far_plan::camera_origin(app.sim.camera));
    let x = (p[0] * l.dpi) as usize;
    let y = (p[1] * l.dpi) as usize;
    let i = (y * 1600 + x) * 3;
    for c in 0..3 {
        ensure!(
            (pixels[i + c] as i32 - ((expected >> (c * 8)) & 255) as i32).abs() <= 3,
            "far raw albedo was occluded/tinted: {:?}",
            &pixels[i..i + 3]
        );
    }
    capture::write_ppm("/tmp/strata-studio-far.ppm", 1600, 1000, &pixels)?;
    app.studio.as_mut().unwrap().far.in_scene = true;
    app.prepare_edit_region();
    ensure!(
        !app.far_view_isolated() && app.editor_region.is_some(),
        "scene preview did not restore normal region loading"
    );
    app.studio_present();
    let scene = capture::read_frame(app.renderer.as_mut().unwrap(), &mut app.sim, [100.0, 100.0])?;
    ensure!(
        !app.renderer.as_ref().unwrap().editor_far && pixels[i..i + 3] != scene[i..i + 3],
        "scene preview failed to restore foreground"
    );
    // Opening a different map with the same numeric revision must drop index selection.
    let o = &app.sim.map_metadata.far_plan.objects[0];
    let raster = o.spec.raster(o.position).unwrap();
    let sample = raster
        .cells
        .iter()
        .enumerate()
        .find_map(|(i, m)| {
            let q = [
                raster.origin[0] + (i % raster.width) as i32,
                raster.origin[1] + (i / raster.width) as i32,
            ];
            (*m != 0 && q[0] > 14 && q[0] < 400 && q[1] > 25 && q[1] < 190).then_some(q)
        })
        .unwrap();
    app.editor_key(KeyCode::KeyV, true, false, None);
    press(app, sample.map(|v| v as f32));
    app.editor_mouse(MouseButton::Left, ElementState::Released);
    let mut replacement = strata_native::simulation::Simulation::new(137);
    replacement.map_metadata.far_plan = app.sim.map_metadata.far_plan.clone();
    replacement.map_metadata.far_plan.objects[0].position[0] += 100;
    app.replace_map(replacement);
    app.editor_key(KeyCode::Delete, true, false, None);
    ensure!(
        app.sim.map_metadata.far_plan.objects.len() == 1,
        "old far selection deleted an object in another map with the same revision"
    );
    println!(
        "FAR EDITOR PASS: actual pixel picking · parallax drag · one Undo · sparse ground brush · attached tree · Esc · no physics · GPU isolation + scene preview"
    );
    Ok(())
}
