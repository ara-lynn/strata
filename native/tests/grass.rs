use strata_native::{
    grass::{Grass, flower, height, point},
    physics::{BodyKind, PX, Physics},
    simulation::Player,
    world::World,
};
fn meadow() -> (World, Physics, Grass) {
    let mut w = World::new(137);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = w.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            w.chunks.insert((cx, cy), c);
        }
    }
    for x in 40..150 {
        w.set(x, 160, 12);
        w.set(x, 161, 1);
    }
    let p = Physics::new(300.0, 100.0);
    let mut g = Grass::default();
    g.refresh(&w, [0.0, 0.0], 0);
    (w, p, g)
}
#[test]
fn plants_are_taller_varied_rooted_and_nonblocking() {
    let (w, p, mut g) = meadow();
    let before = w
        .chunks
        .values()
        .map(|c| c.cells.clone())
        .collect::<Vec<_>>();
    let bodies = p.props.len();
    let heights = (40..150)
        .map(|x| height(x, 160) as i32)
        .collect::<std::collections::HashSet<_>>();
    assert!(heights.len() >= 6);
    assert!(heights.iter().all(|h| (4..=14).contains(h)));
    assert!(heights.iter().any(|h| *h >= 12));
    assert!(
        (0..500)
            .filter_map(|x| flower(x, 160))
            .all(|f| f.0 >= 12.0 && f.0 <= 20.0)
    );
    let pixels = g.pixels(&w, &p, [0.0, 0.0], 0);
    assert!(pixels.iter().any(|p| p[1] < 148.0));
    assert!(
        pixels
            .iter()
            .all(|p| w.get(p[0] as i32, p[1] as i32) == Some(0))
    );
    assert_eq!(p.props.len(), bodies);
    assert_eq!(
        before,
        w.chunks
            .values()
            .map(|c| c.cells.clone())
            .collect::<Vec<_>>()
    );
    for a in [-1.2, 0.0, 1.2] {
        assert_eq!(point([80.0, 160.0], 14.0, 0.0, a, 1.0), [80.0, 159.0]);
    }
}
#[test]
fn walking_bends_in_both_travel_directions_and_springs_recover() {
    for direction in [-1.0, 1.0] {
        let (w, p, mut g) = meadow();
        let mut player = Player {
            x: if direction > 0.0 { 60.0 } else { 110.0 },
            y: 141.0,
            vx: direction * 76.0,
            vy: 0.0,
            grounded: true,
        };
        for tick in 1..31 {
            player.x += player.vx / 60.0;
            g.step(&w, &p, Some(&player), [0.0, 0.0], 0.0, tick, 1.0 / 60.0);
        }
        assert!(g.motion.values().any(|s| s.angle * direction > 0.6));
        assert_eq!(g.motion.get(&(145, 160)).unwrap().angle, 0.0);
        for tick in 31..391 {
            g.step(&w, &p, None, [0.0, 0.0], 0.0, tick, 1.0 / 60.0);
        }
        assert!(g.motion.values().all(|s| s.angle.abs() < 0.002));
    }
}
#[test]
fn jumping_and_teleporting_do_not_flatten_distant_grass() {
    let (w, p, mut g) = meadow();
    let mut actor = Player {
        x: 45.0,
        y: 80.0,
        vx: 76.0,
        vy: 0.0,
        grounded: false,
    };
    g.step(&w, &p, Some(&actor), [0.0, 0.0], 0.0, 1, 1.0 / 60.0);
    assert!(g.motion.values().all(|s| s.angle == 0.0));
    actor.x = 140.0;
    actor.y = 141.0;
    g.step(&w, &p, Some(&actor), [0.0, 0.0], 0.0, 2, 1.0 / 60.0);
    assert_eq!(g.motion[&(80, 160)].angle, 0.0);
}
#[test]
fn moving_objects_and_explosions_bend_stems_without_unrooting_them() {
    let (mut w, mut p, mut g) = meadow();
    let id = p.spawn(BodyKind::Crate, 85.0, 150.0).unwrap();
    let h = p.props.iter().find(|p| p.id == id).unwrap().handle;
    p.scene.bodies[h].set_linvel(rapier2d::prelude::Vector::new(40.0 / PX, 0.0), true);
    for tick in 1..20 {
        g.step(&w, &p, None, [0.0, 0.0], 0.0, tick, 1.0 / 60.0);
    }
    assert!(
        g.motion
            .iter()
            .any(|((x, _), s)| (80..90).contains(x) && s.angle > 0.3)
    );
    g.impulse(120.0, 150.0, 18.0, 1.0);
    assert!(g.motion[&(125, 160)].velocity > 1.0);
    w.set(125, 160, 0);
    g.step(&w, &p, None, [0.0, 0.0], 0.0, 20, 1.0 / 60.0);
    assert!(!g.motion.contains_key(&(125, 160)));
    assert!(w.get(80, 160) == Some(12));
}

#[test]
fn rooted_pixels_identify_their_parent_and_cpu_water_does_not_select_appearance() {
    let (mut w, p, mut g) = meadow();
    let initial = g.pixels(&w, &p, [0.0; 2], 0);
    let mut quads = 0;
    for pixel in &initial {
        let tag = pixel[2] as u32;
        if tag == 66 {
            quads += 1;
            continue;
        }
        assert!((1024..5120).contains(&tag));
        let encoded = tag - 1024;
        let dx = if encoded & 63 >= 32 {
            (encoded & 63) as i32 - 64
        } else {
            (encoded & 63) as i32
        };
        let root = (
            pixel[0] as i32 + dx,
            pixel[1] as i32 + ((encoded >> 6) & 63) as i32,
        );
        assert!(g.roots.binary_search(&root).is_ok());
    }
    assert!(quads > 20 && quads <= g.roots.len() / 3 + 1);
    for c in w.chunks.values_mut() {
        c.water.fill(1.0);
        c.water_on_gpu = true;
    }
    let poisoned = g.pixels(&w, &p, [0.0; 2], 0);
    assert_eq!(
        initial, poisoned,
        "CPU checkpoint must not select aquatic/land appearance"
    );
}
