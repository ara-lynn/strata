//! Live ownership/settling/checkpoint tests through the real Simulation + Renderer.
use crate::renderer::Renderer;
use anyhow::{Result, ensure};
use strata_native::{
    physics::Physics,
    save::Snapshot,
    simulation::{Grain, Input, Simulation},
};
pub(super) fn count(s: &Simulation) -> usize {
    s.world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m == 4).count())
        .sum::<usize>()
        + s.grains.iter().filter(|g| g.mat == 4).count()
        + s.gpu_grains.leases.values().filter(|g| g.mat == 4).count()
        + s.physics
            .debris_store
            .grains
            .values()
            .map(|gs| gs.iter().filter(|g| g.mat == 4).count())
            .sum::<usize>()
}
pub(super) fn setup() -> Simulation {
    let mut s = Simulation::new(137);
    s.physics = Physics::new(20.0, 80.0);
    s.teleport(20.0, 80.0);
    s.world.chunks.clear();
    s.world.structural_changes.clear();
    for cy in 0..5 {
        for cx in 0..6 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            c.modified = true;
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 256..272 {
        for x in 0..768 {
            s.world.set(x, y, 2);
        }
    }
    s.world.structural_changes.clear();
    s.camera = [0.0, 64.0];
    s.free_camera = true;
    s.weather.enabled = false;
    s.wind = 0.0;
    s.grains.clear();
    s.gpu_grains.enabled = true;
    s
}
pub(super) fn wait(g: &mut Renderer, s: &mut Simulation) -> Result<()> {
    g.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(30)),
    })?;
    g.environment.collect(&g.device, s)
}
pub(super) fn steps(g: &mut Renderer, s: &mut Simulation, n: usize, wait_each: bool) -> Result<()> {
    for _ in 0..n {
        while !g.environment_ready(s)? {
            wait(g, s)?;
        }
        #[cfg(debug_assertions)]
        if s.tick == 20 {
            g.environment
                .grains
                .as_ref()
                .unwrap()
                .inject_readback_failure();
        }
        s.step(&Input::default(), [300.0, 200.0], 1.0 / 60.0);
        g.advance_environment(s)?;
        if wait_each {
            wait(g, s)?;
        }
    }
    Ok(())
}
pub(super) fn drain(g: &mut Renderer, s: &mut Simulation) -> Result<()> {
    g.environment.begin_checkpoint(&g.device, &g.queue, s);
    for _ in 0..20 {
        wait(g, s)?;
        if g.environment.checkpoint_ready(s) {
            return Ok(());
        }
    }
    anyhow::bail!("GPU particle checkpoint never completed")
}
fn add(s: &mut Simulation, n: usize) {
    for i in 0..n {
        s.grains.push(Grain {
            ember: 0.0,
            burning: 0.0,
            color: 0x789aab,
            seed: 1000 + i as u32,
            x: 80.5 + (i % 240) as f32 * 0.75,
            y: 150.5 - (i / 240) as f32 * 0.6,
            vx: 0.0,
            vy: 40.0,
            mat: 4,
        });
    }
}
pub fn run() -> Result<()> {
    let mut g = pollster::block_on(Renderer::new(None))?;
    let mut probe = setup();
    g.advance_environment(&mut probe)?;
    probe.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 55,
        x: 200.0,
        y: 200.0,
        vx: 1700.0,
        vy: -1800.0,
        mat: 4,
    });
    steps(&mut g, &mut probe, 1, true)?;
    let state = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        32,
    )?;
    let p: strata_native::engine::gpu_particles::Particle = bytemuck::pod_read_unaligned(&state);
    ensure!(
        p.motion[2] > 1600.0 && p.motion[3] < -1700.0,
        "GPU flight clipped upward/lateral blast velocity: {:?}",
        p.motion
    );
    let drag = strata_native::catalog::get().particle_motion_table()[4].air_drag;
    let expected_vx = 1700.0 * (-drag / 60.0).exp();
    ensure!(
        (p.motion[2] - expected_vx).abs() < 0.01,
        "GPU motion ignored catalog damping: vx={} expected={expected_vx}",
        p.motion[2]
    );
    probe
        .gpu_grains
        .blasts
        .push([p.motion[0] - 10.0, p.motion[1], 10.0, 140.0]);
    steps(&mut g, &mut probe, 1, true)?;
    let after = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        32,
    )?;
    let after: strata_native::engine::gpu_particles::Particle =
        bytemuck::pod_read_unaligned(&after);
    let response = strata_native::catalog::get().particle_blast_responses()[4];
    let expected = (p.motion[2] + (1.0 - 10.0 / 30.0) * 140.0 * response) * (-drag / 60.0).exp();
    ensure!(
        (after.motion[2] - expected).abs() < 0.01,
        "GPU impulse ignored material response {response}: vx={} expected={expected}",
        after.motion[2]
    );
    println!("GPU GAME MATERIAL BLAST PASS: actual GPU impulse uses loaded response {response}");
    drain(&mut g, &mut probe)?;
    println!(
        "GPU GAME MATERIAL DAMPING PASS: live GPU velocity agrees with the loaded material profile"
    );
    println!(
        "GPU GAME VELOCITY PASS: upward/lateral explosion speed is not clipped to falling terminal speed"
    );
    g.reset_world(0);
    // A real rigid collider is sampled from the GPU body mask, not CPU readback.
    let mut solid = setup();
    let id = solid
        .physics
        .spawn_custom(
            strata_native::physics::BodyKind::Crate,
            160.0,
            180.0,
            [24.0, 16.0],
        )
        .unwrap();
    let h = solid
        .physics
        .props
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .handle;
    solid.physics.scene.bodies[h].set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
    g.advance_environment(&mut solid)?;
    solid.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 55001,
        x: 160.0,
        y: 155.0,
        vx: 0.0,
        vy: 600.0,
        mat: 4,
    });
    steps(&mut g, &mut solid, 3, true)?;
    drain(&mut g, &mut solid)?;
    ensure!(
        solid.gpu_grains.returned > 0
            && solid.grains.iter().any(|p| p.seed == 55001 && p.y < 173.0),
        "GPU grain crossed a rigid crate"
    );
    println!("GPU GAME RIGID CONTACT PASS: a real crate stops GPU flight");
    g.reset_world(0);
    // GPU phase quantity may precede the CPU material atlas by feedback delay.
    let mut phase = setup();
    g.advance_environment(&mut phase)?;
    let x = 160i32;
    let y = 180i32;
    let slot = (y / 128 % 8) * 8 + x / 128 % 8;
    let index = slot * 16384 + (y % 128) * 128 + x % 128;
    g.queue.write_buffer(
        &g.environment.water.buffer,
        ((6 * 1048576 + index) * 4) as u64,
        bytemuck::bytes_of(&4096u32),
    );
    phase.grains.push(Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0,
        seed: 55002,
        x: 160.5,
        y: 155.0,
        vx: 0.0,
        vy: 600.0,
        mat: 4,
    });
    steps(&mut g, &mut phase, 4, true)?;
    // Static contacts now remain GPU-owned; inspect via the normal checkpoint.
    drain(&mut g, &mut phase)?;
    ensure!(
        phase.world.get(x, y) == Some(0)
            && phase.gpu_grains.returned > 0
            && phase.grains.iter().any(|p| p.seed == 55002 && p.y < 181.0),
        "GPU phase ice did not stop a grain before CPU atlas update"
    );
    println!(
        "GPU GAME PHASE CONTACT PASS: GPU-frozen cells stop flight before CPU material feedback"
    );
    static_contacts(&mut g)?;
    crate::gpu_boundary_checks::run(&mut g)?;
    crate::gpu_exclusion_checks::run(&mut g)?;
    crate::gpu_pair_checks::run(&mut g)?;
    crate::gpu_island_checks::run(&mut g)?;
    crate::gpu_chain_checks::run(&mut g)?;
    crate::gpu_cluster_checks::run(&mut g)?;
    crate::gpu_group_checks::run(&mut g)?;
    crate::gpu_path_checks::run(&mut g)?;
    crate::gpu_pinned_path_checks::run(&mut g)?;
    crate::gpu_cell_checks::run(&mut g)?;
    g.reset_world(0);
    let mut streamed = setup();
    g.advance_environment(&mut streamed)?;
    add(&mut streamed, 1);
    steps(&mut g, &mut streamed, 1, true)?;
    streamed.camera = [4000.0, 2000.0];
    steps(&mut g, &mut streamed, 5, true)?;
    let archived = streamed
        .physics
        .debris_store
        .grains
        .values()
        .flatten()
        .filter(|p| p.seed == 1000)
        .count();
    let on_cpu = streamed.grains.iter().filter(|p| p.seed == 1000).count();
    let on_gpu = streamed
        .gpu_grains
        .leases
        .values()
        .filter(|p| p.seed == 1000)
        .count();
    ensure!(
        archived == 1 && archived + on_cpu + on_gpu == 1,
        "camera streaming lost/duplicated the GPU grain"
    );
    drain(&mut g, &mut streamed)?;
    println!("GPU GAME STREAM PASS: leaving the active window preserves the grain in CPU archive");
    g.reset_world(0);
    let mut s = setup();
    g.advance_environment(&mut s)?;
    let n = 2048;
    add(&mut s, n);
    steps(&mut g, &mut s, 8, true)?;
    ensure!(
        !s.gpu_grains.leases.is_empty(),
        "no game grains were leased to GPU"
    );
    ensure!(count(&s) == n, "handoff changed material count");
    // The normal game draw packs GPU positions into its existing lit particle pass.
    let frame = crate::capture::read_frame(&mut g, &mut s, [300.0, 200.0])?;
    ensure!(!frame.is_empty(), "GPU native draw produced no frame");
    ensure!(
        Snapshot::capture(&s).is_err(),
        "save silently omitted GPU-owned particles"
    );
    drain(&mut g, &mut s)?;
    ensure!(
        s.gpu_grains.leases.is_empty() && count(&s) == n,
        "checkpoint lost particle material"
    );
    let after = crate::capture::read_frame(&mut g, &mut s, [300.0, 200.0])?;
    ensure!(
        frame == after,
        "GPU rendering differs from checkpointed CPU rendering"
    );
    drain(&mut g, &mut s)?;
    let state = Snapshot::capture(&s)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("gpu-grains.strata");
    state.write(&path)?;
    let mut restored = Snapshot::read(&path)?.restore()?;
    ensure!(
        count(&restored) == n,
        "disk round trip changed grains: {} != {n}",
        count(&restored)
    );
    println!(
        "GPU GAME OWNERSHIP PASS: {n} grains; GPU flight, native lit draw, explicit save guard, exact checkpoint and disk round trip"
    );
    // Compare fast readback availability with delayed collection: same fixed ticks.
    let snapshot = serde_json::to_vec(&Snapshot::capture(&restored)?)?;
    let mut results = Vec::new();
    for wait_each in [true, false] {
        let mut scene = serde_json::from_slice::<Snapshot>(&snapshot)?.restore()?;
        scene.gpu_grains.enabled = true;
        g.reset_world(scene.tick);
        g.advance_environment(&mut scene)?;
        steps(&mut g, &mut scene, 180, wait_each)?;
        drain(&mut g, &mut scene)?;
        ensure!(
            count(&scene) == n,
            "GPU flight/CPU settling changed quantity: {} != {n}",
            count(&scene)
        );
        #[cfg(debug_assertions)]
        ensure!(
            g.environment
                .warning
                .as_ref()
                .is_some_and(|w| w.contains("injected GPU particle")),
            "readback retry was not exercised"
        );
        ensure!(
            scene.gpu_grains.returned > 0,
            "GPU contacts never returned to CPU settling"
        );
        ensure!(
            scene.gpu_grains.settled > 0,
            "normal flight never reached GPU-selected deposition"
        );
        let cells: Vec<_> = scene
            .world
            .chunks
            .iter()
            .flat_map(|(&(cx, cy), c)| {
                c.cells
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| **m == 4)
                    .map(move |(i, _)| (cx * 128 + (i % 128) as i32, cy * 128 + (i / 128) as i32))
            })
            .collect();
        let mut cells = cells;
        cells.sort_unstable();
        let mut grains: Vec<_> = scene
            .grains
            .iter()
            .map(|g| {
                (
                    g.seed,
                    [g.x.to_bits(), g.y.to_bits(), g.vx.to_bits(), g.vy.to_bits()],
                )
            })
            .collect();
        grains.sort_unstable();
        results.push((cells, grains));
    }
    ensure!(
        results[0] == results[1],
        "GPU ownership depends on polling/render timing"
    );
    println!(
        "GPU GAME SETTLING PASS: exact {n} units through GPU contacts and confirmed world piles; early/late readback byte-identical"
    );
    // Repeated stale acceptance never duplicates material, even after slot reuse.
    restored.gpu_grains.enabled = true;
    g.reset_world(restored.tick);
    g.advance_environment(&mut restored)?;
    steps(&mut g, &mut restored, 3, false)?;
    restored.blast(170.0, 140.0, 18.0);
    steps(&mut g, &mut restored, 3, false)?;
    drain(&mut g, &mut restored)?;
    // Blast residue intentionally changes existing terrain; test identities/finite
    // motion separately from the already closed conservation test above.
    ensure!(
        restored
            .grains
            .iter()
            .all(|p| [p.x, p.y, p.vx, p.vy].iter().all(|v| v.is_finite())),
        "GPU blast produced invalid state"
    );
    println!("GPU GAME IMPULSE PASS: radial commands and final checkpoint remain finite");
    object_air(&mut g)?;
    Ok(())
}

fn static_contacts(g: &mut Renderer) -> Result<()> {
    use strata_native::engine::gpu_particles::Particle;
    g.reset_world(0);
    let mut slope = setup();
    slope.world.set(200, 242, 2);
    g.advance_environment(&mut slope)?;
    add(&mut slope, 1);
    let p = &mut slope.grains[0];
    p.x = 200.5;
    p.y = 241.5;
    p.vy = 60.0;
    let p = slope.grains.pop().unwrap();
    ensure!(
        slope.gpu_grains.enroll(p).is_ok(),
        "slope enrollment failed"
    );
    steps(g, &mut slope, 1, true)?;
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        32,
    )?;
    let p: Particle = bytemuck::pod_read_unaligned(&bytes);
    ensure!(
        p.meta[2] == 0 && p.motion[2].abs() > 1.0 && slope.gpu_grains.returned == 0,
        "static edge did not keep downhill motion on GPU: {p:?}"
    );
    drain(g, &mut slope)?;
    println!("GPU GAME SLIDE PASS: exposed edge yields on GPU without a CPU contact step");

    // Deliberately identical destinations: exactly one ticket may request a cell.
    g.reset_world(0);
    let mut conflict = setup();
    g.advance_environment(&mut conflict)?;
    add(&mut conflict, 64);
    for p in &mut conflict.grains {
        p.x = 200.5;
        p.y = 255.1;
        p.vy = 100.0;
    }
    // The game admission guard keeps near-surface CPU grains local. Enroll these
    // explicit test inputs to exercise arbitration independently of that guard.
    for p in std::mem::take(&mut conflict.grains) {
        ensure!(
            conflict.gpu_grains.enroll(p).is_ok(),
            "conflict enrollment failed"
        );
    }
    steps(g, &mut conflict, 1, true)?;
    g.advance_environment(&mut conflict)?;
    ensure!(
        conflict.gpu_grains.settled == 0 && conflict.world.get(200, 255) == Some(0),
        "frame synchronization committed deposition outside a fixed tick boundary"
    );
    let bytes = crate::capture::read_storage(
        &g.device,
        &g.queue,
        &g.environment.grains.as_ref().unwrap().backend.states,
        64 * 32,
    )?;
    let states: Vec<Particle> = bytes
        .as_chunks::<32>()
        .0
        .iter()
        .map(|bytes| bytemuck::pod_read_unaligned(bytes))
        .collect();
    let winners: Vec<_> = states.iter().filter(|p| p.meta[2] & 8 != 0).collect();
    ensure!(
        winners.len() == 1 && winners[0].meta[1] == states.iter().map(|p| p.meta[1]).min().unwrap(),
        "same-cell reservation did not choose the smallest ticket"
    );
    drain(g, &mut conflict)?;
    ensure!(
        conflict.gpu_grains.settled == 1
            && count(&conflict) == 64
            && conflict.world.get(200, 255) == Some(4)
            && conflict.grains.len() == 63,
        "deposition conflict lost/duplicated particles"
    );
    println!(
        "GPU GAME RESERVATION PASS: 64 contenders, one stable winner, exact 64 units after checkpoint"
    );

    for obstacle in [false, true] {
        g.reset_world(0);
        let mut stale = setup();
        g.advance_environment(&mut stale)?;
        add(&mut stale, 1);
        let mut p = stale.grains.pop().unwrap();
        p.x = 200.5;
        p.y = 255.1;
        p.vy = 100.0;
        ensure!(
            stale.gpu_grains.enroll(p).is_ok(),
            "stale enrollment failed"
        );
        steps(g, &mut stale, 1, true)?;
        if obstacle {
            stale.world.set(200, 255, 2);
        } else {
            stale.world.set(200, 256, 0);
        }
        drain(g, &mut stale)?;
        ensure!(
            stale.gpu_grains.settled == 0 && count(&stale) == 1 && stale.grains.len() == 1,
            "stale deposition did not retain the grain after world edit"
        );
    }
    println!(
        "GPU GAME TRANSACTION PASS: changed support/destination reject deposition without material loss"
    );
    Ok(())
}

fn object_air(g: &mut Renderer) -> Result<()> {
    let mut speeds = [0.0; 2];
    for (mode, speed) in [0.0, 520.0].into_iter().enumerate() {
        let mut s = setup();
        g.reset_world(0);
        s.physics
            .spawn(strata_native::physics::BodyKind::Crate, 260.0, 200.0)
            .unwrap();
        let h = s.physics.props[0].handle;
        s.physics.scene.bodies[h]
            .set_linvel(rapier2d::prelude::Vector::new(speed / 16.0, 0.0), true);
        g.advance_environment(&mut s)?;
        s.grains.push(Grain {
            x: 220.0,
            y: 200.0,
            vx: 0.0,
            vy: -20.0,
            mat: 3,
            color: 0,
            seed: 17,
            ember: 0.0,
            burning: 0.0,
        });
        steps(g, &mut s, 1, true)?;
        let bytes = crate::capture::read_storage(
            &g.device,
            &g.queue,
            &g.environment.grains.as_ref().unwrap().backend.states,
            32,
        )?;
        let grain: strata_native::engine::gpu_particles::Particle =
            bytemuck::pod_read_unaligned(&bytes);
        ensure!(
            grain.meta[1] != 0,
            "wind test particle was not leased to GPU"
        );
        speeds[mode] = grain.motion[2];
    }
    ensure!(
        speeds[1] > speeds[0] + 3.0,
        "GPU grains ignore object air: {speeds:?}"
    );
    println!(
        "GPU GAME OBJECT AIR PASS: loaded material response, real emitter, GPU grain velocity {speeds:?}"
    );
    Ok(())
}
