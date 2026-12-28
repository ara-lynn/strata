use rapier2d::prelude::*;
use strata_native::{
    body_cache::BodyPixelCache,
    fracture::Raster,
    physics::{PX, Physics},
    simulation::Simulation,
};
fn fixture(mat: u8) -> (Simulation, RigidBodyHandle) {
    fixture_raster(mat, None)
}
#[test]
fn generated_fallen_tree_restores_the_same_rigid_geometry() {
    use strata_native::vegetation::{TreeShape, tree_raster_variant};
    let raster = tree_raster_variant(160, 239, 160, 137, TreeShape::Forked, false);
    let (s, h) = fixture_raster(0, Some(raster));
    let saved = strata_native::save::Snapshot::capture(&s).unwrap();
    let restored = saved.restore().unwrap();
    let other = restored
        .physics
        .props
        .iter()
        .find(|p| p.id == s.physics.props[0].id)
        .unwrap()
        .handle;
    let a = &s.physics.scene.bodies[h];
    let b = &restored.physics.scene.bodies[other];
    assert_eq!(a.colliders().len(), b.colliders().len());
    for (&ha, &hb) in a.colliders().iter().zip(b.colliders()) {
        let ca = &s.physics.scene.colliders[ha];
        let cb = &restored.physics.scene.colliders[hb];
        let pa = ca.position_wrt_parent().unwrap();
        let pb = cb.position_wrt_parent().unwrap();
        assert!(
            (pa.translation - pb.translation).length() * PX < 0.0001,
            "local geometry changed: {pa:?} -> {pb:?}"
        );
        assert!((pa.rotation.angle() - pb.rotation.angle()).abs() < 0.00001);
        assert_eq!(
            ca.shape().as_cuboid().unwrap().half_extents,
            cb.shape().as_cuboid().unwrap().half_extents
        );
        assert_eq!(ca.is_sensor(), cb.is_sensor());
        assert_eq!(ca.density(), cb.density());
        assert_eq!(ca.user_data, cb.user_data);
    }
    println!(
        "mass {} -> {}; com {:?} -> {:?}",
        a.mass(),
        b.mass(),
        a.center_of_mass(),
        b.center_of_mass()
    );
    assert_eq!(a.mass(), b.mass());
    assert!((a.center_of_mass() - b.center_of_mass()).length() * PX < 0.0001);
}
fn fixture_raster(mat: u8, raster: Option<Raster>) -> (Simulation, RigidBodyHandle) {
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
    let r = raster.unwrap_or(r);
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

#[test]
#[ignore = "diagnostic generated fallen tree under snow"]
fn reproduce_generated_fallen_tree_snow_motion() {
    for seed in [137, 23] {
        for shape in 0..4 {
            if std::env::var("STRATA_SNOW_CASE").is_ok_and(|v| v != format!("{seed}:{shape}")) {
                continue;
            }
            generated_tree_snow_case(seed, shape, true);
        }
    }
}

#[test]
fn generated_fallen_forked_trees_reach_rest_after_snowfall() {
    for seed in [137, 23] {
        generated_tree_snow_case(seed, 2, false);
    }
}

fn generated_tree_snow_case(seed: u32, shape: usize, capture: bool) -> Simulation {
    use strata_native::vegetation::{TreeShape, spruce_raster, tree_raster_variant};
    let raster = if shape == 3 {
        spruce_raster(160, 239, 160, seed)
    } else {
        tree_raster_variant(
            160,
            239,
            160,
            seed,
            [TreeShape::Straight, TreeShape::Bent, TreeShape::Forked][shape],
            false,
        )
    };
    let (mut s, h) = fixture_raster(21, Some(raster));
    let mut changes = 0;
    let mut edits = 0;
    let mut awake = 0;
    let mut uploads = 0;
    let mut cache = BodyPixelCache::default();
    let mut last_awake = 0;
    let mut last_edit = 0;
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    let mut mass_at_rest = None;
    for tick in 0..3300 {
        if tick < 900 && tick % 3 == 0 {
            for x in (100..300).step_by(4) {
                s.snow.flakes.push(strata_native::snow::Flake {
                    x: x as f32 + 0.5,
                    y: 160.0,
                    vx: 0.0,
                    vy: 30.0,
                    seed: x as u32 + tick,
                    life: 18.0,
                    heat_grace: 0.0,
                });
            }
        }
        let rev = revision(&s);
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        s.physics.render_data_cached([0.0; 2], &mut cache);
        if !s.physics.scene.bodies[h].is_sleeping() {
            last_awake = tick;
        }
        if revision(&s) != rev {
            last_edit = tick;
        }
        if tick == 3000 {
            mass_at_rest = Some(amount(&s, 21));
        }
        if tick >= 3000 {
            uploads += cache
                .uploads
                .iter()
                .map(|(_, v)| v.len() * 4)
                .sum::<usize>();
            changes += usize::from(revision(&s) != rev);
            edits += revision(&s).saturating_sub(rev);
            awake += usize::from(!s.physics.scene.bodies[h].is_sleeping());
            let y = s.physics.scene.bodies[h].translation().y * PX;
            low = low.min(y);
            high = high.max(y);
        }
    }
    println!(
        "seed={seed} shape={shape} changes={changes} edits={edits} awake={awake}/300 drift={} grains={} caps={} uploads={uploads} last_awake={last_awake} last_edit={last_edit} angle={}",
        high - low,
        s.grains.len(),
        s.snow.caps.len(),
        s.physics.scene.bodies[h].rotation().angle()
    );
    assert_eq!(
        awake, 0,
        "generated fallen tree stays awake: seed={seed}, shape={shape}"
    );
    assert_eq!(edits, 0, "snow keeps churning: seed={seed}, shape={shape}");
    assert_eq!(
        uploads, 0,
        "resting tree keeps uploading: seed={seed}, shape={shape}"
    );
    assert_eq!(
        Some(amount(&s, 21)),
        mass_at_rest,
        "resting snow mass changed"
    );
    if capture && seed == 137 && shape == 2 {
        strata_native::save::Snapshot::capture(&s)
            .unwrap()
            .write(std::path::Path::new("/tmp/strata-snowfall-rest.strata"))
            .unwrap();
    }
    s
}

#[test]
fn streamed_fallen_tree_and_snow_keep_rest_when_camera_returns() {
    let mut s = generated_tree_snow_case(137, 2, false);
    let id = s.physics.props[0].id;
    let before = *s.physics.scene.bodies[s.physics.props[0].handle].position();
    let pose = Pose::new(before.translation, before.rotation.angle());
    let mass = amount(&s, 21);
    for visit in 0..3 {
        s.camera = [4000.0, 0.0];
        s.step(&Default::default(), [4380.0, 100.0], 1.0 / 60.0);
        assert!(!s.physics.props.iter().any(|p| p.id == id));
        s.camera = [0.0; 2];
        for tick in 0..120 {
            s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
            let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
            let b = &s.physics.scene.bodies[h];
            assert!(b.is_sleeping(), "visit {visit} tick {tick} woke the tree");
            assert_eq!(*b.position(), pose, "camera return moved the tree");
            assert_eq!(amount(&s, 21), mass, "streaming changed snow volume");
        }
    }
}

#[test]
fn saved_fallen_tree_and_snow_keep_rest_from_the_first_restored_step() {
    let original = generated_tree_snow_case(137, 2, false);
    let p = &original.physics.props[0];
    let source = original.physics.scene.bodies[p.handle].position();
    // The established save format stores an f32 angle, not the rotation's cos/sin.
    let pose = Pose::new(source.translation, source.rotation.angle());
    assert!(original.physics.scene.bodies[p.handle].is_sleeping());
    let mut restored = strata_native::save::Snapshot::capture(&original)
        .unwrap()
        .restore()
        .unwrap();
    restored.free_camera = true;
    restored.camera = [0.0; 2];
    restored.weather.enabled = false;
    restored.snow.enabled = false;
    restored.wind = 0.0;
    let h = restored
        .physics
        .props
        .iter()
        .find(|q| q.id == p.id)
        .unwrap()
        .handle;
    let mass = amount(&original, 21);
    assert_eq!(*restored.physics.scene.bodies[h].position(), pose);
    let mut quiet_revision = None;
    for i in 0..720 {
        restored.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
        assert!(
            restored.physics.scene.bodies[h].is_sleeping(),
            "restored step {i} woke the tree"
        );
        assert_eq!(
            *restored.physics.scene.bodies[h].position(),
            pose,
            "restore moved the resting tree at {i}"
        );
        assert_eq!(amount(&restored, 21), mass, "restore changed snow volume");
        if i == 599 {
            quiet_revision = Some(revision(&restored));
        }
        if i >= 600 {
            assert_eq!(
                Some(revision(&restored)),
                quiet_revision,
                "restored snow churns at {i}"
            );
        }
    }
}

#[test]
fn adjacent_snow_edit_preserves_a_sleeping_bodys_floor_collider() {
    use strata_native::physics::{BodyKind, PhysicsStep};
    let (mut s, _) = fixture(0);
    let id = s.physics.spawn(BodyKind::Crate, 80.0, 220.0).unwrap();
    let h = s.physics.props.iter().find(|p| p.id == id).unwrap().handle;
    for _ in 0..240 {
        s.step(&Default::default(), [380.0, 100.0], 1.0 / 60.0);
    }
    assert!(s.physics.scene.bodies[h].is_sleeping());
    let support = s
        .physics
        .scene
        .colliders
        .iter()
        .find_map(|(h, c)| {
            (c.parent().is_none()
                && c.shape()
                    .contains_point(c.position(), Vector::new(80.0 / PX, 245.0 / PX)))
            .then_some(h)
        })
        .unwrap();
    s.world.set(94, 239, 21);
    s.physics.step(
        &s.world,
        &mut s.player,
        PhysicsStep {
            camera: [0.0; 2],
            direction: 0.0,
            jump: false,
            free_camera: true,
            tick: s.tick + 1,
            dt: 1.0 / 60.0,
        },
    );
    assert!(
        s.physics.scene.colliders.contains(support),
        "unrelated powder replaced the load-bearing floor"
    );
    assert!(
        s.physics.scene.bodies[h].is_sleeping(),
        "unrelated powder woke the resting body"
    );
}

#[test]
fn snowfall_ground_deposition_cannot_clip_a_fractional_rigid_edge() {
    use strata_native::{
        physics::BodyKind,
        snow::{Flake, Snow},
    };
    let (mut s, _) = fixture(0);
    let id = s.physics.spawn(BodyKind::Crate, 60.8, 232.0).unwrap();
    let p = s.physics.props.iter().find(|p| p.id == id).unwrap();
    s.physics.scene.bodies[p.handle].set_translation(Vector::new(60.8 / PX, 232.0 / PX), true);
    assert!(!s.physics.point_solid(52.5, 239.5));
    let mut snow = Snow::default();
    snow.enabled = false;
    snow.flakes.push(Flake {
        x: 20.0,
        y: 100.0,
        vx: 0.0,
        vy: 0.0,
        seed: 1,
        life: 1.0,
        heat_grace: 0.0,
    });
    snow.step(
        &mut s.world,
        &s.physics,
        [0.0; 2],
        1,
        0.0,
        &[],
        &mut Vec::new(),
    );
    assert!(snow.deposit_ground(&mut s.world, &s.physics, [52.5, 238.5]));
    assert_eq!(s.world.get(52, 239), Some(0));
    assert_eq!(amount(&s, 21), 1);
}

#[test]
fn old_cover_on_a_fallen_tree_sheds_without_sideways_colliders_or_snow_loss() {
    use strata_native::snow::Cap;
    let (mut s, h) = fixture(0);
    let p = s.physics.props.iter().find(|p| p.handle == h).unwrap();
    let count = s.physics.scene.bodies[h].colliders().len();
    s.snow.caps.push(Cap {
        id: p.id,
        local: [0.5, 0.5],
        units: 6,
        last: [200.0, 210.0],
    });
    s.snow.sync_physics(&mut s.physics);
    assert_eq!(s.physics.scene.bodies[h].colliders().len(), count);
    s.snow.step(
        &mut s.world,
        &s.physics,
        [0.0; 2],
        1,
        0.0,
        &[],
        &mut Vec::new(),
    );
    assert!(s.snow.caps.is_empty());
    assert_eq!(s.snow.flakes.len() + amount(&s, 21), 6);
}
