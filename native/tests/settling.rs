use rapier2d::prelude::*;
use strata_native::{
    body_cache::BodyPixelCache,
    fracture::Raster,
    physics::{PX, Physics},
    simulation::Simulation,
};
fn fixture(mat: u8) -> (Simulation, RigidBodyHandle) {
    let mut s = Simulation::new(137);
    s.camera = [0.0; 2];
    s.free_camera = true;
    s.weather.enabled = false;
    s.snow.enabled = false;
    s.wind = 0.0;
    s.world.chunks.clear();
    s.physics = Physics::new(20.0, 220.0);
    for cy in 0..3 {
        for cx in 0..4 {
            let mut c = s.world.terrain.generate(cx, cy);
            c.cells.fill(0);
            c.background.fill(0);
            c.anchors.fill(0);
            c.water.fill(0.0);
            s.world.chunks.insert((cx, cy), c);
        }
    }
    for y in 240..300 {
        for x in 0..512 {
            s.world.set(x, y, 2);
        }
    }
    let mut r = Raster {
        width: 64,
        height: 130,
        origin: [128, 110],
        cells: vec![0; 8320],
        colors: Vec::new(),
        trunk: Vec::new(),
    };
    for y in 0..130 {
        for x in 29..36 {
            r.cells[y * 64 + x] = 8;
        }
    }
    for y in 25..30 {
        for x in 14..61 {
            r.cells[y * 64 + x] = 8;
        }
    }
    for y in 8..46 {
        for x in 40..64 {
            r.cells[y * 64 + x] = 14;
        }
    }
    let id = s.physics.make_tree(r, [160.0, 239.0], false).unwrap();
    s.physics.uproot(id);
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    s.physics.scene.bodies[h].set_rotation(Rotation::new(std::f32::consts::FRAC_PI_2), true);
    s.physics.scene.bodies[h].set_translation(Vector::new(200.0 / PX, 232.0 / PX), true);
    s.physics.scene.bodies[h].set_angvel(0.0, true);
    for _ in 0..240 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    if mat != 0 {
        for x in 138..262 {
            if let Some(top) =
                (180..242).find(|&y| s.physics.point_actor_solid(x as f32 + 0.5, y as f32 + 0.5))
            {
                for y in top - 10..top {
                    if s.world.get(x, y) == Some(0)
                        && !s.physics.point_solid(x as f32 + 0.5, y as f32 + 0.5)
                    {
                        s.world.set(x, y, mat);
                    }
                }
            }
        }
    }
    (s, h)
}
#[test]
#[ignore = "diagnostic benchmark; run explicitly with --ignored --nocapture"]
fn reproduce_fallen_tree_granular_feedback() {
    println!(
        "material,awake_frames/300,cell_revisions,pose_range_px,max_speed_px_s,body_grid_upload_bytes,cpu_p50_ms,cpu_p95_ms,cpu_p99_ms,grains_max"
    );
    for mat in [0, 3, 4, 21] {
        let (mut s, h) = fixture(mat);
        let mut cache = BodyPixelCache::default();
        let mut awake = 0;
        let mut edits = 0;
        let mut uploads = 0usize;
        let mut times = Vec::new();
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        let mut speed = 0.0f32;
        let mut grains = 0;
        for frame in 0..900 {
            let before: u64 = s
                .world
                .chunks
                .values()
                .flat_map(|c| c.collision_revision.iter())
                .copied()
                .sum();
            let start = std::time::Instant::now();
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            s.physics.render_data_cached([0.0; 2], &mut cache);
            if frame >= 600 {
                let after: u64 = s
                    .world
                    .chunks
                    .values()
                    .flat_map(|c| c.collision_revision.iter())
                    .copied()
                    .sum();
                edits += after.saturating_sub(before);
                let b = &s.physics.scene.bodies[h];
                awake += usize::from(!b.is_sleeping());
                let y = b.translation().y * PX;
                low = low.min(y);
                high = high.max(y);
                speed = speed.max(b.linvel().length() * PX + b.angvel().abs() * 130.0);
                uploads += cache
                    .uploads
                    .iter()
                    .map(|(_, v)| v.len() * 4)
                    .sum::<usize>();
                times.push(ms);
                grains = grains.max(s.grains.len());
            }
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{mat},{awake},{edits},{:.6},{speed:.4},{uploads},{:.4},{:.4},{:.4},{grains}",
            high - low,
            times[150],
            times[285],
            times[297]
        );
        if mat == 21 {
            strata_native::save::Snapshot::capture(&s)
                .unwrap()
                .write(std::path::Path::new("/tmp/strata-settling-repro.strata"))
                .unwrap();
        }
    }
}

fn revision(s: &Simulation) -> u64 {
    s.world
        .chunks
        .values()
        .flat_map(|c| c.collision_revision.iter())
        .copied()
        .sum()
}
fn amount(s: &Simulation, mat: u8) -> usize {
    s.world
        .chunks
        .values()
        .map(|c| c.cells.iter().filter(|&&m| m == mat).count())
        .sum::<usize>()
        + s.grains.iter().filter(|g| g.mat == mat).count()
}
#[test]
fn fallen_log_and_loose_pile_sleep_without_churn_and_keep_their_mass() {
    for mat in [3, 4, 5, 7, 11, 21] {
        let (mut s, h) = fixture(mat);
        let initial = amount(&s, mat);
        let mut cache = BodyPixelCache::default();
        let mut edits = 0;
        let mut uploads = 0;
        for frame in 0..900 {
            let before = revision(&s);
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            s.physics.render_data_cached([0.0; 2], &mut cache);
            if frame >= 720 {
                edits += revision(&s).saturating_sub(before);
                uploads += cache
                    .uploads
                    .iter()
                    .map(|(_, v)| v.len() * 4)
                    .sum::<usize>();
            }
        }
        assert_eq!(amount(&s, mat), initial, "material lost: {mat}");
        assert!(
            s.physics.scene.bodies[h].is_sleeping(),
            "log never sleeps: {mat}"
        );
        assert_eq!(edits, 0, "idle pile keeps changing: {mat}");
        assert_eq!(uploads, 0, "idle skin keeps uploading: {mat}");
    }
}
#[test]
fn support_removal_and_impact_wake_a_sleeping_log_and_pile() {
    // An uncovered log can move freely; a buried one is legitimately pinned by its pile.
    let (mut s, h) = fixture(0);
    for _ in 0..900 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(s.physics.scene.bodies[h].is_sleeping());
    let original = s.physics.scene.bodies[h].translation() * PX;
    let mass = s.physics.scene.bodies[h].mass();
    s.physics.scene.bodies[h].apply_impulse(Vector::new(mass * 10.0, -mass * 6.0), true);
    for _ in 0..15 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    let now = s.physics.scene.bodies[h].translation() * PX;
    assert!(
        (now - original).length() > 1.0,
        "sleep cache froze an actual impulse: mass={mass}, dynamic={}, enabled={}, before={original:?}, after={now:?}, vel={:?}",
        s.physics.scene.bodies[h].is_dynamic(),
        s.physics.scene.bodies[h].is_enabled(),
        s.physics.scene.bodies[h].linvel()
    );
    let (mut s, h) = fixture(21);
    for _ in 0..900 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(s.physics.scene.bodies[h].is_sleeping());
    for y in 210..300 {
        for x in 70..360 {
            s.world.set(x, y, 0);
        }
    }
    let y = s.physics.scene.bodies[h].translation().y * PX;
    for _ in 0..30 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(
        s.physics.scene.bodies[h].translation().y * PX > y + 10.0,
        "removed support did not wake gravity"
    );
}
#[test]
fn resting_grain_cache_wakes_for_local_edits_player_and_velocity() {
    use strata_native::{
        particle_contacts::ParticleIndex,
        settling::{GrainRest, support_stamp},
        simulation::{Grain, Player},
    };
    let (mut s, _) = fixture(0);
    let mut index = ParticleIndex::default();
    index.rebuild(&s.physics);
    let c = index.contacts(&s.physics);
    let mut g = Grain {
        x: 80.5,
        y: 239.5,
        vx: 0.0,
        vy: 0.0,
        mat: 3,
        color: 0,
        seed: 123,
        ember: 0.0,
        burning: 0.0,
    };
    let mut rest = GrainRest::default();
    let stamp = support_stamp(&s.world, &c, 2, 7);
    for tick in 0..=32 {
        rest.observe(&mut g, stamp, tick);
    }
    assert!(rest.resting(&g, stamp, None, 0.0, 33));
    let player = Player {
        x: 80.0,
        y: 221.0,
        vx: 3.0,
        vy: 0.0,
        grounded: true,
    };
    assert!(!rest.resting(&g, stamp, Some(&player), 0.0, 34));
    g.vx = 20.0;
    assert!(!rest.resting(&g, stamp, None, 0.0, 35));
    g.vx = 0.0;
    s.world.set(80, 240, 0);
    let changed = support_stamp(&s.world, &c, 2, 7);
    assert_ne!(stamp, changed);
    assert!(!rest.resting(&g, changed, None, 0.0, 36));
    for tick in 240..=272 {
        rest.observe(&mut g, changed, tick);
    }
    assert!(rest.resting(&g, changed, None, 0.0, 273));
    assert!(!rest.resting(&g, changed, None, 0.0, 400));
}
#[test]
fn deposited_pixel_cannot_overlap_a_fractional_rigid_surface() {
    use strata_native::physics::BodyKind;
    let (mut s, _) = fixture(0);
    let id = s.physics.spawn(BodyKind::Crate, 60.0, 210.0).unwrap();
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let h = p.handle;
    let half = p.size[1] * 0.5;
    s.physics.scene.bodies[h].set_translation(Vector::new(60.5 / PX, (210.8 + half) / PX), true);
    assert!(!s.physics.point_solid(60.5, 210.5));
    assert!(strata_native::granular::deposit(
        &mut s.world,
        &s.physics,
        [60.5, 210.5],
        3,
        1
    ));
    assert_eq!(s.world.get(60, 210), Some(0));
    assert_eq!(s.world.get(60, 209), Some(3));
}

#[test]
fn resting_rigid_body_does_not_excavate_a_stable_sand_floor() {
    use strata_native::physics::BodyKind;
    let (mut s, _) = fixture(0);
    for y in 220..240 {
        for x in 0..512 {
            s.world.set(x, y, 3);
        }
    }
    let id = s.physics.spawn(BodyKind::Crate, 70.0, 200.0).unwrap();
    let prop = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let h = prop.handle;
    let half = prop.size[1] * 0.5;
    for _ in 0..600 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    let bottom = s.physics.scene.bodies[h].translation().y * PX + half;
    assert!(
        bottom < 222.0,
        "stationary rigid body excavated its supporting pile: {bottom}"
    );
}

#[test]
fn snowflakes_and_attached_cover_settle_on_a_fallen_log() {
    use strata_native::snow::Flake;
    let (mut s, h) = fixture(0);
    for x in 145..255 {
        s.snow.flakes.push(Flake {
            x: x as f32 + 0.5,
            y: 190.0,
            vx: 0.0,
            vy: 30.0,
            seed: x as u32,
            life: 18.0,
            heat_grace: 0.0,
        });
    }
    for _ in 0..900 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(amount(&s, 21) + s.snow.caps.iter().map(|c| c.units as usize).sum::<usize>() > 30);
    assert!(s.physics.scene.bodies[h].is_sleeping());
    let before = revision(&s);
    for _ in 0..180 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        assert!(s.physics.scene.bodies[h].is_sleeping());
    }
    assert_eq!(revision(&s), before);
}

#[test]
fn moving_rigid_support_invalidates_local_sleep_signature() {
    use strata_native::{particle_contacts::ParticleIndex, settling::support_stamp};
    let (mut s, h) = fixture(0);
    let mut index = ParticleIndex::default();
    index.rebuild(&s.physics);
    let before = support_stamp(&s.world, &index.contacts(&s.physics), 6, 7);
    let position = s.physics.scene.bodies[h].translation();
    s.physics.scene.bodies[h].set_translation(position + Vector::new(1.0 / PX, 0.0), true);
    index.rebuild(&s.physics);
    let after = support_stamp(&s.world, &index.contacts(&s.physics), 6, 7);
    assert_ne!(before, after);
    let mut rest = strata_native::settling::TileRest::default();
    assert!(rest.active((6, 7), before, 0, false));
    assert!(!rest.active((6, 7), before, 100, false));
    assert!(rest.active((6, 7), after, 101, false));
    assert!(!rest.active((6, 7), after, 200, false));
    assert!(rest.active((6, 7), after, 201, true));
}

#[test]
fn granular_index_respects_attached_snow_collision() {
    use strata_native::{
        particle_contacts::{ParticleIndex, SolidQuery},
        physics::BodyKind,
    };
    let (mut s, _) = fixture(0);
    let id = s.physics.spawn(BodyKind::Crate, 60.0, 210.0).unwrap();
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    let centre = s.physics.scene.bodies[p.handle].translation() * PX;
    let top = -p.size[1] * 0.5;
    s.physics
        .set_snow_cover(&[(id, [-3.0, top - 4.0, 6.0, 4.0])]);
    let point = [centre.x, centre.y + top - 2.0];
    assert!(s.physics.point_solid(point[0], point[1]));
    let mut index = ParticleIndex::default();
    index.rebuild(&s.physics);
    assert!(index.contacts(&s.physics).point_solid(point[0], point[1]));
}
