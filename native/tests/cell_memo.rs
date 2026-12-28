use strata_native::engine::cell_memo::CellMemo;
#[test]
fn memo_is_exact_local_and_queries_outside_the_window_without_aliasing() {
    let memo = CellMemo::new([-8, -8]);
    let calls = std::cell::Cell::new(0);
    for _ in 0..3 {
        for y in -8..8 {
            for x in -8..8 {
                assert_eq!(
                    memo.get_or_query(x, y, || {
                        calls.set(calls.get() + 1);
                        (x + y) % 3 == 0
                    }),
                    (x + y) % 3 == 0
                );
            }
        }
    }
    assert_eq!(calls.get(), 256);
    for (x, y) in [(8, 0), (-9, 0), (0, 8), (0, -9), (i32::MAX, i32::MIN)] {
        assert!(memo.get_or_query(x, y, || true));
        assert!(!memo.get_or_query(x, y, || false));
    }
    let fresh = CellMemo::new([-8, -8]);
    assert!(!fresh.get_or_query(-8, -8, || false));
    assert!(!memo.get_or_query(-8, -8, || true)); // Cached false is also retained.
}

#[test]
fn signed_coordinate_overflow_cannot_wrap_an_external_query_into_the_window() {
    let memo = CellMemo::new([i32::MAX - 7, i32::MIN]);
    assert!(memo.get_or_query(i32::MIN + 1, i32::MIN, || true));
    assert!(!memo.get_or_query(i32::MIN + 1, i32::MIN, || false));
    assert!(memo.get_or_query(i32::MAX - 7, i32::MIN, || true));
    assert!(memo.get_or_query(i32::MAX - 7, i32::MIN, || false));
}
