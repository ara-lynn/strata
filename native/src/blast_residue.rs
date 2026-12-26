//! Game balance: retain a configured fraction of NEW loose explosion residue.
//! The physical solvers and intact fragments do not know this rule.
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ratio {
    pub numerator: u32,
    pub denominator: u32,
}
impl Default for Ratio {
    fn default() -> Self {
        Self {
            numerator: 1,
            denominator: 1,
        }
    }
}
impl Ratio {
    pub fn valid(self) -> bool {
        self.denominator > 0 && self.denominator <= 1_000_000 && self.numerator <= self.denominator
    }
}
#[derive(Clone, Debug)]
pub struct Report {
    created: [u32; 256],
    kept: [u32; 256],
}
impl Default for Report {
    fn default() -> Self {
        Self {
            created: [0; 256],
            kept: [0; 256],
        }
    }
}
impl Report {
    pub fn created(&self, mat: u8) -> u32 {
        self.created[mat as usize]
    }
    pub fn kept(&self, mat: u8) -> u32 {
        self.kept[mat as usize]
    }
    pub fn lost(&self, mat: u8) -> u32 {
        self.created(mat) - self.kept(mat)
    }
    pub fn lost_total(&self) -> usize {
        self.created
            .iter()
            .zip(self.kept)
            .map(|(&a, b)| (a - b) as usize)
            .sum()
    }
}
pub(crate) struct Filter {
    report: Report,
    carry: [u32; 256],
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            report: Report::default(),
            carry: [0; 256],
        }
    }
}
impl Filter {
    fn keep(&mut self, mat: u8, ratio: Ratio) -> bool {
        let i = mat as usize;
        self.report.created[i] += 1;
        self.carry[i] += ratio.numerator;
        if self.carry[i] >= ratio.denominator {
            self.carry[i] -= ratio.denominator;
            self.report.kept[i] += 1;
            true
        } else {
            false
        }
    }
    /// Prefix predates this explosion and must never be reduced a second time.
    pub fn tail<T>(
        &mut self,
        list: &mut Vec<T>,
        start: usize,
        material: impl Fn(&T) -> u8,
        ratio: impl Fn(u8) -> Ratio,
    ) {
        let mut write = start;
        for read in start..list.len() {
            let mat = material(&list[read]);
            if self.keep(mat, ratio(mat)) {
                list.swap(write, read);
                write += 1;
            }
        }
        list.truncate(write);
    }
    pub fn finish(self) -> Report {
        self.report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefix_is_untouched_and_rounding_is_shared_between_output_queues() {
        let ratio = |_| Ratio {
            numerator: 2,
            denominator: 3,
        };
        let mut filter = Filter::default();
        let mut grains = vec![9u8; 4];
        grains.extend([3u8; 7]);
        filter.tail(&mut grains, 4, |&m| m, ratio);
        assert_eq!(&grains[..4], &[9; 4]);
        let mut pending = vec![3u8; 5];
        filter.tail(&mut pending, 0, |&m| m, ratio);
        let report = filter.finish();
        assert_eq!(report.created(3), 12);
        assert_eq!(report.kept(3), 8);
        assert_eq!(grains.len() + pending.len() - 4, 8);
        assert_eq!(report.created(9), 0);
    }
    #[test]
    fn invalid_ratios_are_rejected_by_catalog() {
        let mut json: serde_json::Value =
            serde_json::from_str(crate::catalog::MATERIALS_JSON).unwrap();
        for (n, d) in [(1, 0), (4, 3), (1, 1_000_001)] {
            json["materials"][3]["blast_residue"] =
                serde_json::json!({"numerator":n,"denominator":d});
            assert!(
                crate::catalog::Catalog::parse(&json.to_string(), crate::catalog::OBJECTS_JSON)
                    .is_err()
            );
        }
        json["materials"][3]
            .as_object_mut()
            .unwrap()
            .remove("blast_residue");
        let legacy =
            crate::catalog::Catalog::parse(&json.to_string(), crate::catalog::OBJECTS_JSON)
                .unwrap();
        assert_eq!(legacy.material(3).blast_residue.numerator, 1);
        assert_eq!(legacy.material(3).blast_residue.denominator, 1);
    }
}
