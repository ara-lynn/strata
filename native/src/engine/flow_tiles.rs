//! Exact numerical kernels and bounded candidate lists for a 512px moving window.
use super::flows::Flows;
pub const HEADERS: usize = 128;
pub const REFERENCES: usize = HEADERS + 25;
pub const ROWS: usize = REFERENCES + 3200 / 8;
/// Nonoverlapping local rectangles newly exposed by a 512px window translation.
pub fn exposed_rects(old: Option<[i32; 2]>, next: [i32; 2], full: bool) -> ([[i32; 4]; 2], usize) {
    let mut out = [[0; 4]; 2];
    let Some(old) = old.filter(|_| !full) else {
        out[0] = [0, 0, 512, 512];
        return (out, 1);
    };
    let d = [next[0] - old[0], next[1] - old[1]];
    if d.iter().any(|v| v.abs() >= 512) {
        out[0] = [0, 0, 512, 512];
        return (out, 1);
    }
    let mut count = 0;
    if d[0] != 0 {
        out[count] = [if d[0] > 0 { 512 - d[0] } else { 0 }, 0, d[0].abs(), 512];
        count += 1;
    }
    if d[1] != 0 {
        out[count] = [
            (-d[0]).max(0),
            if d[1] > 0 { 512 - d[1] } else { 0 },
            512 - d[0].abs(),
            d[1].abs(),
        ];
        count += 1;
    }
    (out, count)
}
#[derive(Default)]
pub struct FlowTiles {
    pub table: Vec<[f32; 8]>,
    pub origin: [i32; 2],
    pub active: bool,
    revision: Option<u64>,
    bins: Vec<Vec<u32>>,
    references: Vec<u32>,
}
impl FlowTiles {
    pub fn invalidate(&mut self) {
        self.revision = None;
    }
    /// Returns true only when the packed table changed. The field is exact per pixel;
    /// 128px bins only reject irrelevant analytical kernels.
    pub fn prepare(&mut self, flows: &Flows, window: [i32; 2]) -> bool {
        let origin = window.map(|p| p.div_euclid(128));
        if self.revision == Some(flows.revision()) && self.origin == origin {
            return false;
        }
        self.origin = origin;
        self.revision = Some(flows.revision());
        self.active = false;
        if flows.is_empty() {
            return true;
        }
        self.table.resize(ROWS, [0.0; 8]);
        self.table.fill([0.0; 8]);
        self.bins.resize_with(25, Vec::new);
        for b in &mut self.bins {
            b.clear();
        }
        for (i, k) in flows.kernels().iter().enumerate() {
            self.table[i] = [
                k.position[0],
                k.position[1],
                k.inv_radius2,
                k.weight,
                k.weighted_velocity[0],
                k.weighted_velocity[1],
                0.0,
                0.0,
            ];
            let radius = k.inv_radius2.sqrt().recip() + 1.0;
            // div_euclid is required for fields partly outside the positive world.
            let lo = std::array::from_fn::<_, 2, _>(|a| {
                ((k.position[a] - radius).floor() as i32)
                    .div_euclid(128)
                    .max(origin[a])
            });
            let hi = std::array::from_fn::<_, 2, _>(|a| {
                ((k.position[a] + radius).floor() as i32)
                    .div_euclid(128)
                    .min(origin[a] + 4)
            });
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    self.bins[((y - origin[1]) * 5 + x - origin[0]) as usize].push(i as u32);
                    self.active = true;
                }
            }
        }
        self.references.clear();
        for (i, bin) in self.bins.iter().enumerate() {
            self.table[HEADERS + i][0] = self.references.len() as f32;
            self.table[HEADERS + i][1] = bin.len() as f32;
            self.references.extend_from_slice(bin);
        }
        for (i, &r) in self.references.iter().enumerate() {
            self.table[REFERENCES + i / 8][i % 8] = r as f32;
        }
        true
    }
}
