//! Linear-time reduction of point loads in a topologically ordered joint tree.
//! Coordinates and units belong to the caller; root joints are fixed.
#[derive(Clone, Copy, Debug, Default)]
pub struct JointLoad {
    pub parent: usize,
    pub anchor: [f32; 2],
    pub point: [f32; 2],
    pub force: [f32; 2],
}
fn moment(a: [f32; 2], b: [f32; 2], force: [f32; 2]) -> f32 {
    (a[0] - b[0]) * force[1] - (a[1] - b[1]) * force[0]
}
/// Scratch/output slices are reused. Every non-root parent must precede its child.
pub fn reduce(loads: &[JointLoad], torques: &mut [f32], forces: &mut [[f32; 2]]) {
    assert_eq!(loads.len(), torques.len());
    assert_eq!(loads.len(), forces.len());
    for (i, load) in loads.iter().enumerate() {
        torques[i] = moment(load.point, load.anchor, load.force);
        forces[i] = load.force;
    }
    for i in (0..loads.len()).rev() {
        let parent = loads[i].parent;
        if parent == usize::MAX {
            continue;
        }
        assert!(parent < i, "joint parent must precede child");
        torques[parent] += torques[i] + moment(loads[i].anchor, loads[parent].anchor, forces[i]);
        forces[parent][0] += forces[i][0];
        forces[parent][1] += forces[i][1];
    }
}
