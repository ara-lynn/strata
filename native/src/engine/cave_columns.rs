//! Immutable, merged column intervals from geometric rooms and swept corridors.
//! Caller owns topology, random numbers, world dimensions and material rules.
#[derive(Default)]
pub struct Mask {
    columns: Vec<Vec<[i32; 2]>>,
}
impl Mask {
    pub fn new(width: usize) -> Self {
        Self {
            columns: vec![Vec::new(); width],
        }
    }
    fn add(&mut self, x: i32, top: f64, bottom: f64) {
        if let Some(c) = self.columns.get_mut(x as usize)
            && bottom > top
        {
            c.push([top.floor() as i32, bottom.ceil() as i32]);
        }
    }
    pub fn ellipse(&mut self, c: [f64; 2], r: [f64; 2]) {
        for x in ((c[0] - r[0]).floor() as i32).max(0)
            ..=((c[0] + r[0]).ceil() as i32).min(self.columns.len() as i32 - 1)
        {
            let u = (x as f64 - c[0]) / r[0];
            let h = (1.0 - u * u).max(0.0).sqrt() * r[1];
            self.add(x, c[1] - h, c[1] + h);
        }
    }
    pub fn stroke(&mut self, a: [f64; 2], b: [f64; 2], r: f64) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        if l2 < 0.001 {
            self.ellipse(a, [r, r]);
            return;
        }
        let span = r * l2.sqrt() / d[0].abs().max(1e-9);
        for x in ((a[0].min(b[0]) - r).floor() as i32).max(0)
            ..=((a[0].max(b[0]) + r).ceil() as i32).min(self.columns.len() as i32 - 1)
        {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for p in [a, b] {
                let dx = x as f64 - p[0];
                if dx.abs() <= r {
                    let h = (r * r - dx * dx).max(0.0).sqrt();
                    lo = lo.min(p[1] - h);
                    hi = hi.max(p[1] + h);
                }
            }
            if d[0].abs() > 1e-6 {
                let cy = a[1] + (x as f64 - a[0]) * d[1] / d[0];
                for y in [cy - span, cy + span] {
                    let t = ((x as f64 - a[0]) * d[0] + (y - a[1]) * d[1]) / l2;
                    if (0.0..=1.0).contains(&t) {
                        lo = lo.min(y);
                        hi = hi.max(y);
                    }
                }
            } else if (x as f64 - a[0]).abs() <= r {
                lo = lo.min(a[1].min(b[1]));
                hi = hi.max(a[1].max(b[1]));
            }
            if lo.is_finite() && hi.is_finite() {
                self.add(x, lo, hi);
            }
        }
    }
    pub fn finish(&mut self, min_wall: i32, mut roof: impl FnMut(usize, i32) -> i32) {
        fn merge(c: &mut Vec<[i32; 2]>, gap: i32) {
            c.sort_unstable_by_key(|s| s[0]);
            let mut n = 0;
            for i in 0..c.len() {
                let v = c[i];
                if n > 0 && v[0] <= c[n - 1][1].saturating_add(gap) {
                    c[n - 1][1] = c[n - 1][1].max(v[1]);
                } else {
                    c[n] = v;
                    n += 1;
                }
            }
            c.truncate(n);
        }
        for (x, c) in self.columns.iter_mut().enumerate() {
            merge(c, min_wall.max(0));
            for v in c.iter_mut() {
                v[0] = (v[0] + roof(x, v[0])).min(v[1] - 1);
            }
            merge(c, min_wall.max(0));
            c.shrink_to_fit();
        }
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let Some(c) = self.columns.get(x as usize) else {
            return false;
        };
        let i = c.partition_point(|s| s[1] <= y);
        i < c.len() && c[i][0] <= y
    }
    pub fn intervals(&self, x: i32) -> &[[i32; 2]] {
        self.columns.get(x as usize).map_or(&[], Vec::as_slice)
    }
    pub fn interval_count(&self) -> usize {
        self.columns.iter().map(Vec::len).sum()
    }
}
/// Minimum spanning tree, returning indices into caller-scored candidate edges.
pub fn spanning_tree(count: usize, edges: &[(usize, usize, u32)]) -> Vec<usize> {
    let mut parent: Vec<_> = (0..count).collect();
    let mut ids: Vec<_> = (0..edges.len()).collect();
    ids.sort_unstable_by_key(|&i| (edges[i].2, i));
    fn find(p: &mut [usize], mut n: usize) -> usize {
        while p[n] != n {
            p[n] = p[p[n]];
            n = p[n];
        }
        n
    }
    let mut out = Vec::with_capacity(count.saturating_sub(1));
    for i in ids {
        let (a, b, _) = edges[i];
        let a = find(&mut parent, a);
        let b = find(&mut parent, b);
        if a != b {
            parent[a] = b;
            out.push(i);
        }
    }
    out
}
