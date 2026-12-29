use strata_native::{
    engine::{gpu_particles::Particle, slot_pool::SlotPool},
    gpu_grains::Flights,
    simulation::Grain,
};
fn grain() -> Grain {
    Grain {
        ember: 0.0,
        burning: 0.0,
        color: 0x123456,
        seed: 123,
        x: 100.0,
        y: 90.0,
        vx: 40.0,
        vy: 60.0,
        mat: 4,
    }
}
#[test]
fn reused_slot_rejects_stale_events_and_preserves_count() {
    let mut pool = SlotPool::default();
    let a = pool.insert(10, 1).unwrap();
    assert_eq!(pool.len(), 1);
    assert_eq!(pool.take(a), Some(10));
    let b = pool.insert(20, 1).unwrap();
    assert_ne!(a, b);
    assert_eq!(SlotPool::<i32>::index(a), SlotPool::<i32>::index(b));
    assert_eq!(pool.take(a), None);
    assert_eq!(pool.get(b), Some(&20));
    assert_eq!(pool.len(), 1);
    assert_eq!(pool.take(b), Some(20));
    assert!(pool.is_empty());
}
#[test]
fn wrapped_generation_retires_instead_of_aliasing_an_old_ticket() {
    let mut pool = SlotPool::default();
    let first = pool.insert(0, 1).unwrap();
    pool.take(first);
    for i in 1..65535 {
        let ticket = pool.insert(i, 1).unwrap();
        assert_ne!(ticket, first);
        pool.take(ticket);
    }
    assert!(pool.insert(1, 1).is_err());
    assert!(pool.take(first).is_none());
}
#[test]
fn handoff_preserves_metadata_and_accepts_each_record_once() {
    let mut flights = Flights {
        enabled: true,
        region: Some([0.0, 0.0, 400.0, 300.0]),
        ..Default::default()
    };
    let g = grain();
    assert!(flights.eligible(&g));
    assert!(flights.enroll(g).is_ok());
    assert_eq!(flights.leases.len(), 1);
    let (ticket, mut p) = flights.spawns.pop().unwrap();
    p.motion = [120.0, 130.0, -20.0, 0.0];
    let g = flights.accept(p).unwrap();
    assert_eq!([g.x, g.y, g.vx, g.vy], p.motion);
    assert_eq!(g.color, 0x123456);
    assert_eq!(g.seed, 123);
    assert_eq!(g.mat, 4);
    assert!(flights.accept(p).is_none());
    assert!(flights.leases.is_empty());
    assert_eq!(flights.returned, 1);
    assert!(flights.enroll(grain()).is_ok());
    let stale = Particle {
        meta: [4, ticket, 0, 0],
        motion: [0.0; 4],
    };
    assert!(flights.accept(stale).is_none());
    assert_eq!(flights.leases.len(), 1);
}

#[test]
fn save_refuses_uncheckpointed_leases_and_late_impulses_are_applied_only_once() {
    use strata_native::{save::Snapshot, simulation::Simulation};
    let mut s = Simulation::new(137);
    assert!(s.gpu_grains.enroll(grain()).is_ok());
    assert!(
        Snapshot::capture(&s)
            .err()
            .is_some_and(|e| e.to_string().contains("GPU particle checkpoint"))
    );
    let (_, p) = s.gpu_grains.spawns.pop().unwrap();
    let mut g = s.gpu_grains.accept(p).unwrap();
    s.gpu_grains.history.push((10, [90.0, 90.0, 10.0, 140.0]));
    s.gpu_grains.history.push((11, [90.0, 90.0, 10.0, 140.0]));
    let vx = g.vx;
    s.gpu_grains.late_impulses(&mut g, 10);
    let expected = (1.0 - 10.0 / 30.0) * 140.0 * strata_native::gpu_grains::blast_response(4);
    assert!((g.vx - vx - expected).abs() < 0.0001);
    assert!(s.gpu_grains.accept(p).is_none());
    s.grains.push(g);
    assert!(Snapshot::capture(&s).is_ok());
}

#[test]
fn gpu_deposition_confirms_current_empty_cell_and_support_across_chunks() {
    let mut s = deposition_scene();
    for x in 124..=132 {
        for y in 90..=94 {
            s.world.set(x, y, 0);
        }
    }
    for x in 124..=132 {
        s.world.set(x, 93, 2);
    }
    let mut g = grain();
    g.x = 127.5;
    g.y = 92.5;
    g.vx = 0.0;
    g.vy = 0.0;
    assert!(s.commit_gpu_deposit(&g));
    assert!(
        !s.commit_gpu_deposit(&g),
        "duplicate request overwrote material"
    );
    g.x = 128.5;
    assert!(s.commit_gpu_deposit(&g), "seam changed deposition rule");
    g.x = 129.5;
    s.world.set(129, 92, 2);
    assert!(
        !s.commit_gpu_deposit(&g),
        "occupied destination was replaced"
    );
    assert_eq!(s.world.get(129, 92), Some(2));
    g.x = 130.5;
    s.world.set(130, 93, 0);
    assert!(
        !s.commit_gpu_deposit(&g),
        "removed support left a floating pixel"
    );
    assert_eq!(s.world.get(130, 92), Some(0));
}

#[test]
fn gpu_deposition_rejects_moved_bodies_and_unstable_edges() {
    use strata_native::physics::BodyKind;
    let mut s = deposition_scene();
    for x in 90..=110 {
        for y in 80..=100 {
            s.world.set(x, y, 0);
        }
    }
    let mut g = grain();
    g.x = 100.5;
    g.y = 90.5;
    g.vx = 0.0;
    g.vy = 0.0;
    s.world.set(100, 91, 2);
    assert!(
        !s.commit_gpu_deposit(&g),
        "exposed narrow column was accepted"
    );
    for x in 90..=110 {
        s.world.set(x, 91, 2);
    }
    s.physics
        .spawn_custom(BodyKind::Crate, 100.5, 90.5, [8.0, 8.0])
        .unwrap();
    assert!(!s.commit_gpu_deposit(&g), "new body overlap was ignored");
    assert_eq!(s.world.get(100, 90), Some(0));
}

fn deposition_scene() -> strata_native::simulation::Simulation {
    let mut s = strata_native::simulation::Simulation::new(137);
    s.camera = [0.0, 64.0];
    s.physics = strata_native::physics::Physics::new(20.0, 20.0);
    for cx in 0..2 {
        let mut c = s.world.terrain.generate(cx, 0);
        c.cells.fill(0);
        c.water.fill(0.0);
        c.anchors.fill(0);
        c.modified = true;
        s.world.chunks.insert((cx, 0), c);
    }
    s
}

fn cell_event(x: i32, y: i32, kind: u32, side: i32) -> Particle {
    Particle {
        motion: [x as f32, y as f32, side as f32, 0.0],
        meta: [4, 1, kind, 0],
    }
}
#[test]
fn gpu_cell_release_is_exact_once_and_never_replaces_edited_source() {
    let mut s = deposition_scene();
    s.world.set(127, 90, 4);
    s.world.set(128, 90, 4);
    s.confirm_gpu_cell(cell_event(127, 90, 1, 0));
    assert_eq!(s.world.get(127, 90), Some(0));
    assert_eq!(s.gpu_grains.leases.len(), 1);
    assert_eq!(
        s.gpu_grains.spawns[0].1.meta[2], 0,
        "cell-born grains must receive the next weapon impulse"
    );
    s.confirm_gpu_cell(cell_event(127, 90, 1, 0));
    assert_eq!(
        s.gpu_grains.leases.len(),
        1,
        "duplicate proposal created another grain"
    );
    s.world.set(128, 90, 2);
    s.confirm_gpu_cell(cell_event(128, 90, 1, 0));
    assert_eq!(s.world.get(128, 90), Some(2));
    assert_eq!(s.gpu_grains.leases.len(), 1);
}
#[test]
fn gpu_cell_shift_confirms_empty_destination_and_preserves_both_sources() {
    let mut s = deposition_scene();
    for x in [100, 102] {
        s.world.set(x, 90, 4);
        s.world.set(x, 91, 2);
    }
    s.confirm_gpu_cell(cell_event(100, 90, 3, 1));
    s.confirm_gpu_cell(cell_event(102, 90, 3, -1));
    assert_eq!(s.world.get(100, 90), Some(0));
    assert_eq!(s.world.get(101, 91), Some(4));
    assert_eq!(s.world.get(102, 90), Some(4));
    assert_eq!(s.gpu_grains.cells.moved, 1);
}
#[test]
fn gpu_cell_release_leaves_source_intact_when_particle_capacity_is_full() {
    let mut s = deposition_scene();
    s.world.set(100, 90, 4);
    for _ in 0..strata_native::gpu_grains::CAPACITY {
        assert!(s.gpu_grains.enroll(grain()).is_ok());
    }
    s.confirm_gpu_cell(cell_event(100, 90, 1, 0));
    assert_eq!(s.world.get(100, 90), Some(4));
    assert_eq!(s.gpu_grains.cells.released, 0);
    assert_eq!(
        s.gpu_grains.leases.len(),
        strata_native::gpu_grains::CAPACITY
    );
}
#[test]
fn gpu_cell_release_observes_editor_body_moves_before_rapier_steps() {
    use strata_native::physics::{BodyKind, PX};
    let mut s = deposition_scene();
    s.world.set(100, 90, 4);
    let id = s
        .physics
        .spawn_custom(BodyKind::Crate, 200.0, 20.0, [8.0, 8.0])
        .unwrap();
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h]
        .set_translation(rapier2d::prelude::Vector::new(100.0 / PX, 90.0 / PX), true);
    s.confirm_gpu_cell(cell_event(100, 90, 1, 0));
    assert_eq!(s.world.get(100, 90), Some(4));
    assert!(s.gpu_grains.leases.is_empty());
}

#[test]
fn gpu_cell_release_does_not_advance_a_source_after_camera_departure() {
    let mut s = deposition_scene();
    s.world.set(100, 90, 4);
    s.camera = [4000.0, 2000.0];
    s.confirm_gpu_cell(cell_event(100, 90, 1, 0));
    assert_eq!(s.world.get(100, 90), Some(4));
    assert!(s.gpu_grains.leases.is_empty());
}
