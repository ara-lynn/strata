//! Select live tiled slots by geometry and coalesce their physical storage runs.
//! Slot keys are authoritative residency metadata, never material/field contents.
#[derive(Clone, Copy)]
pub struct SlotRuns {
    remaining: u64,
}
impl SlotRuns {
    pub fn new(mask: u64) -> Self {
        Self { remaining: mask }
    }
}
impl Iterator for SlotRuns {
    type Item = (usize, usize);
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let start = self.remaining.trailing_zeros();
        let count = (self.remaining >> start).trailing_ones();
        let end = start + count;
        self.remaining = if end == 64 {
            0
        } else {
            self.remaining & (!0u64 << end)
        };
        Some((start as usize, count as usize))
    }
}
/// Up to 64 live slots. Rectangles are half-open; keys and side are in grid units.
pub fn tagged_slots(
    rect: [i32; 4],
    side: i32,
    residents: impl IntoIterator<Item = (usize, [i32; 2])>,
) -> u64 {
    if side <= 0 || rect[0] >= rect[2] || rect[1] >= rect[3] {
        return 0;
    }
    let r = rect.map(i64::from);
    let side = i64::from(side);
    let mut mask = 0;
    for (slot, key) in residents {
        debug_assert!(slot < 64);
        if slot >= 64 {
            continue;
        }
        let x = i64::from(key[0]) * side;
        let y = i64::from(key[1]) * side;
        if r[0] < x + side && r[2] > x && r[1] < y + side && r[3] > y {
            mask |= 1u64 << slot;
        }
    }
    mask
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runs_cover_exact_bits_and_are_maximally_coalesced() {
        for mask in
            (0..=65535u64).chain([u64::MAX, 1u64 << 63, 0xffff0000ffff0000, 0x8000000000000001])
        {
            let runs: Vec<_> = SlotRuns::new(mask).collect();
            let actual: Vec<_> = runs
                .iter()
                .flat_map(|&(start, n)| start..start + n)
                .collect();
            let expected: Vec<_> = (0..64).filter(|i| mask & (1u64 << i) != 0).collect();
            assert_eq!(actual, expected);
            assert!(runs.windows(2).all(|r| r[0].0 + r[0].1 < r[1].0));
        }
    }
    #[test]
    fn tagged_selection_matches_cell_enumeration_across_negative_and_wrapped_keys() {
        let live: [(usize, [i32; 2]); 6] = [
            (0, [-2, -1]),
            (3, [0, 0]),
            (63, [7, 4]),
            (8, [8, 4]),
            (1, [1, 0]),
            (9, [2, 1]),
        ];
        for x in -11i32..35 {
            for y in -7i32..23 {
                for w in [0, 1, 4, 9] {
                    let rect = [x, y, x + w, y + 7];
                    let mut expected = 0;
                    for yy in rect[1]..rect[3] {
                        for xx in rect[0]..rect[2] {
                            for (slot, key) in live {
                                if key == [xx.div_euclid(4), yy.div_euclid(4)] {
                                    expected |= 1u64 << slot;
                                }
                            }
                        }
                    }
                    assert_eq!(tagged_slots(rect, 4, live), expected);
                }
            }
        }
        assert_eq!(
            tagged_slots(
                [i32::MAX - 1, i32::MAX - 1, i32::MAX, i32::MAX],
                4,
                [(63, [i32::MAX / 4, i32::MAX / 4])]
            ),
            1u64 << 63
        );
        assert_eq!(
            tagged_slots(
                [i32::MIN, i32::MIN, i32::MIN + 1, i32::MIN + 1],
                4,
                [(0, [i32::MIN / 4, i32::MIN / 4])]
            ),
            1
        );
    }
}
