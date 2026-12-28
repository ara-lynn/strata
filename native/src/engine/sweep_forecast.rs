//! A bounded authoritative cell forecast. Reuse only its actually inspected cells.
use super::grid_traversal::trace;
#[derive(Clone, Copy, Debug)]
pub struct SweepForecast {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// First uninspected cell (a blocker or a reported contact).
    pub stop: Option<[i32; 2]>,
}
impl SweepForecast {
    pub fn covers(self, from: [f32; 2], to: [f32; 2]) -> bool {
        self.covers_prefix(from, to, None)
    }
    /// The caller resolves the terminal contact; all cells before it still need authority.
    pub fn covers_before(self, from: [f32; 2], to: [f32; 2], contact: [i32; 2]) -> bool {
        self.covers_prefix(from, to, Some(contact))
    }
    fn covers_prefix(self, from: [f32; 2], to: [f32; 2], contact: Option<[i32; 2]>) -> bool {
        if !self
            .from
            .into_iter()
            .chain(self.to)
            .chain(from)
            .chain(to)
            .all(f32::is_finite)
            || (0..2)
                .any(|i| (self.to[i] - self.from[i]).abs() > 32.0 || (to[i] - from[i]).abs() > 8.0)
        {
            return false;
        }
        let mut cells = [[0; 2]; 128];
        let mut count = 0;
        let mut overflow = false;
        trace(self.from, self.to, |cell| {
            if Some(cell) == self.stop {
                return true;
            }
            if count == cells.len() {
                overflow = true;
                return true;
            }
            cells[count] = cell;
            count += 1;
            false
        });
        let mut unknown = overflow;
        trace(from, to, |cell| {
            if Some(cell) == contact {
                return true;
            }
            if !cells[..count].contains(&cell) {
                unknown = true;
                return true;
            }
            false
        });
        !unknown
    }
}
