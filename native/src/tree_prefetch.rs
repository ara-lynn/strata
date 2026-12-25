//! Optional bounded preparation cache. No world edits, IDs or Rapier handles on the worker.
use crate::{
    fracture::Raster,
    skeleton::Skeleton,
    vegetation::{shrub_raster, tree_raster},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TreeKey {
    pub x: i32,
    pub floor: i32,
    pub height: i32,
    pub seed: u32,
}
pub(crate) struct PreparedTree {
    pub raster: Raster,
    pub skeleton: Option<Skeleton>,
}
impl PreparedTree {
    pub fn build(key: TreeKey) -> Self {
        let mut raster = if key.height < 80 {
            shrub_raster(key.x, key.floor, key.height, key.seed)
        } else {
            tree_raster(key.x, key.floor, key.height, key.seed)
        };
        raster.infer_trunk();
        raster.normalize_trunk_mask();
        let root = [
            (key.x - raster.origin[0]).max(0) as usize,
            (key.floor - raster.origin[1] - 1).max(0) as usize,
        ];
        let skeleton = Skeleton::from_raster(&raster, Some(root));
        Self { raster, skeleton }
    }
}
struct Worker {
    sender: mpsc::SyncSender<TreeKey>,
    result: mpsc::Receiver<(TreeKey, PreparedTree)>,
    stopped: Arc<AtomicBool>,
}
impl Worker {
    fn new() -> Option<Self> {
        let (sender, jobs) = mpsc::sync_channel(4);
        let (done, result) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        thread::Builder::new()
            .name("strata-tree-prefetch".into())
            .spawn(move || {
                while let Ok(key) = jobs.recv() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let tree = PreparedTree::build(key);
                    if stop.load(Ordering::Relaxed) || done.send((key, tree)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            sender,
            result,
            stopped,
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(crate) struct TreePrefetch {
    worker: Option<Worker>,
    failed: bool,
    pending: HashSet<TreeKey>,
    ready: HashMap<TreeKey, PreparedTree>,
    pub hits: u64,
    pub misses: u64,
}
impl TreePrefetch {
    pub fn maintain(&mut self, camera: [f32; 2], planted: &HashSet<i32>) {
        let near = |k: &TreeKey| {
            !planted.contains(&k.x)
                && k.x as f32 >= camera[0] - 240.0
                && k.x as f32 <= camera[0] + 1050.0
        };
        if let Some(worker) = &self.worker {
            for _ in 0..4 {
                let Ok((key, tree)) = worker.result.try_recv() else {
                    break;
                };
                self.pending.remove(&key);
                if near(&key) {
                    self.ready.insert(key, tree);
                }
            }
        }
        self.ready.retain(|k, _| near(k));
    }
    pub fn has_capacity(&self) -> bool {
        self.pending.len() < 4 && self.ready.len() + self.pending.len() < 12 && !self.failed
    }
    pub fn request(&mut self, key: TreeKey) {
        if !self.has_capacity() || self.ready.contains_key(&key) || self.pending.contains(&key) {
            return;
        }
        if self.worker.is_none() {
            self.worker = Worker::new();
            self.failed = self.worker.is_none();
        }
        if let Some(worker) = &self.worker
            && worker.sender.try_send(key).is_ok()
        {
            self.pending.insert(key);
        }
    }
    pub fn take(&mut self, key: TreeKey) -> Option<PreparedTree> {
        let tree = self.ready.remove(&key);
        if tree.is_some() {
            self.hits += 1;
        } else {
            self.misses += 1;
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::Physics,
        vegetation::{TreeShape, tree_raster_variant},
    };
    fn same_tree(key: TreeKey) {
        let raster = if key.height < 80 {
            shrub_raster(key.x, key.floor, key.height, key.seed)
        } else {
            tree_raster(key.x, key.floor, key.height, key.seed)
        };
        let mut a = Physics::new(0.0, 0.0);
        let mut b = Physics::new(0.0, 0.0);
        a.make_tree(raster, [key.x as f32, key.floor as f32], false)
            .unwrap();
        b.make_prepared_tree(
            PreparedTree::build(key),
            [key.x as f32, key.floor as f32],
            false,
        )
        .unwrap();
        let x = a.props[0].raster.as_ref().unwrap();
        let y = b.props[0].raster.as_ref().unwrap();
        assert_eq!(x.cells, y.cells);
        assert_eq!(x.colors, y.colors);
        assert_eq!(x.trunk, y.trunk);
        assert_eq!(a.props[0].root, b.props[0].root);
        let a = a.props[0].skeleton.as_mut().unwrap();
        let b = b.props[0].skeleton.as_mut().unwrap();
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        for (i, bone) in a.bones.iter_mut().enumerate() {
            bone.angle = (i as f32 * 0.29).sin() * 0.08;
        }
        for (i, bone) in b.bones.iter_mut().enumerate() {
            bone.angle = (i as f32 * 0.29).sin() * 0.08;
        }
        a.pose();
        b.pose();
        assert_eq!(a.grid, b.grid);
    }
    #[test]
    fn prepared_tree_keeps_pixels_mass_skin_and_deformed_pose_exact() {
        for (height, seed) in [(30, 137), (180, 137), (310, 241), (420, 89)] {
            same_tree(TreeKey {
                x: 2400,
                floor: 1200,
                height,
                seed,
            });
        }
    }
    #[test]
    fn queue_is_bounded_and_hits_do_not_depend_on_world_mutation() {
        let mut cache = TreePrefetch::default();
        for x in 2200..2232 {
            cache.request(TreeKey {
                x,
                floor: 1100,
                height: 30,
                seed: 137,
            });
        }
        assert_eq!(cache.pending.len(), 4);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while !cache.pending.is_empty() && std::time::Instant::now() < deadline {
            cache.maintain([2000.0, 900.0], &HashSet::new());
            std::thread::yield_now();
        }
        assert!(cache.pending.is_empty());
        assert_eq!(cache.ready.len(), 4);
        assert!(
            cache
                .take(TreeKey {
                    x: 2200,
                    floor: 1100,
                    height: 30,
                    seed: 137
                })
                .is_some()
        );
        assert_eq!(cache.hits, 1);
        cache.maintain([6000.0, 2000.0], &HashSet::new());
        assert!(cache.ready.is_empty());
    }
    #[test]
    fn trunk_normalization_matches_the_insertion_rule_for_thin_wood() {
        let mut r = tree_raster_variant(100, 300, 100, 137, TreeShape::Straight, true);
        r.trunk.fill(0);
        r.normalize_trunk_mask();
        for (i, mat) in r.cells.iter().enumerate() {
            assert_eq!(r.trunk[i] != 0, matches!(mat, 8 | 15));
        }
    }
}
