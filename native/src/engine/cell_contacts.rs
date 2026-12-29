//! Exact rigid-shape/cell contacts, independent of materials and game objects.
use rapier2d::prelude::{ColliderHandle, Cuboid, PhysicsWorld, Pose, Vector};
use std::collections::HashMap;
const SIDE: i32 = 32;
fn pose(scene: &PhysicsWorld, h: ColliderHandle) -> Pose {
    let c = &scene.colliders[h];
    c.parent()
        .and_then(|p| {
            c.position_wrt_parent()
                .map(|q| *scene.bodies[p].position() * *q)
        })
        .unwrap_or(*c.position())
}
pub fn overlaps_cell(scene: &PhysicsWorld, h: ColliderHandle, x: i32, y: i32, scale: f32) -> bool {
    // Shrink by 0.001 cell: touching edges may support each other without overlap.
    let pixel = Cuboid::new(Vector::splat(0.499 / scale));
    let at = Pose::new(
        Vector::new((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale),
        0.0,
    );
    rapier2d::parry::query::intersection_test(
        &at,
        &pixel,
        &pose(scene, h),
        scene.colliders[h].shape(),
    )
    .is_ok_and(|hit| hit.intersecting)
}
/// Conservative inclusive-cell broad phase using the current parent pose,
/// including editor moves not yet propagated to Rapier's collider cache.
pub fn may_overlap_rect(
    scene: &PhysicsWorld,
    h: ColliderHandle,
    min: [i32; 2],
    max: [i32; 2],
    scale: f32,
) -> bool {
    let a = scene.colliders[h].shape().compute_aabb(&pose(scene, h));
    a.mins.x * scale <= (max[0] + 1) as f32 + 0.001
        && a.maxs.x * scale >= min[0] as f32 - 0.001
        && a.mins.y * scale <= (max[1] + 1) as f32 + 0.001
        && a.maxs.y * scale >= min[1] as f32 - 0.001
}
#[derive(Default)]
pub struct CellContacts {
    bins: HashMap<(i32, i32), Vec<ColliderHandle>>,
    scale: f32,
}
impl CellContacts {
    /// The caller selects eligible colliders. Sensors are excluded here defensively.
    pub fn rebuild(
        &mut self,
        scene: &PhysicsWorld,
        handles: impl Iterator<Item = ColliderHandle>,
        scale: f32,
    ) {
        self.scale = scale;
        for list in self.bins.values_mut() {
            list.clear();
        }
        for h in handles {
            let c = &scene.colliders[h];
            if c.is_sensor() {
                continue;
            }
            let a = c.shape().compute_aabb(&pose(scene, h));
            for y in (a.mins.y * scale / SIDE as f32).floor() as i32
                ..=(a.maxs.y * scale / SIDE as f32).floor() as i32
            {
                for x in (a.mins.x * scale / SIDE as f32).floor() as i32
                    ..=(a.maxs.x * scale / SIDE as f32).floor() as i32
                {
                    self.bins.entry((x, y)).or_default().push(h);
                }
            }
        }
        self.bins.retain(|_, list| !list.is_empty());
    }
    /// Conservative broad phase over inclusive integer cells. A populated bin
    /// may be a false positive; an empty result proves no indexed shape overlaps.
    pub fn may_overlap_cells(&self, min: [i32; 2], max: [i32; 2]) -> bool {
        (min[1].div_euclid(SIDE)..=max[1].div_euclid(SIDE)).any(|y| {
            (min[0].div_euclid(SIDE)..=max[0].div_euclid(SIDE))
                .any(|x| self.bins.get(&(x, y)).is_some_and(|list| !list.is_empty()))
        })
    }
    pub fn overlaps(&self, scene: &PhysicsWorld, x: i32, y: i32) -> bool {
        self.bins
            .get(&(x.div_euclid(SIDE), y.div_euclid(SIDE)))
            .is_some_and(|list| {
                list.iter()
                    .any(|&h| overlaps_cell(scene, h, x, y, self.scale))
            })
    }
}
