use strata_native::{
    physics::Physics,
    snow::{Flake, Snow},
    water_contacts::{Melt, WaterContacts, decode_fill, encode_fill, queue_melt},
    world::World,
};
fn arena() -> (World, Physics) {
    let mut w = World::new(137);
    w.chunks.clear();
    for cy in 0..2 {
        for cx in 0..3 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.water.fill(0.0);
            c.anchors.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 0..384 {
        w.set(x, 180, 2);
    }
    (w, Physics::new(20.0, 140.0))
}
fn wet(w: &mut World, x: i32, y: i32, v: f32) {
    let (k, i) = World::location(x, y);
    w.chunks.get_mut(&k).unwrap().water[i] = v;
}
#[test]
fn contact_encoding_is_conservative_and_precise_at_the_surface() {
    for i in 0..=32768 {
        let v = i as f32 / 4096.0;
        let q = decode_fill(encode_fill(v));
        assert!(q >= v);
        assert!(q - v <= if v <= 1.0 { 1.0 / 24.0 + 0.00001 } else { 1.0 });
    }
}
#[test]
fn shoreline_guard_preserves_escape_and_solid_bridges() {
    let (mut w, p) = arena();
    let mut c = WaterContacts::default();
    assert!(c.safe_step(&w, &p, [80.0, 159.0], [5.0, 21.0], 8.0, 1));
    for y in 170..180 {
        for x in 90..110 {
            wet(&mut w, x, y, 1.0);
        }
    }
    assert!(!c.safe_step(&w, &p, [80.0, 159.0], [5.0, 21.0], 8.0, 1));
    assert!(c.safe_step(&w, &p, [95.0, 159.0], [5.0, 21.0], -8.0, 1));
    for x in 89..111 {
        w.set(x, 169, 2);
    }
    assert!(c.safe_step(&w, &p, [80.0, 148.0], [5.0, 21.0], 8.0, 1));
}
#[test]
fn gpu_owned_checkpoint_is_never_used_and_requests_are_deduplicated() {
    let (mut w, _) = arena();
    let mut c = WaterContacts::default();
    c.begin(10);
    w.chunks.get_mut(&(0, 0)).unwrap().water_on_gpu = true;
    wet(&mut w, 30, 30, 1.0);
    assert_eq!(c.sample(&w, [30, 30], 10), None);
    assert_eq!(c.sample(&w, [31, 31], 10), None);
    assert_eq!(c.probes.len(), 1);
    let mut p = strata_native::engine::contact_patch::Packet::default();
    p.set(10, Some(24));
    c.accept([28, 28], 10, p.0);
    assert_eq!(c.sample(&w, [30, 30], 12), Some(1.0));
    assert_eq!(c.sample(&w, [31, 31], 12), None);
    assert_eq!(c.sample(&w, [30, 30], 17), None);
    c.set_gpu_possible(false);
    assert_eq!(c.sample(&w, [30, 30], 17), Some(0.0));
}
#[test]
fn melt_is_volume_accounted_and_deferred_when_the_queue_is_full() {
    let (mut w, _) = arena();
    wet(&mut w, 90, 170, 0.5);
    let mut c = WaterContacts::default();
    let mut pours = vec![];
    assert_eq!(c.melt_point(&w, [90.5, 170.2], 1, &mut pours), Melt::Dry);
    assert_eq!(c.melt_point(&w, [90.5, 170.8], 1, &mut pours), Melt::Melted);
    assert_eq!(pours, vec![[90, 170, 0, 256]]);
    assert!(queue_melt(&mut pours, [90, 170]));
    assert_eq!(pours[0][3], 512);
    pours.resize(64, [1, 1, 0, 512]);
    assert_eq!(
        c.melt_point(&w, [90.5, 170.8], 1, &mut pours),
        Melt::Pending
    );
    wet(&mut w, 91, 170, 8.0);
    assert_eq!(
        c.melt_point(&w, [91.5, 170.8], 1, &mut vec![]),
        Melt::Pending
    );
}
#[test]
fn a_falling_flake_melts_and_does_not_deposit_in_a_pool() {
    let (mut w, p) = arena();
    for y in 170..180 {
        wet(&mut w, 90, y, 1.0);
    }
    let mut snow = Snow::default();
    snow.enabled = false;
    snow.flakes.push(Flake {
        x: 90.5,
        y: 169.7,
        vx: 0.0,
        vy: 36.0,
        seed: 1,
        life: 10.0,
        heat_grace: 0.0,
    });
    let mut pours = vec![];
    snow.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut pours);
    assert!(snow.flakes.is_empty());
    assert_eq!(pours.iter().map(|v| v[3]).sum::<i32>(), 256);
    assert_eq!(w.get(90, 179), Some(0));
}

#[test]
fn melt_contact_defers_a_flake_without_creating_snow_underwater() {
    let (mut w, p) = arena();
    wet(&mut w, 90, 170, 1.0);
    let mut snow = Snow::default();
    snow.enabled = false;
    snow.flakes.push(Flake {
        x: 90.5,
        y: 169.7,
        vx: 0.0,
        vy: 36.0,
        seed: 1,
        life: 10.0,
        heat_grace: 0.0,
    });
    let mut pours = vec![[0, 0, 0, 512]; 64];
    snow.step(&mut w, &p, [0.0; 2], 1, 0.0, &[], &mut pours);
    assert_eq!(snow.flakes.len(), 1);
    assert!(snow.flakes[0].y < 170.0);
    pours.clear();
    snow.step(&mut w, &p, [0.0; 2], 2, 0.0, &[], &mut pours);
    assert!(snow.flakes.is_empty());
    assert_eq!(pours.iter().map(|v| v[3]).sum::<i32>(), 256);
}

#[test]
fn unknown_navigation_prefetches_the_whole_corridor_in_one_tick() {
    let (mut w, p) = arena();
    for c in w.chunks.values_mut() {
        c.water_on_gpu = true;
    }
    let mut c = WaterContacts::default();
    c.begin(1);
    c.set_gpu_possible(true);
    assert!(!c.safe_step(&w, &p, [80.0, 100.0], [5.0, 21.0], 8.0, 1));
    assert!(c.probes.len() > 4 && c.probes.len() < 64);
    let mut packet = strata_native::engine::contact_patch::Packet::default();
    for i in 0..16 {
        packet.set(i, Some(0));
    }
    for probe in c.probes.clone() {
        c.accept([probe[0], probe[1]], 1, packet.0);
    }
    c.begin(3);
    assert!(c.safe_step(&w, &p, [80.0, 100.0], [5.0, 21.0], 8.0, 3));
    assert!(c.probes.is_empty());
}
#[test]
fn fast_snow_grain_and_deposited_snow_both_melt_without_extra_solid_pixels() {
    use strata_native::simulation::{Grain, Input, Simulation};
    let (mut w, p) = arena();
    for y in 170..180 {
        wet(&mut w, 90, y, 1.0);
    }
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = p;
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.snow.enabled = false;
    s.weather.enabled = false;
    s.wind = 0.0;
    s.grains.push(Grain {
        x: 90.5,
        y: 169.7,
        vx: 0.0,
        vy: 360.0,
        mat: 21,
        seed: 1,
        color: 0,
        ember: 0.0,
        burning: 0.0,
    });
    s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    assert!(s.grains.is_empty());
    assert_eq!(s.water_pours.iter().map(|v| v[3]).sum::<i32>(), 256);
    s.water_pours.clear();
    s.world.set(89, 179, 21);
    for _ in 0..5 {
        s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    }
    assert_eq!(s.world.get(89, 179), Some(0));
    assert_eq!(s.water_pours.iter().map(|v| v[3]).sum::<i32>(), 256);
}

#[test]
fn stationary_snow_rechecks_water_even_after_its_material_region_has_slept() {
    use strata_native::simulation::{Input, Simulation};
    let (mut w, p) = arena();
    w.set(89, 179, 21);
    let mut s = Simulation::new(137);
    s.world = w;
    s.physics = p;
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.snow.enabled = false;
    s.weather.enabled = false;
    s.wind = 0.0;
    for _ in 0..70 {
        s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    }
    assert_eq!(s.world.get(89, 179), Some(21));
    wet(&mut s.world, 90, 179, 1.0);
    for _ in 0..108 {
        s.step(&Input::default(), [0.0; 2], 1.0 / 60.0);
    }
    assert_eq!(s.world.get(89, 179), Some(0));
    assert_eq!(s.water_pours.iter().map(|v| v[3]).sum::<i32>(), 256);
}
