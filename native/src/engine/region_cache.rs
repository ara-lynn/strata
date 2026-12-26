//! Phase-local opaque dependency values on an integer grid. The caller owns the
//! dependency radius and invalidation events; no material or world knowledge here.
#[derive(Default)]
pub struct RegionCache {
    origin: [i32; 2],
    size: [usize; 2],
    values: Vec<Option<u64>>,
}
impl RegionCache {
    pub fn reset(&mut self, origin: [i32; 2], size: [usize; 2]) {
        self.origin = origin;
        self.size = size;
        self.values.resize(size[0] * size[1], None);
        self.values.fill(None);
    }
    fn index(&self, p: [i32; 2]) -> Option<usize> {
        let x = i64::from(p[0]) - i64::from(self.origin[0]);
        let y = i64::from(p[1]) - i64::from(self.origin[1]);
        (x >= 0 && y >= 0 && x < self.size[0] as i64 && y < self.size[1] as i64)
            .then(|| y as usize * self.size[0] + x as usize)
    }
    pub fn get(&mut self, p: [i32; 2], load: impl FnOnce() -> u64) -> u64 {
        let index = self.index(p);
        if let Some(i) = index
            && let Some(v) = self.values[i]
        {
            return v;
        }
        let value = load();
        if let Some(i) = index {
            self.values[i] = Some(value);
        }
        value
    }
    pub fn invalidate(&mut self, min: [i32; 2], max: [i32; 2]) {
        let x0 =
            (i64::from(min[0]) - i64::from(self.origin[0])).clamp(0, self.size[0] as i64) as usize;
        let y0 =
            (i64::from(min[1]) - i64::from(self.origin[1])).clamp(0, self.size[1] as i64) as usize;
        let x1 = (i64::from(max[0]) + 1 - i64::from(self.origin[0])).clamp(0, self.size[0] as i64)
            as usize;
        let y1 = (i64::from(max[1]) + 1 - i64::from(self.origin[1])).clamp(0, self.size[1] as i64)
            as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            self.values[y * self.size[0] + x0..y * self.size[0] + x1].fill(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_changes_expire_only_dependencies_in_their_footprint() {
        let mut c = RegionCache::default();
        c.reset([-4, -4], [10, 10]);
        assert_eq!(c.get([0, 0], || 10), 10);
        assert_eq!(c.get([5, 5], || 20), 20);
        c.invalidate([-1, -1], [1, 1]);
        assert_eq!(c.get([0, 0], || 11), 11);
        assert_eq!(c.get([5, 5], || 21), 20);
        c.invalidate([9, 9], [-9, -9]);
        assert_eq!(c.get([5, 5], || 22), 20);
        assert_eq!(c.get([-99, 0], || 30), 30);
        assert_eq!(c.get([-99, 0], || 31), 31);
        c.reset([-4, -4], [10, 10]);
        assert_eq!(c.get([5, 5], || 23), 23);
    }
}
