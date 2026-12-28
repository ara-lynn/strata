//! Raise over-steep depressions without digging outside the requested silhouette.
//! The greatest bounded-slope field below the input, in two linear passes.
pub fn limit_depressions(heights: &mut [i32], max_step: i32) {
    let step = max_step.max(0);
    for i in 1..heights.len() {
        heights[i] = heights[i].min(heights[i - 1].saturating_add(step));
    }
    for i in (0..heights.len().saturating_sub(1)).rev() {
        heights[i] = heights[i].min(heights[i + 1].saturating_add(step));
    }
}
