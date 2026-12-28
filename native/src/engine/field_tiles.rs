//! Exact numerical kernels and bounded candidate lists for a 512px moving window.
use super::fields::Fields;
pub const HEADERS: usize = 128;
pub const REFERENCES: usize = HEADERS + 25;
pub const ROWS: usize = REFERENCES + 3200 / 8;
#[derive(Default)]
pub struct FieldTiles {
    pub table: Vec<[f32; 8]>,
    pub origin: [i32; 2],
    pub active: bool,
    revision: Option<u64>,
    bins: Vec<Vec<u32>>,
    references: Vec<u32>,
}
impl FieldTiles {
    pub fn invalidate(&mut self) {
        self.revision = None;
    }
    /// Returns true only when the packed table changed. The field is exact per pixel;
    /// 128px bins only reject irrelevant analytical kernels.
    pub fn prepare(&mut self, fields: &Fields, window: [i32; 2]) -> bool {
        let origin = window.map(|p| p.div_euclid(128));
        if self.revision == Some(fields.revision()) && self.origin == origin {
            return false;
        }
        self.origin = origin;
        self.revision = Some(fields.revision());
        self.active = false;
        if fields.kernels().is_empty() {
            return true;
        }
        self.table.resize(ROWS, [0.0; 8]);
        self.table.fill([0.0; 8]);
        self.bins.resize_with(25, Vec::new);
        for b in &mut self.bins {
            b.clear();
        }
        for (i, k) in fields.kernels().iter().enumerate() {
            self.table[i] = [
                k.position[0],
                k.position[1],
                k.radius * k.radius,
                k.core_radius,
                k.strength,
                k.channel as u8 as f32,
                0.0,
                0.0,
            ];
            let radius = k.radius + 1.0;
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
