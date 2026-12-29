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
