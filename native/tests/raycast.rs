use strata_native::raycast::trace;
#[test]
fn corner_touch_cannot_tunnel_in_any_direction() {
    for (a, b) in [
        ([0.25, 0.25], [2.75, 2.75]),
        ([2.75, 2.75], [0.25, 0.25]),
        ([0.25, 2.75], [2.75, 0.25]),
        ([2.75, 0.25], [0.25, 2.75]),
    ] {
        let mut visited = std::collections::HashSet::new();
        trace(a, b, |c| {
            visited.insert(c);
            false
        });
        assert!(visited.len() >= 7);
    }
    let hit = trace([0.2, 0.2], [2.8, 2.8], |c| c == [1, 0]).unwrap();
    assert_eq!(hit.cell, [1, 0]);
    assert!((hit.point[0] - 1.0).abs() < 0.0001);
}
#[test]
fn negative_coordinates_axes_and_starting_inside_are_supported() {
    assert_eq!(
        trace([-2.5, 0.5], [2.5, 0.5], |c| c == [-1, 0])
            .unwrap()
            .cell,
        [-1, 0]
    );
    assert_eq!(
        trace([0.5, 2.5], [0.5, -2.5], |c| c == [0, -1])
            .unwrap()
            .cell,
        [0, -1]
    );
    assert!(trace([1.0, 1.0], [1.0, 1.0], |_| false).is_none());
    assert!(trace([1.0, 1.0], [1.0, 1.0], |_| true).is_some());
}
