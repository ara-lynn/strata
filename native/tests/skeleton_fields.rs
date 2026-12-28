use strata_native::{
    engine::fields::{Channel, RadialSource},
    fracture::{Raster, Voxel},
    physics::Physics,
};
fn tree() -> (Physics, u32) {
    let mut voxels = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            voxels.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            voxels.push(Voxel { x, y, mat: 14 });
        }
    }
    let mut p = Physics::new(20.0, 20.0);
    let id = p
        .make_tree(
            Raster::from_full_voxels(&voxels).unwrap(),
            [100.0, 270.0],
            false,
        )
        .unwrap();
    (p, id)
}
fn source(strength: f32) -> RadialSource {
    RadialSource {
        id: 1,
        position: [300.0, 200.0],
        radius: 400.0,
        core_radius: 8.0,
        strength,
        channel: Channel::Acceleration,
        owner: None,
    }
}
fn angles(p: &Physics) -> Vec<f32> {
    p.props[0]
        .skeleton
        .as_ref()
        .unwrap()
        .bones
        .iter()
        .map(|b| b.angle)
        .collect()
}
#[test]
fn radial_joint_load_changes_sign_settles_and_reuses_the_rest_cache() {
    let (mut baseline, _) = tree();
    let (mut p, _) = tree();
    p.fields.replace(vec![source(1200.0)]).unwrap();
    for tick in 0..1800 {
        baseline.step_skeletons([0.0; 2], tick, 0.0, &[]);
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let baseline = angles(&baseline);
    let positive = angles(&p);
    assert!(
        positive
            .iter()
            .zip(&baseline)
            .any(|(a, b)| (a - b).abs() > 0.001)
    );
    let rig = p.props[0].skeleton.as_ref().unwrap();
    assert!(rig.field_active() && !rig.flow_active());
    assert!(rig.bones.iter().all(|b| b.velocity.abs() < 0.0001));
    let count = (rig.field_queries(), rig.load_rebuilds());
    let grid = rig.grid.clone();
    for tick in 1800..1920 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let rig = p.props[0].skeleton.as_ref().unwrap();
    assert_eq!(count, (rig.field_queries(), rig.load_rebuilds()));
    assert_eq!(grid, rig.grid);
    p.fields.replace(vec![source(-1200.0)]).unwrap();
    for tick in 1920..3720 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let negative = angles(&p);
    assert!(
        positive
            .iter()
            .zip(&negative)
            .zip(&baseline)
            .any(|((a, b), base)| (a - base) * (b - base) < -0.000001)
    );
    p.fields.replace(vec![]).unwrap();
    for tick in 3720..5520 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    assert!(!p.props[0].skeleton.as_ref().unwrap().external_active());
    for (a, b) in angles(&p).iter().zip(&baseline) {
        assert!((a - b).abs() < 0.0001);
    }
}
#[test]
fn offscreen_disabled_owner_distant_and_irrelevant_material_skip_joint_queries() {
    for kind in 0..5 {
        let (mut p, id) = tree();
        let mut f = source(6000.0);
        let mut camera = [0.0; 2];
        match kind {
            0 => camera = [5000.0; 2],
            1 => p.props[0].physics_enabled = false,
            2 => f.owner = Some(id),
            3 => f.position = [5000.0; 2],
            _ => f.channel = Channel::Magnetic,
        }
        p.fields.replace(vec![f]).unwrap();
        for tick in 0..120 {
            p.step_skeletons(camera, tick, 0.0, &[]);
        }
        let rig = p.props[0].skeleton.as_ref().unwrap();
        assert_eq!(rig.field_queries(), 0, "kind {kind}");
        assert_eq!(rig.load_rebuilds(), 0, "kind {kind}");
        assert!(!rig.field_active());
    }
}
#[test]
fn loaded_skeleton_reconstructs_material_loads_and_keeps_next_pose() {
    let (mut p, id) = tree();
    p.fields.replace(vec![source(6000.0)]).unwrap();
    for tick in 0..1800 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let saved = p.saved_props().into_iter().find(|p| p.id == id).unwrap();
    let mut q = Physics::new(20.0, 20.0);
    q.restore_prop(saved).unwrap();
    q.fields.replace(vec![source(6000.0)]).unwrap();
    for tick in 1800..1860 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
        q.step_skeletons([0.0; 2], tick, 0.0, &[]);
        for (a, b) in angles(&p).iter().zip(angles(&q)) {
            assert!((a - b).abs() < 0.0001);
        }
    }
    assert!(
        q.props[0]
            .skeleton
            .as_ref()
            .unwrap()
            .bones
            .iter()
            .all(|b| b.angle.is_finite() && b.angle.abs() <= 0.16)
    );
}

#[test]
fn weak_field_and_flow_add_once_to_the_same_joint_torque() {
    use strata_native::engine::flows::FlowSource;
    let mut cases: Vec<_> = (0..4).map(|_| tree().0).collect();
    for (i, p) in cases.iter_mut().enumerate() {
        if i & 1 != 0 {
            p.fields.replace(vec![source(10.0)]).unwrap();
        }
        if i & 2 != 0 {
            p.flows
                .replace(vec![FlowSource {
                    id: 1,
                    position: [200.0, 180.0],
                    radius: 400.0,
                    velocity: [3.0, 0.0],
                    influence: 1.0,
                    owner: None,
                }])
                .unwrap();
        }
        p.step_skeletons([0.0; 2], 0, 0.0, &[]);
    }
    let a: Vec<_> = cases.iter().map(angles).collect();
    let mut effect = 0.0f32;
    for i in 0..a[0].len() {
        let expected = a[1][i] + a[2][i] - a[0][i];
        effect = effect.max((a[3][i] - a[0][i]).abs());
        assert!((a[3][i] - expected).abs() < 0.0000001);
    }
    assert!(effect > 0.00000001);
}
#[test]
fn fallen_tree_does_not_receive_a_second_field_load_through_its_skin() {
    let (mut p, _) = tree();
    p.fields.replace(vec![source(6000.0)]).unwrap();
    p.step_skeletons([0.0; 2], 0, 0.0, &[]);
    let count = p.props[0].skeleton.as_ref().unwrap().field_queries();
    assert!(count > 0);
    p.props[0].passable = false;
    p.props[0].skeleton.as_mut().unwrap().fallen = true;
    for tick in 1..120 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    assert_eq!(p.props[0].skeleton.as_ref().unwrap().field_queries(), count);
}
