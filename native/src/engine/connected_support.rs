//! Bounded connectivity with an explicit support predicate. No material IDs.
use std::collections::{HashSet, VecDeque};
#[derive(Default)]
pub struct Component {
    pub cells: Vec<[i32; 2]>,
    pub held: bool,
    pub complete: bool,
}
pub fn collect(
    seed: [i32; 2],
    budget: usize,
    mut cell: impl FnMut([i32; 2]) -> Option<(bool, bool)>,
) -> Component {
    let mut result = Component {
        complete: true,
        ..Default::default()
    };
    let mut seen = HashSet::from([seed]);
    let mut queue = VecDeque::from([seed]);
    while let Some(p) = queue.pop_front() {
        if result.cells.len() >= budget {
            result.complete = false;
            break;
        }
        match cell(p) {
            Some((true, _)) => result.cells.push(p),
            Some(_) => continue,
            None => {
                result.complete = false;
                continue;
            }
        }
        for d in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let q = [p[0] + d[0], p[1] + d[1]];
            match cell(q) {
                Some((true, _)) => {
                    if seen.insert(q) {
                        queue.push_back(q)
                    }
                }
                Some((false, support)) => result.held |= support,
                None => result.complete = false,
            }
        }
    }
    result
}
