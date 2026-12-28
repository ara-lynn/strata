use strata_native::engine::{
    cell_transport::{advance, quantize, reachable, velocity},
    flows::FlowSample,
};
#[test]
fn fractional_flux_is_unbiased_bounded_and_signed() {
    let mut total = [0i64; 2];
    for n in 0..100_000 {
        let q = quantize([13.5, -49.5], 1.0 / 60.0, n, 4);
        assert!((0..=1).contains(&q[0]) && (-1..=0).contains(&q[1]));
        for i in 0..2 {
            total[i] += i64::from(q[i]);
        }
    }
    assert!((total[0] as f64 / 100_000.0 - 0.225).abs() < 0.005);
    assert!((total[1] as f64 / 100_000.0 + 0.825).abs() < 0.005);
    assert_eq!(quantize([1e30, -1e30], 1.0, 0, 4), [4, -4]);
    assert_eq!(quantize([f32::NAN, 1.0], 0.0, 0, 4), [0, 0]);
}
#[test]
fn overdamped_velocity_matches_one_implicit_response_without_overshooting() {
    let medium = FlowSample {
        velocity: [120.0, -80.0],
        coverage: 0.5,
    };
    let base = [0.0, 60.0];
    for k in [0.0, 0.1, 1.0, 100.0] {
        let v = velocity(base, medium, k, 240.0);
        assert!((0.0..=120.0).contains(&v[0]) && (-80.0..=60.0).contains(&v[1]));
    }
    assert_eq!(velocity(base, FlowSample::default(), 1.0, 240.0), base);
}
#[test]
fn traversal_cannot_tunnel_through_a_thin_wall_or_closed_corner() {
    assert_eq!(reachable([4, 0], |p| p[0] != 2), [1, 0]);
    assert_eq!(reachable([-4, 0], |p| p[0] != -2), [-1, 0]);
    assert_eq!(advance([4, 4], |p| p != [1, 0] && p != [0, 1]), [0, 0]);
    assert_eq!(advance([4, 3], |p| p[1] == 0), [4, 0]);
    assert_eq!(advance([4, 3], |p| p[0] == 0), [0, 3]);
    let mut calls = 0;
    let q = advance([4, -4], |_| {
        calls += 1;
        true
    });
    assert_eq!(q, [4, -4]);
    assert!(calls <= 16);
}

#[test]
fn acceleration_is_applied_once_before_medium_resistance() {
    use strata_native::engine::cell_transport::accelerated_velocity;
    let medium = FlowSample {
        velocity: [120.0, -80.0],
        coverage: 0.5,
    };
    let a = [6000.0, -3000.0];
    let base = [0.0, 60.0];
    let actual = accelerated_velocity(base, a, 1.0 / 60.0, medium, 0.5, 240.0);
    let expected = velocity([100.0, 10.0], medium, 0.5, 240.0);
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() < 0.0001)
    );
    assert_eq!(
        accelerated_velocity(base, [0.0; 2], 1.0 / 60.0, medium, 0.5, 240.0),
        velocity(base, medium, 0.5, 240.0)
    );
}
