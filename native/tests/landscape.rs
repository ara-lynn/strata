use strata_native::{
    engine::cave_columns::{Mask, spanning_tree},
    game_data,
    terrain::{CHUNK, HEIGHT, Terrain, WIDTH},
    weather::Weather,
    world::World,
};
#[test]
fn geometry_primitives_merge_and_connect_without_game_data() {
    let mut m = Mask::new(100);
    m.stroke([10.0, 20.0], [80.0, 70.0], 10.0);
    m.ellipse([80.0, 70.0], [16.0, 20.0]);
    m.finish(0, |_, _| 0);
    for i in 0..=70 {
        let t = i as f64 / 70.0;
        assert!(m.contains(
            (10.0 + 70.0 * t).round() as i32,
            (20.0 + 50.0 * t).round() as i32
        ));
    }
    assert!(!m.contains(0, 80));
    let e = [(0, 1, 9), (1, 2, 4), (0, 2, 2), (2, 3, 6)];
    assert_eq!(spanning_tree(4, &e).len(), 3);
}
#[test]
fn mountain_gorge_perched_lake_and_marshes_are_seeded_and_smooth() {
    let p = game_data::initial().world.landscape;
    for seed in [137, 4, 42] {
        let t = Terrain::with_version(seed, 6).unwrap();
        let old = Terrain::with_version(seed, 5).unwrap();
        assert!(t.surface(p.mountain_center) < old.surface(p.mountain_center) - 350);
        let gorge = t.surface(p.gorge_center);
        assert!(gorge > t.surface(p.gorge_center + p.gorge_half_width) - 10);
        let level = t
            .hydrology
            .surface_line(p.mountain_lake_center)
            .expect("perched lake");
        assert!(level < t.surface(50) - 200);
        assert!(t.surface(p.mountain_lake_center) > level + 20);
        let wet = (p.swamp_region[0]..p.swamp_region[1])
            .filter(|&x| t.hydrology.surface_line(x).is_some())
            .count();
        assert!(wet > 200 && wet < 1000, "wet={wet}");
        assert!(t.forest_at(p.swamp_region[0] + 300));
        for x in 1..WIDTH {
            assert!(
                (t.surface(x) - t.surface(x - 1)).abs() <= 1,
                "surface step {x}"
            );
        }
    }
}
#[test]
fn maze_has_loops_varied_halls_and_world_coordinate_seams() {
    let t = Terrain::with_version(137, 6).unwrap();
    let n = &t.labyrinth;
    assert!(n.rooms.len() > 400);
    assert!(n.links.len() > n.rooms.len());
    let mut seen = vec![false; n.rooms.len()];
    seen[0] = true;
    let mut q = vec![0];
    while let Some(a) = q.pop() {
        for &[b, c] in &n.links {
            let next = if b == a {
                c
            } else if c == a {
                b
            } else {
                continue;
            };
            if !seen[next] {
                seen[next] = true;
                q.push(next);
            }
        }
    }
    assert!(seen.into_iter().all(|v| v));
    let mut low = 0;
    let mut high = 0;
    for x in (128..WIDTH - 128).step_by(97) {
        for &[a, b] in n.mask.intervals(x) {
            if b - a < 48 {
                low += 1;
            }
            if b - a > 100 {
                high += 1;
            }
        }
    }
    assert!(low > 100 && high > 50, "heights {low}/{high}");
    for x in [127, 128, 511, 512, 1023, 1024, 2047] {
        let a = t.generate(x / CHUNK, 15);
        for y in 0..CHUNK {
            let world_y = 15 * CHUNK + y;
            if world_y > t.surface(x) + 24 && world_y < HEIGHT - 24 && n.mask.contains(x, world_y) {
                let i = (y * CHUNK + x % CHUNK) as usize;
                let protected = t.hydrology.candidates(x, world_y).iter().any(|&id| {
                    t.hydrology.basins[id]
                        .column(x, strata_native::noise::Noise(137))
                        .is_some_and(|c| {
                            c.cell(world_y) == strata_native::water_bodies::Cell::Stone
                        })
                });
                if !protected {
                    assert!([0, 4, 18].contains(&a.cells[i]));
                }
            }
        }
    }
}
#[test]
fn precipitation_has_exactly_one_rain_and_one_snow_region() {
    let t = Terrain::with_version(137, 6).unwrap();
    let mut w = World::new(137);
    w.terrain = t;
    let weather = Weather::default();
    let mut runs = 0;
    let mut was = false;
    for x in 0..WIDTH {
        let wet = weather.raining_at(&w, [x as f32, 0.0]);
        if wet && !was {
            runs += 1;
        }
        was = wet;
    }
    assert_eq!(runs, 1);
    let [a, b] = game_data::initial().world.snow_region;
    assert!(a < b);
    let mut snow_runs = 0;
    let mut was = false;
    for x in 0..WIDTH {
        let snowy = strata_native::snow::region(x);
        if snowy && !was {
            snow_runs += 1;
        }
        was = snowy;
    }
    assert_eq!(snow_runs, 1);
}

#[test]
fn mountain_lake_and_swamp_pools_contain_real_liquid_over_solid_beds() {
    let t = Terrain::with_version(137, 6).unwrap();
    let p = game_data::initial().world.landscape;
    let centers = [p.mountain_lake_center, p.swamp_region[0] + 80];
    for x in centers {
        let level = t.hydrology.surface_line(x).expect("surface basin");
        let floor = t.surface(x);
        for y in [level, (level + floor) / 2, floor - 1] {
            let c = t.generate(x / CHUNK, y / CHUNK);
            let i = (y % CHUNK * CHUNK + x % CHUNK) as usize;
            assert_eq!(
                c.cells[i], 0,
                "liquid occupied at {x},{y}, floor {floor}, level {level}"
            );
            assert!(
                c.water[i] > 0.99,
                "missing water at {x},{y}, floor {floor}, level {level}"
            );
        }
        for y in floor..floor + 20 {
            let c = t.generate(x / CHUNK, y / CHUNK);
            assert_ne!(
                c.cells[(y % CHUNK * CHUNK + x % CHUNK) as usize],
                0,
                "unsealed bed"
            );
        }
    }
}

#[test]
fn actual_mountain_portals_and_both_kinds_of_surface_holes_are_open() {
    let t = Terrain::with_version(137, 6).unwrap();
    let p = game_data::initial().world.landscape;
    let air = |x: i32, y: i32| {
        let c = t.generate(x / CHUNK, y / CHUNK);
        c.cells[(y % CHUNK * CHUNK + x % CHUNK) as usize] == 0
    };
    for (i, x) in p.side_entrances.into_iter().enumerate() {
        let dir = if i == 0 { 1 } else { -1 };
        let inside = x + dir * 100;
        let y = t.surface(x) - 7;
        assert!(y > t.surface(inside), "portal is not inside the mountain");
        assert!(air(inside, y), "closed side entrance {inside},{y}");
    }
    let mut widths = Vec::new();
    for x in p.holes {
        let y = t.surface(x) + 10;
        assert!(air(x, y));
        widths.push(
            (x - 60..=x + 60)
                .filter(|&xx| t.labyrinth.mouths.contains(xx, y))
                .count(),
        );
    }
    assert!(
        widths[1] > widths[0] + 15,
        "holes must include both narrow holes and broad sinkholes: {widths:?}"
    );
}

#[test]
fn lowlands_have_broad_relief_instead_of_a_flat_surface_line() {
    let t = Terrain::with_version(137, 6).unwrap();
    let mut varied = 0;
    for start in (4400..15000).step_by(640) {
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for x in start..start + 640 {
            let y = t.surface(x);
            lo = lo.min(y);
            hi = hi.max(y);
        }
        if hi - lo > 40 {
            varied += 1;
        }
    }
    assert!(
        varied >= 10,
        "only {varied} lowland sectors have meaningful relief"
    );
}

#[test]
fn broad_surface_depressions_have_deep_floors_and_continuous_rims() {
    let t = Terrain::with_version(137, 6).unwrap();
    let p = game_data::initial().world.landscape;
    for [center, width, depth] in p.depressions {
        assert!(width > 0 && depth >= 180);
        let floor = t.surface(center);
        let left = t.surface(center - width);
        let right = t.surface(center + width);
        assert!(
            floor > left + depth / 2 && floor > right + depth / 2,
            "valley {center}: {left}/{floor}/{right}"
        );
        for x in center - width..center + width {
            assert!((t.surface(x + 1) - t.surface(x)).abs() <= 1);
        }
        // A canyon is genuinely open to the sky above its floor.
        let y = (left.max(right) + floor) / 2;
        let c = t.generate(center / CHUNK, y / CHUNK);
        assert_eq!(c.cells[(y % CHUNK * CHUNK + center % CHUNK) as usize], 0);
    }
}

#[test]
fn save_guards_the_world_recipe_instead_of_stitching_in_another_landscape() {
    let s = strata_native::simulation::Simulation::new(137);
    let mut json =
        serde_json::to_value(strata_native::save::Snapshot::capture(&s).unwrap()).unwrap();
    json["landscape_profile"]["rolling_height"] = 111.into();
    let snapshot: strata_native::save::Snapshot = serde_json::from_value(json).unwrap();
    assert!(snapshot.restore().is_err());
}
