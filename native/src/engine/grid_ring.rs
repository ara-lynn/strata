//! Allocation-free square rings, nearest rings first. No world or material data.
pub fn offsets(radius: i32) -> impl Iterator<Item = [i32; 2]> {
    let r = radius.max(0);
    let count = if r == 0 { 1 } else { r * 8 };
    (0..count).map(move |i| {
        if r == 0 {
            return [0, 0];
        }
        let n = i % (r * 2);
        match i / (r * 2) {
            0 => [-r + n, -r],
            1 => [r, -r + n],
            2 => [r - n, r],
            _ => [-r, r - n],
        }
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn rings_visit_each_perimeter_cell_once() {
        for r in 0..66 {
            let cells: Vec<_> = super::offsets(r).collect();
            let unique: std::collections::HashSet<_> = cells.iter().collect();
            assert_eq!(unique.len(), cells.len());
            assert_eq!(cells.len(), if r == 0 { 1 } else { r as usize * 8 });
            assert!(cells.iter().all(|p| p[0].abs().max(p[1].abs()) == r));
        }
    }
}
