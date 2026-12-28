use rapier2d::prelude::*;
use strata_native::{
    engine::{
        flows::{FlowSource, Flows},
        joint_loads::{JointLoad, reduce},
    },
    fracture::{Raster, Voxel},
    physics::Physics,
    skeleton::Skeleton,
};
fn fixture() -> Raster {
    let mut v = Vec::new();
    for y in 160..270 {
        for x in 97..104 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 180..184 {
        for x in 100..176 {
            v.push(Voxel { x, y, mat: 8 });
        }
    }
    for y in 165..180 {
        for x in 156..183 {
            v.push(Voxel { x, y, mat: 14 });
        }
    }
    Raster::from_full_voxels(&v).unwrap()
}
fn flow(speed: f32) -> FlowSource {
    FlowSource {
        id: 1,
        position: [140.0, 200.0],
        radius: 180.0,
        velocity: [speed, 0.0],
        influence: 1.0,
        owner: None,
    }
}
fn tree() -> (Physics, u32) {
    let mut p = Physics::new(20.0, 20.0);
    let id = p.make_tree(fixture(), [100.0, 270.0], false).unwrap();
    (p, id)
}
#[test]
fn linear_joint_reduction_matches_each_load_walk_and_preserves_parent_moment() {
    let loads: Vec<_> = (0..240)
        .map(|i| JointLoad {
            parent: if i == 0 { usize::MAX } else { (i - 1) / 2 },
            anchor: [i as f32 * 0.71, (i % 17) as f32 * 1.3],
            point: [i as f32 * 0.71 + 2.0, (i % 17) as f32 * 1.3 + 3.0],
            force: [(i % 7) as f32 * 0.1 - 0.3, (i % 11) as f32 * 0.1 - 0.5],
        })
        .collect();
    let mut torques = vec![0.0; loads.len()];
    let mut forces = vec![[0.0; 2]; loads.len()];
    reduce(&loads, &mut torques, &mut forces);
    let mut reference = vec![0.0; loads.len()];
    for (i, l) in loads.iter().enumerate() {
        let mut j = i;
        loop {
            reference[j] += (l.point[0] - loads[j].anchor[0]) * l.force[1]
                - (l.point[1] - loads[j].anchor[1]) * l.force[0];
            if loads[j].parent == usize::MAX {
                break;
            }
            j = loads[j].parent;
        }
    }
    for (a, b) in torques.iter().zip(reference) {
        assert!((a - b).abs() < 0.002, "{a} vs {b}");
    }
}
#[test]
fn constant_flow_settles_reuses_samples_and_changes_release_the_pose() {
    let (mut p, id) = tree();
    p.flows.replace(vec![flow(80.0)]).unwrap();
    for tick in 0..1800 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let rig = p.props[0].skeleton.as_ref().unwrap();
    assert!(rig.bones.iter().skip(1).any(|b| b.angle.abs() > 0.001));
    let speed = rig
        .bones
        .iter()
        .map(|b| b.velocity.abs())
        .fold(0.0, f32::max);
    assert!(speed < 0.0001, "constant flow oscillation {speed}");
    let queries = rig.flow_queries();
    let grid = rig.grid.clone();
    for tick in 1800..1920 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let rig = p.props[0].skeleton.as_ref().unwrap();
    assert_eq!(
        queries,
        rig.flow_queries(),
        "settled flow kept querying sources"
    );
    assert_eq!(grid, rig.grid, "settled skin moved");
    p.flows.replace(vec![flow(-80.0)]).unwrap();
    p.step_skeletons([0.0; 2], 1920, 0.0, &[]);
    assert!(p.props[0].skeleton.as_ref().unwrap().flow_queries() > queries);
    assert_ne!(p.props[0].skeleton.as_ref().unwrap().grid, grid);
    p.flows
        .replace(vec![FlowSource {
            owner: Some(id),
            ..flow(2000.0)
        }])
        .unwrap();
    p.step_skeletons([0.0; 2], 1921, 0.0, &[]);
    assert!(!p.props[0].skeleton.as_ref().unwrap().flow_active());
}
#[test]
fn offscreen_disabled_and_distant_trees_do_not_query_bones() {
    let (mut p, _) = tree();
    p.flows.replace(vec![flow(200.0)]).unwrap();
    p.step_skeletons([5000.0; 2], 0, 0.0, &[]);
    assert_eq!(p.props[0].skeleton.as_ref().unwrap().flow_queries(), 0);
    p.props[0].physics_enabled = false;
    p.step_skeletons([0.0; 2], 1, 0.0, &[]);
    assert_eq!(p.props[0].skeleton.as_ref().unwrap().flow_queries(), 0);
    p.props[0].physics_enabled = true;
    p.flows
        .replace(vec![FlowSource {
            position: [5000.0; 2],
            ..flow(200.0)
        }])
        .unwrap();
    p.step_skeletons([0.0; 2], 2, 0.0, &[]);
    assert_eq!(p.props[0].skeleton.as_ref().unwrap().flow_queries(), 0);
}
#[test]
fn incremental_leaf_removal_matches_a_rebound_material_summary() {
    let mut r = fixture();
    let root = Some([(100 - r.origin[0]) as usize, r.height - 1]);
    let mut edited = Skeleton::from_raster(&r, root).unwrap();
    let mut rebound = edited.clone();
    for i in 0..r.cells.len() {
        if r.cells[i] == 14 {
            edited.material_changed(r.width, i, 14, 0);
            r.cells[i] = 0;
        }
    }
    rebound.bind(&r);
    let mut flows = Flows::default();
    flows.replace(vec![flow(300.0)]).unwrap();
    let pose = Pose::translation(
        (r.origin[0] as f32 + r.width as f32 * 0.5) / 16.0,
        (r.origin[1] as f32 + r.height as f32 * 0.5) / 16.0,
    );
    for tick in 0..20 {
        for rig in [&mut edited, &mut rebound] {
            rig.prepare_flow(&flows, pose, 7, tick);
            rig.step([0.0; 2], [0.0; 2], &[], 0.0);
        }
    }
    for (a, b) in edited.bones.iter().zip(&rebound.bones) {
        assert!((a.angle - b.angle).abs() < 0.00001);
    }
}
#[test]
fn strong_flow_is_bounded_and_saved_pose_restores_without_a_flow_kick() {
    let (mut p, id) = tree();
    p.flows.replace(vec![flow(2000.0)]).unwrap();
    for tick in 0..800 {
        p.step_skeletons([0.0; 2], tick, 0.0, &[]);
    }
    let rig = p.props[0].skeleton.as_ref().unwrap();
    assert!(
        rig.bones
            .iter()
            .all(|b| b.angle.is_finite() && b.velocity.is_finite() && b.angle.abs() <= 0.16)
    );
    let saved = p.saved_props().into_iter().find(|p| p.id == id).unwrap();
    let mut q = Physics::new(20.0, 20.0);
    q.restore_prop(saved).unwrap();
    q.flows.replace(vec![flow(2000.0)]).unwrap();
    p.step_skeletons([0.0; 2], 800, 0.0, &[]);
    q.step_skeletons([0.0; 2], 800, 0.0, &[]);
    for (a, b) in p.props[0]
        .skeleton
        .as_ref()
        .unwrap()
        .bones
        .iter()
        .zip(&q.props[0].skeleton.as_ref().unwrap().bones)
    {
        assert!((a.angle - b.angle).abs() < 0.0001);
    }
}
