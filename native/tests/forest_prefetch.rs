use strata_native::{physics::Physics, save::Snapshot, simulation::Simulation};

#[test]
fn prefetch_preserves_activation_order_pixels_and_saved_instances() {
    let mut fast = Simulation::new(137);
    let mut reference = Simulation::new(137);
    fast.camera = [2048.0, fast.world.terrain.surface(2248) as f32 - 170.0];
    reference.camera = fast.camera;
    fast.physics = Physics::new(0.0, 0.0);
    reference.physics = Physics::new(0.0, 0.0);
    reference.forest.set_prefetch_enabled(false);
    let cy = (fast.camera[1] as i32) / 128;
    for y in cy - 1..=cy + 4 {
        for x in 14..=25 {
            fast.world
                .chunks
                .insert((x, y), fast.world.terrain.generate(x, y));
            reference
                .world
                .chunks
                .insert((x, y), reference.world.terrain.generate(x, y));
        }
    }
    for frame in 0..110 {
        let camera = [2048.0 + frame as f32 * 4.0, fast.camera[1]];
        fast.forest.populate(&fast.world, &mut fast.physics, camera);
        reference
            .forest
            .populate(&reference.world, &mut reference.physics, camera);
        assert_eq!(
            fast.physics.props.len(),
            reference.physics.props.len(),
            "activation at frame {frame}"
        );
        assert_eq!(fast.forest.planted, reference.forest.planted);
    }
    let saved = fast.physics.saved_props();
    assert!(!saved.is_empty());
    assert_eq!(
        serde_json::to_vec(&saved).unwrap(),
        serde_json::to_vec(&reference.physics.saved_props()).unwrap()
    );
    let mut restored = Snapshot::capture(&fast)
        .unwrap()
        .restore()
        .unwrap()
        .physics
        .saved_props();
    restored.sort_by_key(|p| p.id);
    let mut original = saved;
    original.sort_by_key(|p| p.id);
    assert_eq!(
        serde_json::to_vec(&original).unwrap(),
        serde_json::to_vec(&restored).unwrap()
    );
}
