//! User-provided sprite atlas, actor-plane rendering and GPU-driven fire damage.
use crate::{capture, renderer::Renderer};
use anyhow::{Result, ensure};
use strata_native::{
    fire::FireSource,
    fracture::Raster,
    kikimora::Mode,
    outcrops::RockPlane,
    physics::{Physics, PhysicsStep},
    simulation::{Player, Simulation},
};
fn scene() -> Simulation {
    let mut s = Simulation::new(137);
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 161.0);
    s.teleport(20.0, 161.0);
    s.camera = [0.0; 2];
    s.free_camera = false;
    s.weather.enabled = false;
    s.night = false;
    s.map_metadata.far_plan.generated = true;
    s.map_metadata.far_plan.ground = Some(Default::default());
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..512 {
        s.world.set(x, 180, 2);
    }
    s
}
fn changed(a: &[u8], b: &[u8]) -> usize {
    (120..181)
        .flat_map(|y| (145..195).map(move |x| (y * 2 * 800 + x * 2) * 3))
        .filter(|&i| a[i..i + 3] != b[i..i + 3])
        .count()
}
pub fn run() -> Result<()> {
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let base = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.spawn([170.0, 159.0]);
    let snapshot = serde_json::to_value(&s.enemies)?;
    let day = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let pixels = changed(&day, &base);
    ensure!(pixels > 90, "kikimora sprite absent: {pixels}");
    ensure!(
        snapshot == serde_json::to_value(&s.enemies)?,
        "renderer advances enemy AI"
    );
    s.enemies.entities[0].facing_right = true;
    let mirrored = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(changed(&day, &mirrored) > 60, "sprite does not mirror");
    s.enemies.entities[0].facing_right = false;
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let atlas = strata_native::kikimora::atlas();
    let frame = 12usize;
    let (x, y) = (0..560)
        .filter(|&i| atlas[frame * 560 + i] >> 24 != 0)
        .map(|i| (i % 20, i / 20))
        .min_by_key(|&(x, y)| x.abs_diff(10) + y.abs_diff(15))
        .unwrap();
    let screen_x = 170 - 10 + x;
    let screen_y = 159 - 7 + y + strata_native::kikimora::FOOT_ADJUST[frame] as usize;
    let at = (screen_y * 2 * 800 + screen_x * 2) * 3;
    let bright = |f: &[u8]| f[at..at + 3].iter().map(|&v| v as u32).sum::<u32>();
    ensure!(
        bright(&day) > bright(&night) * 3 / 2,
        "enemy ignores world lighting"
    );
    s.night = false;
    let e = &mut s.enemies.entities[0];
    e.mode = Mode::Attack;
    e.mode_age = 0.3;
    e.facing_right = true;
    let without_thread = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let mut thread = strata_native::red_thread::RedThread::new(true, 40.0);
    thread.update([175.0, 169.0], 0.3, |_| false);
    s.enemies.entities[0].thread = Some(thread);
    let with_thread = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let red_pixels = (160..177)
        .flat_map(|y| (185..217).map(move |x| (y * 2 * 800 + x * 2) * 3))
        .filter(|&i| {
            with_thread[i] as u16 > with_thread[i + 1] as u16 * 2
                && with_thread[i] as u16 > with_thread[i + 2] as u16 * 2
                && with_thread[i..i + 3] != without_thread[i..i + 3]
        })
        .count();
    ensure!(red_pixels > 15, "separate red thread absent: {red_pixels}");
    s.enemies.entities[0].thread = None;
    s.night = false;
    s.physics
        .make_outcrop(
            Raster {
                width: 60,
                height: 72,
                origin: [140, 108],
                cells: vec![2; 4320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let hidden = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.entities.clear();
    let cover = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(hidden == cover, "enemy draws through foreground");
    gpu.reset_world(0);
    s = scene();
    let plan = strata_native::buildings::Blueprint::house(
        80,
        50,
        8,
        8,
        strata_native::buildings::Plane::Background,
    )?;
    s.buildings.place(&mut s.world, plan, 130, 180);
    s.enemies.spawn([170.0, 159.0]);
    let mut thread = strata_native::red_thread::RedThread::new(true, 24.0);
    thread.update([175.0, 169.0], 0.3, |_| false);
    s.enemies.entities[0].thread = Some(thread);
    s.enemies.entities[0].mode = Mode::Attack;
    s.enemies.entities[0].mode_age = 0.3;
    let facade_enemy = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let enemy = s.enemies.entities.pop().unwrap();
    let facade_empty = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(
        changed(&facade_enemy, &facade_empty) == 0,
        "enemy draws over closed house facade"
    );
    s.buildings.houses[0].entered = true;
    let interior_empty = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.entities.push(enemy);
    let interior_enemy = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(
        changed(&interior_enemy, &interior_empty) > 90,
        "enemy absent behind opened facade"
    );
    gpu.reset_world(0);
    s = scene();
    for (i, mode) in [Mode::Walk, Mode::Idle, Mode::Attack, Mode::Rest, Mode::Dead]
        .into_iter()
        .enumerate()
    {
        s.enemies.spawn([85.0 + i as f32 * 55.0, 159.0]);
        let e = s.enemies.entities.last_mut().unwrap();
        e.mode = mode;
        e.mode_age = if mode == Mode::Dead { 1.0 } else { 0.3 };
        if mode == Mode::Attack {
            let mut t = strata_native::red_thread::RedThread::new(true, 40.0);
            t.update([e.position[0] + 5.0, e.position[1] + 10.0], 0.3, |_| false);
            e.thread = Some(t);
        }
        e.facing_right = true;
        if mode == Mode::Dead {
            e.health = 0.0;
        }
    }
    let animations = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    capture::write_ppm("/tmp/strata-kikimora-animations.ppm", 800, 600, &animations)?;
    gpu.reset_world(0);
    s = scene();
    s.enemies.spawn([170.0, 159.0]);
    gpu.synchronize_environment(&mut s)?;
    let mut p = Player {
        x: 20.0,
        y: 161.0,
        vx: 0.0,
        vy: 0.0,
        grounded: true,
    };
    let mut damaged = false;
    let mut killed = false;
    let mut ignited = false;
    for tick in 1..=300 {
        s.tick = tick;
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.enemies
            .before_physics(&s.world, &mut s.physics, None, s.camera, tick, 1.0 / 60.0);
        s.physics.step(
            &s.world,
            &mut p,
            PhysicsStep {
                camera: s.camera,
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        s.enemies
            .after_physics(&s.world, &s.physics, None, s.camera, tick);
        let e = &s.enemies.entities[0];
        damaged |= e.health < 64.0;
        ignited |= e.burning > 0.0;
        if e.mode == Mode::Dead {
            killed = true;
            break;
        }
        s.fire.sources.clear();
        if tick <= 10 {
            s.fire.sources.push(FireSource {
                position: [e.position[0], e.position[1] + 10.5, 7.0, 1.8],
                flow: [0.0; 4],
            });
        }
        s.enemies.emit_effects(
            &mut s.sparks,
            &mut s.fire.sources,
            &mut s.grains,
            s.camera,
            tick,
        );
        gpu.advance_environment(&mut s)?;
        if tick == 35 {
            let burning = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
            capture::write_ppm("/tmp/strata-kikimora-burning.ppm", 800, 600, &burning)?;
            let flame_pixels = (120..155)
                .flat_map(|y| (150..191).map(move |x| (y * 2 * 800 + x * 2) * 3))
                .filter(|&i| burning[i] > 180 && burning[i] as u16 > burning[i + 2] as u16 * 2)
                .count();
            ensure!(
                flame_pixels > 12,
                "no self flame above burning enemy: {flame_pixels}"
            );
        }
    }
    ensure!(
        damaged && killed && ignited,
        "GPU flame failed to kill kikimora"
    );
    println!(
        "GPU KIKIMORA PASS: {pixels} sprite pixels · supplied 28-frame atlas · mirror · day/night lighting · foreground/facade occlusion · self flame without external source · paused AI · separate red thread · sustained burning and sparks · GPU heat kills enemy"
    );
    Ok(())
}

pub fn run_leshy() -> Result<()> {
    use strata_native::kikimora::Kind;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let base = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.spawn_kind(Kind::Leshy, [170.0, 148.0]);
    let day = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    let count = changed(&base, &day);
    ensure!(count > 350, "Leshy 28x40 sprite absent: {count}");
    s.enemies.entities[0].facing_right = true;
    let right = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(changed(&day, &right) > 150, "Leshy does not mirror");
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(changed(&night, &right) > 150, "Leshy ignores lighting");
    s.night = false;
    s.physics
        .make_outcrop(
            Raster {
                width: 60,
                height: 72,
                origin: [140, 108],
                cells: vec![2; 4320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let hidden = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    s.enemies.entities.clear();
    let cover = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    ensure!(hidden == cover, "Leshy draws through foreground");
    gpu.reset_world(0);
    s = scene();
    for (i, mode) in [Mode::Walk, Mode::Attack, Mode::Idle, Mode::Dead]
        .into_iter()
        .enumerate()
    {
        s.enemies
            .spawn_kind(Kind::Leshy, [100.0 + i as f32 * 75.0, 148.0]);
        let e = s.enemies.entities.last_mut().unwrap();
        e.mode = mode;
        e.mode_age = if mode == Mode::Dead { 1.0 } else { 0.2 };
        e.facing_right = true;
        if mode == Mode::Dead {
            e.health = 0.0;
        }
    }
    let gallery = capture::read_frame(&mut gpu, &mut s, [360.0, 120.0])?;
    capture::write_ppm("/tmp/strata-leshy.ppm", 800, 600, &gallery)?;
    let id = s.enemies.entities[0].id;
    s.enemies.damage(id, 18.0, [100.0, -40.0]);
    s.enemies.emit_effects(
        &mut s.sparks,
        &mut s.fire.sources,
        &mut s.grains,
        s.camera,
        1,
    );
    ensure!(
        s.grains.len() == 12 && s.grains.iter().all(|g| g.mat == 14),
        "missing physical hit leaves"
    );
    let leaves = capture::read_frame(&mut gpu, &mut s, [360.0, 120.0])?;
    ensure!(leaves != gallery, "hit leaves/impact absent from rendering");
    capture::write_ppm("/tmp/strata-leshy-leaves.ppm", 800, 600, &leaves)?;
    gpu.reset_world(0);
    s = scene();
    s.enemies.spawn([170.0, 159.0]);
    s.blast(170.0, 170.0, 32.0);
    ensure!(
        s.enemies.entities[0].shattered,
        "explosion leaves whole Kikimora sprite"
    );
    ensure!(s.blood_trails.len() >= 4, "missing physical sprite pieces");
    let mut blood = Vec::new();
    for tick in 1..=3 {
        s.blood_trails
            .step(&s.physics, &mut blood, s.camera, tick, 1.0 / 60.0);
    }
    ensure!(
        blood.len() >= s.blood_trails.len(),
        "not every piece emits blood"
    );
    s.sparks.extend(blood);
    s.free_camera = true;
    for _ in 0..12 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [330.0, 120.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
    }
    let exploded = capture::read_frame(&mut gpu, &mut s, [330.0, 120.0])?;
    capture::write_ppm("/tmp/strata-kikimora-pieces.ppm", 800, 600, &exploded)?;
    println!(
        "GPU LESHY PASS: {count} source pixels · 28x40 frames · mirror · lighting · foreground · physical leaves · Kikimora sprite pieces with blood trails"
    );
    Ok(())
}

pub fn run_fox() -> Result<()> {
    use strata_native::kikimora::Kind;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let empty = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    s.enemies.spawn_kind(Kind::Fox, [170.0, 172.0]);
    let day = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    let count = changed(&empty, &day);
    ensure!(count > 60, "fox sprite absent: {count}");
    s.enemies.entities[0].facing_right = true;
    let right = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(changed(&day, &right) > 35, "fox does not mirror");
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(changed(&night, &right) > 50, "fox ignores lighting");
    s.night = false;
    s.physics
        .make_outcrop(
            Raster {
                width: 60,
                height: 72,
                origin: [140, 108],
                cells: vec![2; 4320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let hidden = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    s.enemies.entities.clear();
    let cover = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(hidden == cover, "fox draws through foreground");
    gpu.reset_world(0);
    s = scene();
    for (i, mode) in [Mode::Walk, Mode::Idle, Mode::Rest, Mode::Dead]
        .into_iter()
        .enumerate()
    {
        s.enemies
            .spawn_kind(Kind::Fox, [100.0 + i as f32 * 75.0, 172.0]);
        let e = s.enemies.entities.last_mut().unwrap();
        e.mode = mode;
        e.mode_age = 0.8;
        e.facing_right = true;
        if mode == Mode::Dead {
            e.health = 0.0;
        }
    }
    let gallery = capture::read_frame(&mut gpu, &mut s, [360.0, 120.0])?;
    capture::write_ppm("/tmp/strata-fox.ppm", 800, 600, &gallery)?;
    gpu.reset_world(0);
    s = scene();
    s.teleport(100.0, 161.0);
    s.camera = [0.0; 2];
    s.enemies.spawn_kind(Kind::Fox, [145.0, 172.0]);
    let hp = s.hp;
    for _ in 0..20 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
    }
    ensure!(
        s.enemies.entities[0].position[0] > 158.0 && s.hp == hp,
        "fox must flee without hurting player"
    );
    gpu.reset_world(0);
    s = scene();
    s.enemies.spawn_kind(Kind::Fox, [170.0, 172.0]);
    s.blast(170.0, 180.0, 32.0);
    ensure!(
        s.enemies.entities[0].shattered && s.blood_trails.len() >= 4,
        "fox did not break into sprite pieces"
    );
    s.free_camera = true;
    for _ in 0..12 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
    }
    let burst = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    capture::write_ppm("/tmp/strata-fox-pieces.ppm", 800, 600, &burst)?;
    println!(
        "GPU FOX PASS: {count} source pixels · 22x14 frames · mirror · lighting · foreground · peaceful escape · physical explosion pieces"
    );
    Ok(())
}

pub fn run_poludnitsa() -> Result<()> {
    use strata_native::kikimora::Kind;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    let mut s = scene();
    let empty = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    s.enemies.spawn_kind(Kind::Poludnitsa, [170.0, 150.0]);
    let day = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    let count = changed(&empty, &day);
    ensure!(count > 300, "Poludnitsa sprite absent: {count}");
    s.enemies.entities[0].facing_right = true;
    let mirrored = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(changed(&day, &mirrored) > 80, "Poludnitsa does not mirror");
    s.night = true;
    let night = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(
        changed(&night, &mirrored) > 150,
        "Poludnitsa ignores lighting"
    );
    s.night = false;
    s.physics
        .make_outcrop(
            Raster {
                width: 60,
                height: 80,
                origin: [140, 100],
                cells: vec![2; 4800],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Foreground,
            true,
        )
        .unwrap();
    let hidden = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    s.enemies.entities.clear();
    let cover = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    ensure!(hidden == cover, "Poludnitsa draws through foreground");
    gpu.reset_world(0);
    s = scene();
    for (i, mode) in [Mode::Walk, Mode::Idle, Mode::Attack, Mode::Dead]
        .into_iter()
        .enumerate()
    {
        s.enemies
            .spawn_kind(Kind::Poludnitsa, [100.0 + i as f32 * 75.0, 150.0]);
        let e = s.enemies.entities.last_mut().unwrap();
        e.mode = mode;
        e.mode_age = if mode == Mode::Dead { 1.0 } else { 0.2 };
        e.facing_right = true;
        if mode == Mode::Dead {
            e.health = 0.0;
        }
    }
    let gallery = capture::read_frame(&mut gpu, &mut s, [360.0, 120.0])?;
    capture::write_ppm("/tmp/strata-poludnitsa.ppm", 800, 600, &gallery)?;
    gpu.reset_world(0);
    s = scene();
    s.teleport(100.0, 161.0);
    s.camera = [0.0; 2];
    s.enemies.spawn_kind(Kind::Poludnitsa, [150.0, 150.0]);
    let hp = s.hp;
    let mut leap = false;
    for n in 0..60 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
        leap |= s.enemies.entities[0].position[1] < 140.0;
        if n == 23 {
            let strike = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
            capture::write_ppm("/tmp/strata-poludnitsa-lunge.ppm", 800, 600, &strike)?;
        }
    }
    ensure!(
        leap && s.hp == hp - 16.0,
        "sickle leap must land one hit: hp {} -> {}",
        hp,
        s.hp
    );
    gpu.reset_world(0);
    s = scene();
    s.enemies.spawn_kind(Kind::Poludnitsa, [170.0, 150.0]);
    s.blast(170.0, 170.0, 32.0);
    s.free_camera = true;
    let pieces = s.blood_trails.len();
    ensure!(
        s.enemies.entities[0].shattered && pieces >= 4,
        "missing Poludnitsa pieces"
    );
    ensure!(
        s.fire.saved_sites().len() >= pieces,
        "pieces did not ignite"
    );
    for _ in 0..24 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [350.0, 120.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
    }
    ensure!(
        s.fire.sources.iter().any(|f| f.position[3] > 0.0),
        "no fire from burning pieces"
    );
    let burning = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    capture::write_ppm(
        "/tmp/strata-poludnitsa-burning-pieces.ppm",
        800,
        600,
        &burning,
    )?;
    gpu.environment.gas.reset(&gpu.device, &gpu.queue, s.tick);
    let without_gas = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
    let flame = burning
        .as_chunks::<3>()
        .0
        .iter()
        .zip(without_gas.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a != b && a[0] > 150 && a[0] as u16 > a[2] as u16 * 2)
        .count();
    ensure!(flame > 10, "GPU flames absent from burning pieces: {flame}");
    println!(
        "GPU POLUDNITSA PASS: {count} source pixels · 28x40 frames · mirror · light · foreground · leaping sickle strike · burning physical pieces ({flame} flame pixels)"
    );
    Ok(())
}

pub fn run_wildlife() -> Result<()> {
    use strata_native::kikimora::Kind;
    let mut gpu = pollster::block_on(Renderer::new(None))?;
    for (kind, top, min_pixels) in [
        (Kind::Hare, 171.0, 25),
        (Kind::Wolf, 168.0, 120),
        (Kind::Raven, 160.0, 25),
        (Kind::Magpie, 160.0, 25),
    ] {
        gpu.reset_world(0);
        let mut s = scene();
        let base = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        s.enemies.spawn_kind(kind, [170.0, top]);
        if kind.bird() {
            s.enemies.entities[0].mode = Mode::Rest;
        }
        let day = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        let count = changed(&base, &day);
        ensure!(
            count > min_pixels,
            "wildlife sprite absent: {kind:?} {count}"
        );
        s.enemies.entities[0].facing_right = true;
        let mirrored = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        ensure!(
            changed(&day, &mirrored) > 20,
            "wildlife does not mirror: {kind:?}"
        );
        s.night = true;
        let night = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        ensure!(
            changed(&night, &mirrored) > 20,
            "wildlife ignores light: {kind:?}"
        );
        s.night = false;
        s.physics
            .make_outcrop(
                Raster {
                    width: 60,
                    height: 80,
                    origin: [140, 100],
                    cells: vec![2; 4800],
                    colors: Vec::new(),
                    trunk: Vec::new(),
                },
                RockPlane::Foreground,
                true,
            )
            .unwrap();
        let hidden = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        s.enemies.entities.clear();
        let cover = capture::read_frame(&mut gpu, &mut s, [350.0, 120.0])?;
        ensure!(
            hidden == cover,
            "wildlife draws through foreground: {kind:?}"
        );
    }
    gpu.reset_world(0);
    let mut s = scene();
    s.enemies.spawn_kind(Kind::Hare, [100.0, 171.0]);
    s.enemies.spawn_kind(Kind::Wolf, [190.0, 168.0]);
    s.enemies.spawn_kind(Kind::Raven, [280.0, 130.0]);
    s.enemies.entities[2].mode = Mode::Walk;
    s.enemies.spawn_kind(Kind::Raven, [350.0, 166.0]);
    s.enemies.entities[3].mode = Mode::Rest;
    s.enemies.spawn_kind(Kind::Magpie, [315.0, 130.0]);
    let gallery = capture::read_frame(&mut gpu, &mut s, [380.0, 110.0])?;
    capture::write_ppm("/tmp/strata-wildlife.ppm", 800, 600, &gallery)?;
    gpu.reset_world(0);
    s = scene();
    s.teleport(100.0, 161.0);
    s.camera = [0.0; 2];
    s.enemies.spawn_kind(Kind::Hare, [160.0, 171.0]);
    for x in [220.0, 252.0, 284.0] {
        s.enemies.spawn_kind(Kind::Wolf, [x, 168.0]);
        s.enemies.entities.last_mut().unwrap().pack = 7;
    }
    s.physics
        .make_outcrop(
            Raster {
                width: 32,
                height: 10,
                origin: [330, 170],
                cells: vec![2; 320],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Actor,
            true,
        )
        .unwrap();
    s.enemies.spawn_kind(Kind::Raven, [346.0, 145.0]);
    let mut hopped = false;
    let mut wolf_leap = false;
    let mut landed = false;
    for _ in 0..180 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [380.0, 110.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
        let was_leaping = wolf_leap;
        hopped |= s.enemies.entities[0].position[1] < 160.0;
        wolf_leap |= s
            .enemies
            .entities
            .iter()
            .any(|e| e.kind == Kind::Wolf && e.lunge_launched && e.position[1] < 160.0);
        landed |= s
            .enemies
            .entities
            .iter()
            .any(|e| e.kind == Kind::Raven && e.flight.as_ref().is_some_and(|f| f.landed));
        if !was_leaping && wolf_leap {
            let action = capture::read_frame(&mut gpu, &mut s, [380.0, 110.0])?;
            capture::write_ppm("/tmp/strata-wildlife-action.ppm", 800, 600, &action)?;
        }
    }
    ensure!(hopped && wolf_leap, "missing real rabbit hop or pack leap");
    ensure!(s.hp < 100.0, "pack never lands a bite on the player");
    // Test landing separately from the moving pack, which can physically disturb the perch.
    gpu.reset_world(0);
    s = scene();
    s.free_camera = true;
    s.physics
        .make_outcrop(
            Raster {
                width: 24,
                height: 8,
                origin: [170, 172],
                cells: vec![2; 192],
                colors: Vec::new(),
                trunk: Vec::new(),
            },
            RockPlane::Actor,
            true,
        )
        .unwrap();
    s.enemies.spawn_kind(Kind::Raven, [182.0, 145.0]);
    for _ in 0..210 {
        while !gpu.environment_ready(&mut s)? {
            gpu.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
        }
        s.step(&Default::default(), [350.0, 110.0], 1.0 / 60.0);
        gpu.advance_environment(&mut s)?;
        landed |= s.enemies.entities[0]
            .flight
            .as_ref()
            .is_some_and(|f| f.landed);
    }
    ensure!(landed, "raven never perches");
    let perched = capture::read_frame(&mut gpu, &mut s, [350.0, 110.0])?;
    capture::write_ppm("/tmp/strata-raven-perched.ppm", 800, 600, &perched)?;
    gpu.reset_world(0);
    s = scene();
    let raster = strata_native::vegetation::tree_raster_variant(
        230,
        180,
        145,
        137,
        strata_native::vegetation::TreeShape::Forked,
        false,
    );
    s.physics.make_tree(raster, [230.0, 180.0], false).unwrap();
    let perch = strata_native::raven::choose_perch(&s.world, &s.physics, [175.0, 65.0], None)
        .ok_or_else(|| anyhow::anyhow!("no real crown perch"))?;
    ensure!(
        matches!(perch, strata_native::raven::Perch::Canopy { .. }),
        "raven ignores real foliage"
    );
    let point = perch.point(&s.world, &s.physics).unwrap();
    s.enemies
        .spawn_kind(Kind::Raven, [point[0], point[1] - 6.2]);
    s.enemies.entities[0].flight.as_mut().unwrap().perch = Some(perch);
    s.enemies
        .before_physics(&s.world, &mut s.physics, None, [0.0; 2], 1, 1.0 / 60.0);
    ensure!(
        s.enemies.entities[0].flight.as_ref().unwrap().landed,
        "missed canopy landing"
    );
    let concealed = capture::read_frame(&mut gpu, &mut s, [350.0, 110.0])?;
    capture::write_ppm("/tmp/strata-raven-canopy.ppm", 800, 600, &concealed)?;
    let bird = s.enemies.entities.pop().unwrap();
    let empty = capture::read_frame(&mut gpu, &mut s, [350.0, 110.0])?;
    ensure!(
        empty == concealed,
        "perched bird should be concealed by canopy"
    );
    s.enemies.entities.push(bird);
    s.player.x = point[0] - 8.0;
    s.enemies.before_physics(
        &s.world,
        &mut s.physics,
        Some(&s.player),
        [0.0; 2],
        2,
        1.0 / 60.0,
    );
    ensure!(
        s.enemies.entities[0].opacity() == 1.0,
        "bird failed to emerge"
    );
    ensure!(
        !s.physics.released_pixels.is_empty(),
        "no leaves on canopy departure"
    );
    for tick in 3..22 {
        s.enemies
            .before_physics(&s.world, &mut s.physics, None, [0.0; 2], tick, 1.0 / 60.0);
        s.physics.step_skeletons([0.0; 2], tick, 0.0, &[]);
        s.physics.step(
            &s.world,
            &mut s.player,
            PhysicsStep {
                camera: [0.0; 2],
                direction: 0.0,
                jump: false,
                free_camera: true,
                tick,
                dt: 1.0 / 60.0,
            },
        );
        s.enemies
            .after_physics(&s.world, &s.physics, None, [0.0; 2], tick);
    }
    s.physics.flush_debris(&mut s.grains, 22, 137);
    let emerging = capture::read_frame(&mut gpu, &mut s, [350.0, 110.0])?;
    capture::write_ppm("/tmp/strata-raven-emerging.ppm", 800, 600, &emerging)?;
    println!(
        "GPU WILDLIFE PASS: supplied hare/wolf/raven-perched/magpie atlases · mirror · light · foreground · hopping hare · cooperative leaping wolves · raven landing · hidden canopy perch · rustling departure"
    );
    Ok(())
}
