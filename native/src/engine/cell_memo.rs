//! Stack-only exact boolean probes for one immutable operation. No world lifetime.
use std::cell::Cell;
pub struct CellMemo {
    origin: [i32; 2],
    known: [Cell<u64>; 4],
    occupied: [Cell<u64>; 4],
}
impl CellMemo {
    pub fn new(origin: [i32; 2]) -> Self {
        Self {
            origin,
            known: std::array::from_fn(|_| Cell::new(0)),
            occupied: std::array::from_fn(|_| Cell::new(0)),
        }
    }
    #[inline]
    pub fn get_or_query(&self, x: i32, y: i32, query: impl FnOnce() -> bool) -> bool {
        let dx = (i64::from(x) - i64::from(self.origin[0])) as u64;
        let dy = (i64::from(y) - i64::from(self.origin[1])) as u64;
        if dx >= 16 || dy >= 16 {
            return query();
        }
        let slot = dy * 16 + dx;
        let word = (slot / 64) as usize;
        let bit = 1u64 << (slot % 64);
        let known = self.known[word].get();
        if known & bit != 0 {
            return self.occupied[word].get() & bit != 0;
        }
        let value = query();
        if value {
            self.occupied[word].set(self.occupied[word].get() | bit);
        }
        self.known[word].set(known | bit);
        value
    }
}
