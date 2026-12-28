use strata_native::{
    engine::sweep_forecast::SweepForecast,
    rain_surface::{decode_sweep, encode_sweep},
};
#[test]
fn only_inspected_cells_are_reusable_including_corner_order() {
    let forecast = SweepForecast {
        from: [0.5, 0.5],
        to: [5.5, 5.5],
        stop: None,
    };
    assert!(forecast.covers([0.5, 0.5], [2.5, 2.5]));
    assert!(!forecast.covers([0.5, 0.5], [3.5, 0.5]));
    let stopped = SweepForecast {
        stop: Some([2, 1]),
        ..forecast
    };
    assert!(stopped.covers([0.5, 0.5], [1.4, 1.4]));
    assert!(!stopped.covers([0.5, 0.5], [3.5, 3.5]));
    assert!(!stopped.covers([1.5, 1.5], [1.5, 2.5])); // other corner side queried after stop
    let vertical = SweepForecast {
        from: [1.0, 0.0],
        to: [1.0, 10.0],
        stop: None,
    };
    assert!(!vertical.covers([1.0, 0.5], [0.9, 1.5]));
    assert!(vertical.covers([1.0, 0.5], [1.0, 3.5]));
}
#[test]
fn signed_paths_and_limits_are_explicit() {
    let forecast = SweepForecast {
        from: [10.5, 10.5],
        to: [-10.5, -10.5],
        stop: None,
    };
    assert!(forecast.covers([2.5, 2.5], [-1.5, -1.5]));
    assert!(!forecast.covers([2.5, 2.5], [-9.5, -9.5]));
    assert!(
        !SweepForecast {
            to: [500.0, 500.0],
            ..forecast
        }
        .covers([2.5, 2.5], [1.5, 1.5])
    );
    assert!(!forecast.covers([f32::NAN, 0.0], [0.0; 2]));
    for v in [[240.0, -240.0], [-240.0, 240.0], [0.0; 2]] {
        let p = encode_sweep([100.25, 80.5], v, 37);
        let [from, to] = decode_sweep(p);
        assert_eq!(from, [100.25, 80.5]);
        assert_eq!(p[2], 37);
        assert_eq!(p[3] & 255, 9);
        for i in 0..2 {
            assert!((to[i] - from[i] - v[i] * 3.0 / 60.0).abs() < 0.0001);
        }
    }
    assert_eq!(strata_native::rain_surface::NO_STOP as f32, 4096.0);
}

#[test]
fn aligned_next_step_is_covered_for_fractional_velocities_and_signed_boundaries() {
    use strata_native::rain_surface::next_point;
    for i in 0..10000 {
        let from = [
            (100.0 + (i % 128) as f32 / 128.0),
            (80.0 + (i % 73) as f32 / 128.0),
        ];
        let velocity = [(i % 481) as f32 - 240.0, ((i * 7) % 481) as f32 - 240.0];
        let [a, b] = decode_sweep(encode_sweep(from, velocity, 1));
        assert!(
            SweepForecast {
                from: a,
                to: b,
                stop: None
            }
            .covers(from, next_point(from, velocity)),
            "{from:?} {velocity:?}"
        );
    }
}

#[test]
fn a_known_contact_does_not_authorize_an_unknown_approach() {
    let forecast = SweepForecast {
        from: [0.5, 0.5],
        to: [8.5, 2.5],
        stop: Some([7, 2]),
    };
    assert!(!forecast.covers_before([0.5, 0.5], [7.5, 2.5], [7, 2]));
    assert!(forecast.covers_before([0.5, 0.5], [8.5, 2.5], [7, 2]));
}

#[test]
fn late_feedback_cannot_replace_a_newer_forecast() {
    let mut surface = strata_native::rain_surface::RainSurface::default();
    let request = encode_sweep([100.0, 80.0], [120.0, 220.0], 7);
    surface.feedback_sweep(
        request,
        false,
        [0.0; 2],
        strata_native::rain_surface::NO_STOP,
        5,
    );
    surface.feedback(7, true, [100.0, 90.0], 4);
    assert_eq!(surface.samples[&7].tick, 5);
    assert!(surface.samples[&7].forecast.is_some());
    assert!(surface.samples[&7].hit.is_none());
}

#[test]
fn stop_cells_use_small_exact_numeric_floats_in_every_world_row() {
    use strata_native::rain_surface::{RainSurface, encode_stop};
    for from in [[0.25, 0.5], [8000.25, 5000.5], [16000.75, 5100.25]] {
        for offset in [[-16, -16], [0, 0], [16, 16]] {
            let request = encode_sweep(from, [240.0, 240.0], 1);
            let cell = std::array::from_fn(|i| from[i].floor() as i32 + offset[i]);
            let value = encode_stop(request, cell);
            assert!((value as f32).is_normal() || value == 0);
            assert_eq!(value, (value as f32) as u32);
            let mut surface = RainSurface::default();
            surface.feedback_sweep(request, true, from, value, 1);
            assert_eq!(surface.samples[&1].forecast.unwrap().stop, Some(cell));
        }
    }
}
