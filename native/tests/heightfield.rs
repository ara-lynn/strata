use strata_native::engine::heightfield::limit_depressions;
#[test]
fn depression_projection_is_bounded_idempotent_and_preserves_a_valid_base() {
    let original: Vec<i32> = (0..2000).map(|i| 100 + (i * 73 % 97)).collect();
    let mut h = original.clone();
    limit_depressions(&mut h, 1);
    assert!(h.iter().zip(&original).all(|(a, b)| a <= b));
    assert!(h.windows(2).all(|w| (w[0] - w[1]).abs() <= 1));
    let projected = h.clone();
    limit_depressions(&mut h, 1);
    assert_eq!(h, projected);
    let mut base = vec![100, 101, 101, 100, 100];
    let unchanged = base.clone();
    limit_depressions(&mut base, 1);
    assert_eq!(base, unchanged);
    limit_depressions(&mut [], 1);
    let mut extreme = [i32::MAX, i32::MAX];
    limit_depressions(&mut extreme, 1);
    assert_eq!(extreme, [i32::MAX; 2]);
}
