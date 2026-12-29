//! Bounded snapshots of prescribed translating boundaries, not a finite-mass solver.
use bytemuck::{Pod, Zeroable};

pub const LIMIT: usize = 32;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Translation {
    /// Previous centre xy, exact half extents xy.
    pub start: [f32; 4],
    /// Current centre xy, measured surface velocity xy.
    pub end: [f32; 4],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    pub id: u32,
    pub center: [f32; 2],
    /// Conservative bounds for every obstacle, including unsupported shapes.
    pub half: [f32; 2],
    pub exact_box: bool,
}
#[derive(Default)]
pub struct History {
    tick: Option<u64>,
    previous: Vec<Boundary>,
    matched: Vec<Option<Boundary>>,
    valid: bool,
    batch: [Translation; LIMIT],
    count: usize,
}
fn bounds(a: Boundary, b: Boundary) -> [f32; 4] {
    std::array::from_fn(|k| {
        let axis = k % 2;
        if k < 2 {
            (a.center[axis] - a.half[axis]).min(b.center[axis] - b.half[axis]) - 1.0
        } else {
            (a.center[axis] + a.half[axis]).max(b.center[axis] + b.half[axis]) + 1.0
        }
    })
}
impl History {
    /// No interpolation across missing/paused/repeated ticks. Overflow rejects
    /// the entire analytic batch; the caller retains its general collision path.
    pub fn update(
        &mut self,
        tick: u64,
        encoded: u64,
        all: &[Boundary],
        enabled: bool,
    ) -> ([Translation; LIMIT], usize) {
        let mut result = [Translation::default(); LIMIT];
        let mut count = 0;
        if self.tick == Some(tick) {
            if self.previous != all {
                self.previous.clear();
                self.previous.extend_from_slice(all);
                self.valid = false;
                self.count = 0;
            }
            if enabled && self.valid && encoded.checked_add(1) == Some(tick) {
                return (self.batch, self.count);
            }
            return (result, 0);
        }
        if enabled
            && self.valid
            && self.tick == Some(encoded)
            && encoded.checked_add(1) == Some(tick)
        {
            self.matched.clear();
            self.matched.extend(
                all.iter()
                    .map(|b| self.previous.iter().find(|a| a.id == b.id).copied()),
            );
            for (i, &b) in all.iter().enumerate() {
                let Some(a) = self.matched[i] else { continue };
                if !a.exact_box || !b.exact_box || a.half != b.half || a.center == b.center {
                    continue;
                }
                if !(0..2).all(|k| {
                    a.center[k].is_finite()
                        && b.center[k].is_finite()
                        && (b.center[k] - a.center[k]).abs() <= 64.0
                        && b.half[k].is_finite()
                        && b.half[k] > 0.0
                }) {
                    continue;
                }
                let sweep = bounds(a, b);
                // Do not erase another obstacle's raster mask under this box.
                // Unsupported shapes must supply conservative swept bounds.
                let isolated =
                    all.iter()
                        .enumerate()
                        .filter(|(_, o)| o.id != b.id)
                        .all(|(j, &o)| {
                            let Some(old) = self.matched[j] else {
                                return false;
                            };
                            let other = bounds(old, o);
                            sweep[2] < other[0]
                                || other[2] < sweep[0]
                                || sweep[3] < other[1]
                                || other[3] < sweep[1]
                        });
                if !isolated {
                    continue;
                }
                if count == LIMIT {
                    count = 0;
                    break;
                }
                result[count] = Translation {
                    start: [a.center[0], a.center[1], a.half[0], a.half[1]],
                    end: [
                        b.center[0],
                        b.center[1],
                        (b.center[0] - a.center[0]) * 60.0,
                        (b.center[1] - a.center[1]) * 60.0,
                    ],
                };
                count += 1;
            }
        }
        self.previous.clear();
        self.previous.extend_from_slice(all);
        self.tick = Some(tick);
        self.valid = true;
        self.batch = result;
        self.count = count;
        (result, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn box_at(id: u32, x: f32) -> Boundary {
        Boundary {
            id,
            center: [x, 100.0],
            half: [2.0, 8.0],
            exact_box: true,
        }
    }
    #[test]
    fn consecutive_snapshots_measure_motion_without_extrapolation() {
        let mut h = History::default();
        assert_eq!(h.update(10, 9, &[box_at(1, 100.0)], true).1, 0);
        let (t, n) = h.update(11, 10, &[box_at(1, 120.0)], true);
        assert_eq!(n, 1);
        assert_eq!(t[0].start, [100.0, 100.0, 2.0, 8.0]);
        assert_eq!(t[0].end, [120.0, 100.0, 1200.0, 0.0]);
    }
    #[test]
    fn pause_gap_and_unencoded_snapshot_cannot_replay_a_sweep() {
        let mut h = History::default();
        h.update(1, 0, &[box_at(1, 100.0)], true);
        assert_eq!(h.update(1, 1, &[box_at(1, 110.0)], true).1, 0);
        // Editing a body while paused invalidates the next swept interval.
        assert_eq!(h.update(2, 1, &[box_at(1, 120.0)], true).1, 0);
        assert_eq!(h.update(4, 2, &[box_at(1, 130.0)], true).1, 0);
        assert_eq!(h.update(5, 2, &[box_at(1, 140.0)], true).1, 0);
    }
    #[test]
    fn repeated_prepare_before_encode_retains_the_same_batch() {
        let mut h = History::default();
        h.update(1, 0, &[box_at(1, 100.0)], true);
        let first = h.update(2, 1, &[box_at(1, 120.0)], true);
        let again = h.update(2, 1, &[box_at(1, 120.0)], true);
        assert_eq!(again.1, 1);
        assert_eq!(again.0[0].end, first.0[0].end);
        assert_eq!(h.update(2, 2, &[box_at(1, 120.0)], true).1, 0);
    }
    #[test]
    fn masks_of_overlapping_or_new_obstacles_are_never_filtered() {
        let mut h = History::default();
        h.update(1, 0, &[box_at(1, 100.0), box_at(2, 115.0)], true);
        assert_eq!(
            h.update(2, 1, &[box_at(1, 120.0), box_at(2, 115.0)], true)
                .1,
            0
        );
        assert_eq!(
            h.update(3, 2, &[box_at(1, 140.0), box_at(3, 300.0)], true)
                .1,
            0
        );
    }
    #[test]
    fn distant_unsupported_geometry_does_not_disable_translation() {
        let mut h = History::default();
        let mut other = box_at(2, 300.0);
        other.exact_box = false;
        h.update(1, 0, &[box_at(1, 100.0), other], false);
        assert_eq!(h.update(2, 1, &[box_at(1, 120.0), other], true).1, 1);
    }
    #[test]
    fn overflow_is_whole_batch_fallback() {
        let mut h = History::default();
        let old: Vec<_> = (0..33).map(|i| box_at(i, i as f32 * 30.0)).collect();
        let new: Vec<_> = old
            .iter()
            .copied()
            .map(|mut b| {
                b.center[0] += 1.0;
                b
            })
            .collect();
        h.update(1, 0, &old, true);
        assert_eq!(h.update(2, 1, &new, true).1, 0);
    }
    #[test]
    fn rotation_resize_and_teleport_keep_general_collision_path() {
        for mode in 0..3 {
            let mut h = History::default();
            h.update(1, 0, &[box_at(1, 100.0)], true);
            let mut b = box_at(1, 120.0);
            match mode {
                0 => b.exact_box = false,
                1 => b.half[0] = 3.0,
                _ => b.center[0] = 200.0,
            }
            assert_eq!(h.update(2, 1, &[b], true).1, 0);
        }
    }
}
