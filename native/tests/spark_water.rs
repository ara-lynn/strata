use strata_native::{
    engine::liquid_contact::segment_filled_cell, particle_contacts::ParticleIndex,
    physics::Physics, spark_physics, spark_water::SparkWater, weapons::Spark, world::World,
};
fn water(gpu: bool) -> World {
    let mut w = World::new(137);
    for y in 0..3 {
        for x in 0..3 {
            let mut c = w.terrain.generate(x, y);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.water_on_gpu = gpu;
            for yy in 0..128 {
                if y * 128 + yy == 100 {
                    for xx in 0..128 {
                        c.water[(yy * 128 + xx) as usize] = 1.0;
                    }
                }
            }
            w.chunks.insert((x, y), c);
        }
    }
    w
}
fn spark() -> Spark {
    Spark {
        water_id: 0,
        x: 80.5,
        y: 97.0,
        vx: 0.0,
        vy: 700.0,
        life: 1.0,
        kind: 49,
    }
}
#[test]
fn contact_tests_the_filled_part_and_sweeps_thin_layers() {
    assert!(segment_filled_cell([0.5, -1.0], [0.5, 2.0], [0, 0], 0.1));
    assert!(!segment_filled_cell([-1.0, 0.5], [2.0, 0.5], [0, 0], 0.1));
    assert!(segment_filled_cell([-1.0, 0.95], [2.0, 0.95], [0, 0], 0.1));
    let w = water(false);
    let p = Physics::new(0.0, 0.0);
    let index = ParticleIndex::default();
    let mut s = spark();
    let mut contact = SparkWater::default();
    contact.begin(std::slice::from_mut(&mut s));
    spark_physics::step_with_water(
        &mut s,
        &w,
        &index.contacts(&p),
        0.0,
        1.0 / 60.0,
        &mut contact,
    );
    assert_eq!(s.life, 0.0);
    assert!(contact.probes.is_empty());
}
#[test]
fn gpu_water_does_not_read_stale_cpu_floats_and_feedback_follows_identity() {
    let mut w = water(true);
    let mut contacts = SparkWater::default();
    let mut list = vec![spark(), spark()];
    contacts.begin(&mut list);
    let id = list[0].water_id;
    assert_ne!(id, list[1].water_id);
    assert!(!contacts.segment(&w, id, [80.5, 97.0], [80.5, 109.0]));
    assert_eq!(contacts.probes.len(), 1);
    // Even wildly stale nonzero CPU water cannot extinguish GPU-owned sparks.
    for c in w.chunks.values_mut() {
        c.water.fill(8.0);
    }
    assert!(!contacts.segment(&w, id, [81.0, 30.0], [81.0, 40.0]));
    list.swap(0, 1);
    contacts.accept(id, true);
    contacts.begin(&mut list);
    assert_eq!(list.iter().find(|s| s.water_id == id).unwrap().life, 0.0);
    assert!(list.iter().find(|s| s.water_id != id).unwrap().life > 0.0);
}
#[test]
fn negative_path_deltas_and_probe_budget_are_bounded() {
    let w = water(true);
    let mut contacts = SparkWater::default();
    let mut s = spark();
    contacts.begin(std::slice::from_mut(&mut s));
    contacts.segment(&w, s.water_id, [100.5, 110.0], [80.25, 99.75]);
    let q = contacts.probes[0];
    let packed = q[3] as u32;
    let dx = ((packed >> 8) & 4095) as i32;
    let dy = ((packed >> 20) & 4095) as i32;
    assert_eq!(q[3] & 255, 7);
    assert_eq!(dx - 4096, -81);
    assert_eq!(dy - 4096, -41);
    for _ in 0..9000 {
        contacts.segment(&w, s.water_id, [100.0, 90.0], [100.0, 110.0]);
    }
    assert_eq!(
        contacts.probes.len(),
        strata_native::spark_water::MAX_PROBES
    );
    contacts.begin(&mut []);
    assert!(contacts.probes.is_empty());
}
