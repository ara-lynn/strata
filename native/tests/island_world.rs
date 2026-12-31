use strata_native::{
    save::Snapshot,
    simulation::Simulation,
    terrain::{HEIGHT, Terrain, WIDTH},
    world::World,
};
#[test]
fn island_has_two_screen_oceans_center_spawn_and_extreme_terraced_landmarks() {
    let t = Terrain::new(137);
    assert_eq!(t.generation_version(), 7);
    let i = t.island.as_ref().unwrap();
    let p = i.profile;
    assert_eq!(p.ocean_width, 800);
    for x in (0..800).chain(WIDTH - 800..WIDTH) {
        assert_eq!(t.hydrology.surface_line(x), Some(p.sea_level));
        assert!(i.surface[x as usize] > p.sea_level);
    }
    let peak = i.surface
        [(p.mountain[0] - p.mountain[1]) as usize..(p.mountain[0] + p.mountain[1]) as usize]
        .iter()
        .copied()
        .min()
        .unwrap();
    let chasm = i.surface[(p.gorge[0] - p.gorge[1]) as usize..(p.gorge[0] + p.gorge[1]) as usize]
        .iter()
        .copied()
        .max()
        .unwrap();
    assert!(peak < 400 && chasm > 2500, "peak {peak}, chasm {chasm}");
    assert!(
        i.surface
            .windows(2)
            .filter(|v| v[0].abs_diff(v[1]) >= 32)
            .count()
            > 25
    );
    let s = Simulation::new(137);
    assert_eq!(s.player.x, WIDTH as f32 / 2.0);
    assert!(t.hydrology.surface_line(WIDTH / 2).is_none());
    assert!(
        t.labyrinth.rooms.is_empty() && t.labyrinth.links.is_empty(),
        "no generated tunnel network"
    );
}
#[test]
fn noise_cavities_have_water_and_deep_lava_with_shared_basin_levels() {
    let t = Terrain::new(137);
    let i = t.island.as_ref().unwrap();
    let mut water = 0;
    let mut lava = 0;
    let mut holes = 0;
    let mut rear = 0;
    for y in (1400..HEIGHT - 64).step_by(16) {
        for x in (32..WIDTH - 32).step_by(32) {
            if let Some((id, d)) = i.cavity(x, y) {
                let (m, b, w) = i.sample(x, y);
                let pool = i.pools[id as usize];
                holes += 1;
                rear += usize::from(b != 0);
                if m == 18 {
                    lava += 1;
                    assert!(y >= i.profile.lava_start && pool.lava && y >= pool.level);
                }
                if w > 0.0 {
                    water += 1;
                    assert!(!pool.lava && y >= pool.level);
                }
                if d > 0.11 {
                    assert_eq!(b, 0);
                }
            }
        }
    }
    assert!(
        holes > 1000 && water > 100 && lava > 50,
        "holes {holes} water {water} lava {lava}"
    );
    assert!(rear > 0 && rear < holes);
    let offsets: Vec<_> = (800..WIDTH - 800)
        .step_by(16)
        .map(|x| t.background_surface(x) - t.surface(x))
        .collect();
    assert!(offsets.iter().max().unwrap() - offsets.iter().min().unwrap() > 32);
    assert!(std::sync::Arc::ptr_eq(
        t.island.as_ref().unwrap(),
        Terrain::new(137).island.as_ref().unwrap()
    ));
}
#[test]
fn generation_is_world_aligned_and_chunk_samples_match_both_sides_of_seams() {
    let t = Terrain::new(137);
    let i = t.island.as_ref().unwrap();
    for (cx, cy) in [(6, 9), (33, 17), (64, 10), (85, 3), (100, 32), (126, 10)] {
        let c = t.generate(cx, cy);
        for y in [0, 1, 63, 126, 127] {
            for x in [0, 1, 63, 126, 127] {
                let sample = i.sample(cx * 128 + x, cy * 128 + y);
                let p = (y * 128 + x) as usize;
                assert_eq!((c.cells[p], c.background[p], c.water[p]), sample);
            }
        }
    }
}
#[test]
fn existing_v6_maps_retain_their_generator_and_edited_cells() {
    let old = Terrain::with_version(137, 6).unwrap();
    let mut s = Simulation::new(137);
    s.world = World::with_terrain(old.clone());
    s.world.bootstrap(8192, 1300);
    s.world.set(8192, 1300, 8);
    let saved = Snapshot::capture(&s).unwrap();
    let restored = saved.restore().unwrap();
    assert_eq!(restored.world.terrain.generation_version(), 6);
    assert!(restored.world.terrain.island.is_none());
    assert_eq!(restored.world.get(8192, 1300), Some(8));
    assert_eq!(restored.world.terrain.surface(4300), old.surface(4300));
}
#[test]
fn gorge_has_room_for_a_forest_and_upper_coastal_materials_follow_the_recipe() {
    let t = Terrain::new(137);
    let i = t.island.as_ref().unwrap();
    let p = i.profile;
    assert!(p.gorge[1] >= 1500);
    let sites = strata_native::vegetation::Forest::new(137).sites;
    let trees = sites
        .iter()
        .filter(|s| {
            s.height >= 140
                && (s.x - p.gorge[0]).abs() < p.gorge[1] / 2
                && t.forest_at(s.x)
                && i.waterlines[s.x as usize] < 0
        })
        .count();
    assert!(
        trees >= 10,
        "gorge needs a real forest, got {trees} tree sites"
    );
    let mut soft = 0;
    let mut total = 0;
    for x in (1500..WIDTH - 1500).step_by(32) {
        if (x - p.mountain[0]).abs() < p.mountain[1] || i.waterlines[x as usize] >= 0 {
            continue;
        }
        let (m, _, w) = i.sample(x, t.surface(x) + 60);
        if m != 0 && m != 18 && w == 0.0 {
            total += 1;
            soft += usize::from(matches!(m, 5 | 6 | 10 | 12));
        }
    }
    assert!(
        soft * 100 > total * 75,
        "upper layers should be predominantly soft: {soft}/{total}"
    );
    for x in [100, 700, 900, WIDTH - 901, WIDTH - 701, WIDTH - 101] {
        assert_eq!(i.sample(x, t.surface(x) + 5).0, 3, "sand near coast at {x}");
    }
    for y in (HEIGHT - 600..HEIGHT - 16).step_by(32) {
        for x in (32..WIDTH - 32).step_by(128) {
            let (m, _, w) = i.sample(x, y);
            if m != 0 && m != 18 && w == 0.0 {
                assert_eq!(m, 2, "only rock in basal layer at {x},{y}");
            }
        }
    }
    let land_heights = [2400, 6500, 13000].map(|x| t.surface(x));
    assert!(
        land_heights.iter().max().unwrap() - land_heights.iter().min().unwrap() > 64,
        "plains should not share one height: {land_heights:?}"
    );
}
#[test]
fn cliff_overhangs_have_rock_above_actual_empty_space() {
    let t = Terrain::new(137);
    let i = t.island.as_ref().unwrap();
    assert!(i.ledges.len() >= 8, "not enough natural ledges");
    let mut valid = 0;
    for &[edge, top, side, _, height] in &i.ledges {
        let x = edge - side * 12;
        let roof = i.sample(x, top + 5);
        let opening = i.sample(x, top + 14 + height / 2);
        if roof.0 == 2 && opening == (0, 0, 0.0) {
            valid += 1;
        }
    }
    assert!(
        valid >= 8,
        "need visible overhangs with a real rock lip and open underside: {valid}"
    );
}

#[test]
fn flat_landings_have_multiscale_relief_and_shifted_cuts_match_global_geometry() {
    let t = Terrain::new(137);
    let i = t.island.as_ref().unwrap();
    for center in [8192, i.profile.gorge[0] - 400] {
        let heights: std::collections::BTreeSet<_> =
            (center - 80..center + 80).map(|x| t.surface(x)).collect();
        assert!(
            heights.len() >= 5,
            "geometrically flat landing near {center}"
        );
    }
    for &[edge, top, _, _, _] in i.ledges.iter().step_by(3) {
        let (ox, oy) = (edge - 51, top - 17);
        let c = i.generate(ox, oy);
        for y in 0..128 {
            for x in 0..128 {
                let at = (y * 128 + x) as usize;
                assert_eq!(
                    (c.cells[at], c.background[at], c.water[at]),
                    i.sample(ox + x, oy + y)
                );
            }
        }
    }
}
