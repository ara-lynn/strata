use strata_native::{
    flexible::{FlexibleBody, Vegetation},
    simulation::Player,
    world::World,
};
fn sky() -> World {
    let mut w = World::new(137);
    w.chunks.insert((0, 0), w.terrain.generate(0, 0));
    w
}
#[test]
fn vines_have_alternating_pixel_leaves_stable_tints_and_viewport_culling() {
    let mut w = sky();
    w.set(50, 49, 2);
    let mut v = Vegetation::default();
    v.chains.push(FlexibleBody::vine(50.0, 50.0, 10));
    let p = v.pixels([0.0, 0.0], &w);
    assert!(p.iter().all(|p| p[2] == 16.0 && p[3] > 255.0));
    assert!(p.iter().any(|p| p[0] == 52.0 && p[1] == 52.0));
    assert!(p.iter().any(|p| p[0] == 48.0 && p[1] == 56.0));
    let palette = p
        .iter()
        .map(|p| p[3] as u32)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(palette.len(), 2);
    assert!(v.pixels([150.0, 0.0], &w).is_empty());
    w.set(52, 52, 2);
    assert!(
        !v.pixels([0.0, 0.0], &w)
            .iter()
            .any(|p| p[0] == 52.0 && p[1] == 52.0)
    );
    let data = serde_json::to_string(&v).unwrap();
    let saved: Vegetation = serde_json::from_str(&data).unwrap();
    assert_eq!(v.pixels([0.0, 0.0], &w), saved.pixels([0.0, 0.0], &w));
}
#[test]
fn leaves_follow_the_verlet_chain_after_player_contact_and_an_explosion() {
    let mut w = sky();
    w.set(50, 49, 2);
    let mut v = Vegetation::default();
    v.chains.push(FlexibleBody::vine(50.0, 50.0, 12));
    let before = v.pixels([0.0, 0.0], &w);
    let player = Player {
        x: 49.0,
        y: 58.0,
        vx: 76.0,
        vy: 0.0,
        grounded: true,
    };
    for tick in 0..15 {
        v.chains[0].step(&w, &player, tick, 15.0);
    }
    v.blast(45.0, 65.0, 20.0);
    for tick in 15..30 {
        v.chains[0].step(&w, &player, tick, 15.0);
    }
    let after = v.pixels([0.0, 0.0], &w);
    assert_ne!(before, after);
    assert!(after.iter().all(|p| {
        v.chains[0]
            .nodes
            .iter()
            .any(|n| (p[0] - n.position[0]).hypot(p[1] - n.position[1]) < 6.0)
    }));
    assert_eq!(v.chains[0].nodes[0].position, [50.0, 50.0]);
}
