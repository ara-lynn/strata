//! Persistent rigid constraints. Material/contact eligibility belongs to the caller.
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WeldSpec {
    pub a: u32,
    pub b: Option<u32>,
    pub anchor: Option<[i32; 3]>,
    /// Discrete supporting contacts; legacy saves use the primary anchor only.
    #[serde(default)]
    pub anchors: Vec<[i32; 3]>,
    pub frame_a: [f32; 3],
    pub frame_b: [f32; 3],
    #[serde(default = "legacy_limits")]
    pub limits: [f32; 2],
}
fn legacy_limits() -> [f32; 2] {
    [f32::MAX; 2]
}
struct Weld {
    spec: WeldSpec,
    handle: Option<ImpulseJointHandle>,
}
#[derive(Default)]
pub struct Welds {
    links: Vec<Weld>,
    ground: Option<RigidBodyHandle>,
    scratch: Vec<Weld>,
}
pub enum Body {
    Live(RigidBodyHandle),
    Dormant,
    Missing,
}
fn frame(p: &Pose) -> [f32; 3] {
    [p.translation.x, p.translation.y, p.rotation.angle()]
}
fn pose(p: [f32; 3]) -> Pose {
    Pose::new(Vector::new(p[0], p[1]), p[2])
}
impl Welds {
    pub fn body_pairs(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.links
            .iter()
            .filter_map(|w| w.spec.b.map(|b| (w.spec.a, b)))
    }
    pub fn specs(&self) -> Vec<WeldSpec> {
        self.links.iter().map(|w| w.spec.clone()).collect()
    }
    pub fn restore(&mut self, specs: Vec<WeldSpec>) -> anyhow::Result<()> {
        anyhow::ensure!(
            specs.len() <= 1024
                && specs.iter().all(|w| w.a > 0
                    && w.b != Some(w.a)
                    && w.b.is_some() != w.anchor.is_some()
                    && w.anchors.len() <= 256
                    && (w.b.is_none() || w.anchors.is_empty())
                    && w.limits.iter().all(|v| v.is_finite() && *v > 0.0)
                    && w.frame_a.iter().chain(&w.frame_b).all(|v| v.is_finite())),
            "invalid rigid welds"
        );
        self.links = specs
            .into_iter()
            .map(|spec| Weld { spec, handle: None })
            .collect();
        Ok(())
    }
    pub fn connect(
        &mut self,
        scene: &mut PhysicsWorld,
        a: u32,
        ha: RigidBodyHandle,
        b: Option<(u32, RigidBodyHandle)>,
        anchor: Option<[i32; 3]>,
        limits: [f32; 2],
    ) -> bool {
        if !limits.iter().all(|v| v.is_finite() && *v > 0.0) {
            return false;
        }
        if let Some(existing) = self
            .links
            .iter_mut()
            .find(|w| w.spec.a == a && w.spec.b == b.map(|v| v.0))
        {
            if let Some(at) = anchor {
                if existing.spec.anchors.is_empty() {
                    existing.spec.anchors.extend(existing.spec.anchor);
                }
                if existing.spec.anchors.len() < 256 && !existing.spec.anchors.contains(&at) {
                    existing.spec.anchors.push(at);
                }
            }
            return false;
        }
        if self.links.len() >= 1024
            || b.is_some_and(|(id, _)| id == a)
            || self.links.iter().any(|w| {
                (w.spec.a == a && w.spec.b == b.map(|v| v.0))
                    || b.is_some_and(|(id, _)| w.spec.a == id && w.spec.b == Some(a))
            })
        {
            return false;
        }
        let pa = *scene.bodies[ha].position();
        let (fa, fb) = if let Some((_, hb)) = b {
            (
                frame(&Pose::IDENTITY),
                frame(&(scene.bodies[hb].position().inverse() * pa)),
            )
        } else {
            (frame(&pa), frame(&Pose::IDENTITY))
        };
        let spec = WeldSpec {
            a,
            b: b.map(|v| v.0),
            anchor,
            anchors: anchor.into_iter().collect(),
            frame_a: fa,
            frame_b: fb,
            limits,
        };
        let handle = self.insert(scene, &spec, ha, b.map(|v| v.1));
        self.links.push(Weld {
            spec,
            handle: Some(handle),
        });
        true
    }
    fn insert(
        &mut self,
        scene: &mut PhysicsWorld,
        spec: &WeldSpec,
        ha: RigidBodyHandle,
        hb: Option<RigidBodyHandle>,
    ) -> ImpulseJointHandle {
        let (a, b) = if let Some(hb) = hb {
            (ha, hb)
        } else {
            let ground = *self
                .ground
                .get_or_insert_with(|| scene.insert_body(RigidBodyBuilder::fixed()));
            (ground, ha)
        };
        scene.insert_impulse_joint(
            a,
            b,
            FixedJointBuilder::new()
                .local_frame1(pose(spec.frame_a))
                .local_frame2(pose(spec.frame_b))
                .contacts_enabled(false),
        )
    }
    pub fn sync(
        &mut self,
        scene: &mut PhysicsWorld,
        mut body: impl FnMut(u32) -> Body,
        mut anchor: impl FnMut([i32; 3]) -> bool,
    ) {
        if self.links.is_empty() {
            return;
        }
        let mut retained = std::mem::take(&mut self.scratch);
        retained.clear();
        let mut old = std::mem::take(&mut self.links);
        for mut link in old.drain(..) {
            if let Some(h) = link.handle
                && let Some(j) = scene.impulse_joints.get(h)
                && (j.impulses[0].hypot(j.impulses[1]) > link.spec.limits[0]
                    || j.impulses[2].abs() > link.spec.limits[1])
            {
                scene.remove_impulse_joint(h);
                continue;
            }
            let a = body(link.spec.a);
            let b = link.spec.b.map(&mut body);
            let anchor_valid = if link.spec.anchors.is_empty() {
                link.spec.anchor.is_none_or(&mut anchor)
            } else {
                link.spec.anchors.retain(|&p| anchor(p));
                link.spec.anchor = link.spec.anchors.first().copied();
                !link.spec.anchors.is_empty()
            };
            let invalid =
                matches!(a, Body::Missing) || matches!(b, Some(Body::Missing)) || !anchor_valid;
            if invalid {
                if let Some(h) = link.handle {
                    scene.remove_impulse_joint(h);
                }
                continue;
            }
            let handles = match (a, b) {
                (Body::Live(a), Some(Body::Live(b))) => Some((a, Some(b))),
                (Body::Live(a), None) => Some((a, None)),
                _ => None,
            };
            if let Some((a, b)) = handles {
                if link
                    .handle
                    .is_some_and(|h| scene.impulse_joints.get(h).is_none())
                {
                    continue;
                }
                if link.handle.is_none() {
                    link.handle = Some(self.insert(scene, &link.spec, a, b));
                }
            } else if let Some(h) = link.handle.take() {
                scene.remove_impulse_joint(h);
            }
            retained.push(link);
        }
        self.links = retained;
        self.scratch = old;
    }
}
