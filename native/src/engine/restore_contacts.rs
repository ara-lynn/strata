//! Cold contact initialization without integration. Preserve saved sleep only in
//! contact/joint components anchored to fixed geometry and containing no active body.
use rapier2d::prelude::*;
use std::collections::{HashMap, VecDeque};

#[derive(Default, Debug)]
pub struct Report {
    pub preserved: usize,
    pub woken: usize,
}
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
pub fn initialize(scene: &mut PhysicsWorld) -> Report {
    // Their support graphs need separate reconstruction. Leave those scenes on
    // the normal cold pipeline rather than consuming notifications incompletely.
    if scene.multibody_joints.iter().next().is_some()
        || scene.soft_bodies.iter().next().is_some()
        || scene.impulse_joints.iter().any(|(_, joint)| {
            joint.data.is_enabled()
                && (!joint
                    .data
                    .locked_axes
                    .contains(JointAxesMask::LOCKED_FIXED_AXES)
                    || !joint.data.motor_axes.is_empty()
                    || *scene.bodies[joint.body1()].position() * joint.data.local_frame1
                        != *scene.bodies[joint.body2()].position() * joint.data.local_frame2)
        })
    {
        return Report::default();
    }
    let states: Vec<_> = scene
        .bodies
        .iter()
        .map(|(h, b)| (h, b.is_sleeping()))
        .collect();
    let dynamic: HashMap<_, _> = states
        .iter()
        .filter(|(h, _)| {
            let b = &scene.bodies[*h];
            b.is_enabled() && b.is_dynamic()
        })
        .enumerate()
        .map(|(i, (h, _))| (*h, i))
        .collect();
    scene.detect_collisions(&(), &());
    let mut parent: Vec<_> = (0..dynamic.len()).collect();
    let mut supported = vec![false; dynamic.len()];
    let mut support_edges = vec![Vec::new(); dynamic.len()];
    let mut quiet = vec![true; dynamic.len()];
    for &(h, sleeping) in &states {
        if let Some(&i) = dynamic.get(&h) {
            quiet[i] = sleeping;
        }
    }
    let mut link = |a: Option<RigidBodyHandle>,
                    b: Option<RigidBodyHandle>,
                    supports_a: bool,
                    supports_b: bool| {
        let ia = a.and_then(|h| dynamic.get(&h).copied());
        let ib = b.and_then(|h| dynamic.get(&h).copied());
        match (ia, ib) {
            (Some(a), Some(b)) => {
                if supports_b {
                    support_edges[a].push(b);
                }
                if supports_a {
                    support_edges[b].push(a);
                }
                let a = root(&mut parent, a);
                let b = root(&mut parent, b);
                if a != b {
                    parent[b] = a;
                    quiet[a] &= quiet[b];
                }
            }
            (Some(i), None) | (None, Some(i)) => {
                let other = if ia.is_some() { b } else { a };
                let stable = other.is_none_or(|h| {
                    let b = &scene.bodies[h];
                    b.is_enabled()
                        && (b.is_fixed() || b.is_kinematic())
                        && b.linvel() == Vector::ZERO
                        && b.angvel() == 0.0
                        && b.next_position() == b.position()
                });
                let r = root(&mut parent, i);
                supported[i] |= stable && if ia.is_some() { supports_a } else { supports_b };
                quiet[r] &= stable;
            }
            _ => {}
        }
    };
    let up = -scene.gravity.normalize_or_zero();
    for pair in scene.narrow_phase.contact_pairs() {
        if pair.has_any_active_contact() {
            let a = &scene.colliders[pair.collider1];
            let b = &scene.colliders[pair.collider2];
            if a.is_enabled() && b.is_enabled() && !a.is_sensor() && !b.is_sensor() {
                let mut allows = [false; 2];
                let mut coupled = false;
                for manifold in pair.solver_manifolds() {
                    let data = &manifold.data;
                    if data.solver_contacts.is_empty()
                        || !data
                            .solver_flags
                            .contains(SolverFlags::COMPUTE_RIGID_IMPULSES)
                    {
                        continue;
                    }
                    coupled = true;
                    // A single contact must be able to oppose gravity within its
                    // actual Coulomb cone. Wall-only touches cannot support weight.
                    let p = data.normal.dot(up);
                    let cone = 1.0 + data.friction * data.friction;
                    if up.length_squared() > 0.0
                        && data.friction.is_finite()
                        && data.friction >= 0.0
                        && p * p * cone >= up.length_squared()
                    {
                        allows[0] |= p < 0.0;
                        allows[1] |= p > 0.0;
                    }
                }
                if coupled {
                    link(a.parent(), b.parent(), allows[0], allows[1]);
                }
            }
        }
    }
    for (_, joint) in scene.impulse_joints.iter() {
        if joint.data.is_enabled() {
            link(Some(joint.body1()), Some(joint.body2()), true, true);
        }
    }
    let mut queue: VecDeque<_> = supported
        .iter()
        .enumerate()
        .filter_map(|(i, &ok)| ok.then_some(i))
        .collect();
    while let Some(i) = queue.pop_front() {
        for &next in &support_edges[i] {
            if !supported[next] {
                supported[next] = true;
                queue.push_back(next);
            }
        }
    }
    let mut eligible = vec![true; dynamic.len()];
    for (i, &ok) in supported.iter().enumerate() {
        let r = root(&mut parent, i);
        eligible[r] &= ok && quiet[r];
    }
    let mut report = Report::default();
    for (h, sleeping) in states {
        // Indexing mutably also registers bodies for the next physics pipeline:
        // collision-only detection consumed their original creation notifications.
        let b = &mut scene.bodies[h];
        if sleeping && let Some(&i) = dynamic.get(&h) {
            let r = root(&mut parent, i);
            if eligible[r] {
                b.sleep();
                report.preserved += 1;
            } else {
                b.wake_up(true);
                report.woken += 1;
            }
        }
    }
    report
}
