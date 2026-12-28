use strata_native::engine::grid_connectivity::isolated4;
#[test]
fn isolation_requires_four_known_empty_neighbours() {
    assert!(isolated4([0, 0], |_, _| Some(false)));
    for p in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
        assert!(!isolated4([0, 0], |x, y| if [x, y] == p {
            None
        } else {
            Some(false)
        }));
        assert!(!isolated4([0, 0], |x, y| Some([x, y] == p)));
    }
}
