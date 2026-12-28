//! Incremental minimum with stable tie ordinals and conservative lower bounds.
//! No candidate list, game data, allocation or callback dispatch is owned here.
pub struct Minimum<T> {
    best: Option<T>,
    score: f32,
    ordinal: usize,
}
impl<T: Copy> Default for Minimum<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T: Copy> Minimum<T> {
    pub fn new() -> Self {
        Self {
            best: None,
            score: f32::INFINITY,
            ordinal: usize::MAX,
        }
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.best.is_none()
    }
    /// A finite lower bound can reject a candidate only if its final score is
    /// at least this bound. Equal scores retain the smallest original ordinal.
    #[inline]
    pub fn can_improve(&self, bound: f32, ordinal: usize) -> bool {
        bound < self.score || (bound == self.score && ordinal < self.ordinal)
    }
    #[inline]
    pub fn offer(&mut self, score: f32, ordinal: usize, candidate: T) {
        if self.can_improve(score, ordinal) {
            self.best = Some(candidate);
            self.score = score;
            self.ordinal = ordinal;
        }
    }
    #[inline]
    pub fn get(&self) -> Option<T> {
        self.best
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traversal_order_does_not_change_score_ties() {
        for reversed in [false, true] {
            let mut minimum = Minimum::new();
            let mut values = [(0, 2.0), (1, 1.0), (2, 1.0)];
            if reversed {
                values.reverse();
            }
            for (ordinal, value) in values {
                minimum.offer(value, ordinal, ordinal);
            }
            assert_eq!(minimum.get(), Some(1));
        }
    }
    #[test]
    fn bounds_preserve_better_ties_and_reject_only_worse_candidates() {
        let mut minimum = Minimum::new();
        minimum.offer(2.0, 5, 50);
        assert!(!minimum.can_improve(3.0, 0));
        assert!(!minimum.can_improve(2.0, 6));
        assert!(minimum.can_improve(2.0, 4));
        assert!(minimum.can_improve(-1.0, 6));
        minimum.offer(3.0, 0, 0);
        assert_eq!(minimum.get(), Some(50));
        minimum.offer(2.0, 4, 40);
        assert_eq!(minimum.get(), Some(40));
    }
    #[test]
    fn empty_state_accepts_finite_extremes_without_allocating_candidates() {
        let mut minimum = Minimum::new();
        assert!(minimum.is_empty());
        assert_eq!(minimum.get(), None);
        minimum.offer(f32::MAX, usize::MAX, 1);
        assert_eq!(minimum.get(), Some(1));
        minimum.offer(-f32::MAX, 0, 2);
        assert_eq!(minimum.get(), Some(2));
    }
}
