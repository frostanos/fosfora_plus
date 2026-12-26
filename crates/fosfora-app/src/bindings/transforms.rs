use super::types::{BindingRuntime, TransformDef};

/// Apply a chain of transforms to a normalized input value.
/// Updates runtime state (e.g. smooth EMA). No allocations.
pub fn apply_chain(value: f32, transforms: &[TransformDef], runtime: &mut BindingRuntime) -> f32 {
    let mut v = value;
    for t in transforms {
        v = apply_single(v, t, runtime);
    }
    v
}

fn apply_single(value: f32, transform: &TransformDef, runtime: &mut BindingRuntime) -> f32 {
    match transform {
        TransformDef::Remap {
            in_lo,
            in_hi,
            out_lo,
            out_hi,
        } => {
            if (in_hi - in_lo).abs() < f32::EPSILON {
                *out_lo
            } else {
                let t = ((value - in_lo) / (in_hi - in_lo)).clamp(0.0, 1.0);
                out_lo + (out_hi - out_lo) * t
            }
        }
        TransformDef::Smooth { factor } => {
            let f = factor.clamp(0.0, 0.999);
            runtime.smooth_state = runtime.smooth_state * f + value * (1.0 - f);
            runtime.smooth_state
        }
        TransformDef::Invert => 1.0 - value,
        TransformDef::Quantize { steps } => {
            if *steps == 0 {
                return value;
            }
            let s = *steps as f32;
            (value * s).round() / s
        }
        TransformDef::Deadzone { lo, hi } => {
            if value >= *lo && value <= *hi {
                0.0
            } else if value < *lo {
                // Rescale [0, lo) -> [0, lo/(lo + 1-hi))
                if *lo > f32::EPSILON {
                    value / *lo * (*lo / (*lo + 1.0 - *hi))
                } else {
                    0.0
                }
            } else {
                // Rescale (hi, 1] -> (lo/(lo+1-hi), 1]
                let live_range = *lo + 1.0 - *hi;
                if live_range > f32::EPSILON {
                    let offset = *lo / live_range;
                    offset + (value - *hi) / (1.0 - *hi) * (1.0 - offset)
                } else {
                    1.0
                }
            }
        }
        TransformDef::Curve { curve_type } => apply_curve(value, curve_type),
        TransformDef::CustomCurve { points } => eval_custom_curve(points, value),
        TransformDef::Gate { threshold } => {
            if value >= *threshold {
                1.0
            } else {
                0.0
            }
        }
        TransformDef::Scale { factor } => value * factor,
        TransformDef::Offset { value: offset } => value + offset,
        TransformDef::Clamp { lo, hi } => value.clamp(*lo, *hi),
    }
}

/// Curve names offered in the transform editor.
///
/// This lives next to `apply_curve` because the two drifted apart once already: the
/// picker offered `ease_in_quad`, `ease_out_quad`, `ease_in_cubic` and `ease_out_cubic`,
/// none of which any match arm below handled, so all four silently evaluated to identity
/// — while `linear`, `log` and `exp`, which did work, were unreachable from the UI.
pub const CURVE_TYPES: &[&str] = &["linear", "ease_in", "ease_out", "ease_in_out", "log", "exp"];

fn apply_curve(value: f32, curve_type: &str) -> f32 {
    let v = value.clamp(0.0, 1.0);
    match curve_type {
        "linear" => v,
        // `ease_in` is already quadratic and `exp` already cubic, so the four dead
        // names saved by older builds alias onto the arms they duplicate rather than
        // staying identity. They are no longer offered.
        "ease_in" | "ease_in_quad" => v * v,
        "ease_out" | "ease_out_quad" => 1.0 - (1.0 - v) * (1.0 - v),
        "ease_in_out" => v * v * (3.0 - 2.0 * v), // smoothstep
        "log" => v.sqrt(),
        "exp" | "ease_in_cubic" => v * v * v,
        "ease_out_cubic" => 1.0 - (1.0 - v).powi(3),
        // Kept for arbitrary strings in hand-edited JSON.
        _ => v,
    }
}

/// Evaluate a hand-drawn curve through `[x, y]` control points with monotone
/// cubic interpolation (Fritsch–Carlson): it passes through every point,
/// goes flat where the slope changes sign, and does not overshoot between
/// points of the same sign. `points` must be sorted by increasing x (the
/// editor maintains that); outside the first/last point's x the output is
/// held constant.
pub fn eval_custom_curve(points: &[[f32; 2]], x: f32) -> f32 {
    match points.len() {
        0 => x.clamp(0.0, 1.0),
        1 => points[0][1],
        _ => {
            let (first_x, last_x) = (points[0][0], points[points.len() - 1][0]);
            if first_x > last_x {
                // Hand-edited JSON with unordered points: don't panic, pass through.
                return x.clamp(0.0, 1.0);
            }
            let x = x.clamp(first_x, last_x);
            let mut k = 0;
            while k + 2 < points.len() && x > points[k + 1][0] {
                k += 1;
            }
            let (x0, y0) = (points[k][0], points[k][1]);
            let (x1, y1) = (points[k + 1][0], points[k + 1][1]);
            let h = x1 - x0;
            if h <= f32::EPSILON {
                return y0;
            }
            let t = ((x - x0) / h).clamp(0.0, 1.0);
            let m0 = point_tangent(points, k);
            let m1 = point_tangent(points, k + 1);
            let t2 = t * t;
            let t3 = t2 * t;
            // Cubic Hermite basis.
            (2.0 * t3 - 3.0 * t2 + 1.0) * y0
                + (t3 - 2.0 * t2 + t) * h * m0
                + (-2.0 * t3 + 3.0 * t2) * y1
                + (t3 - t2) * h * m1
        }
    }
}

fn secant(points: &[[f32; 2]], k: usize) -> f32 {
    let h = points[k + 1][0] - points[k][0];
    if h <= f32::EPSILON {
        0.0
    } else {
        (points[k + 1][1] - points[k][1]) / h
    }
}

/// Fritsch–Carlson tangent at point `k`: zero where the slope changes sign,
/// otherwise the weighted harmonic mean of the two adjacent secants, which
/// keeps the interpolation monotone. Endpoints copy their single secant.
fn point_tangent(points: &[[f32; 2]], k: usize) -> f32 {
    let n = points.len();
    if k == 0 {
        return secant(points, 0);
    }
    if k + 1 == n {
        return secant(points, n - 2);
    }
    let d0 = secant(points, k - 1);
    let d1 = secant(points, k);
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let h0 = points[k][0] - points[k - 1][0];
    let h1 = points[k + 1][0] - points[k][0];
    3.0 * (h0 + h1) / ((2.0 * h1 + h0) / d0 + (h1 + 2.0 * h0) / d1)
}

/// Sample a named curve into 5 `[x, y]` control points, so the hand-drawn
/// editor can start from any preset without changing its shape.
pub fn curve_to_points(curve_type: &str) -> Vec<[f32; 2]> {
    (0..=4)
        .map(|k| {
            let x = k as f32 / 4.0;
            [x, apply_curve(x, curve_type)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt() -> BindingRuntime {
        BindingRuntime::new()
    }

    #[test]
    fn test_remap() {
        let mut r = rt();
        let t = [TransformDef::Remap {
            in_lo: 0.0,
            in_hi: 1.0,
            out_lo: 0.2,
            out_hi: 0.8,
        }];
        assert!((apply_chain(0.0, &t, &mut r) - 0.2).abs() < 1e-5);
        assert!((apply_chain(1.0, &t, &mut r) - 0.8).abs() < 1e-5);
        assert!((apply_chain(0.5, &t, &mut r) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_remap_clamped() {
        let mut r = rt();
        let t = [TransformDef::Remap {
            in_lo: 0.2,
            in_hi: 0.8,
            out_lo: 0.0,
            out_hi: 1.0,
        }];
        // Below in_lo clamps to out_lo
        assert!((apply_chain(0.0, &t, &mut r) - 0.0).abs() < 1e-5);
        // Above in_hi clamps to out_hi
        assert!((apply_chain(1.0, &t, &mut r) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_smooth() {
        let mut r = rt();
        let t = [TransformDef::Smooth { factor: 0.5 }];
        // First call: 0 * 0.5 + 1.0 * 0.5 = 0.5
        assert!((apply_chain(1.0, &t, &mut r) - 0.5).abs() < 1e-5);
        // Second call: 0.5 * 0.5 + 1.0 * 0.5 = 0.75
        assert!((apply_chain(1.0, &t, &mut r) - 0.75).abs() < 1e-5);
    }

    #[test]
    fn test_invert() {
        let mut r = rt();
        let t = [TransformDef::Invert];
        assert!((apply_chain(0.0, &t, &mut r) - 1.0).abs() < 1e-5);
        assert!((apply_chain(0.7, &t, &mut r) - 0.3).abs() < 1e-5);
    }

    #[test]
    fn test_quantize() {
        let mut r = rt();
        let t = [TransformDef::Quantize { steps: 4 }];
        assert!((apply_chain(0.1, &t, &mut r) - 0.0).abs() < 1e-5); // 0.1*4=0.4, rounds to 0
        assert!((apply_chain(0.3, &t, &mut r) - 0.25).abs() < 1e-5); // 0.3*4=1.2, rounds to 1
        assert!((apply_chain(0.6, &t, &mut r) - 0.5).abs() < 1e-5); // 0.6*4=2.4, rounds to 2
        assert!((apply_chain(0.9, &t, &mut r) - 1.0).abs() < 1e-5); // 0.9*4=3.6, rounds to 4
    }

    #[test]
    fn test_gate() {
        let mut r = rt();
        let t = [TransformDef::Gate { threshold: 0.5 }];
        assert!((apply_chain(0.49, &t, &mut r)).abs() < 1e-5);
        assert!((apply_chain(0.5, &t, &mut r) - 1.0).abs() < 1e-5);
        assert!((apply_chain(1.0, &t, &mut r) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_scale() {
        let mut r = rt();
        let t = [TransformDef::Scale { factor: 2.0 }];
        assert!((apply_chain(0.5, &t, &mut r) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_offset() {
        let mut r = rt();
        let t = [TransformDef::Offset { value: 0.1 }];
        assert!((apply_chain(0.5, &t, &mut r) - 0.6).abs() < 1e-5);
    }

    #[test]
    fn test_clamp() {
        let mut r = rt();
        let t = [TransformDef::Clamp { lo: 0.2, hi: 0.8 }];
        assert!((apply_chain(0.0, &t, &mut r) - 0.2).abs() < 1e-5);
        assert!((apply_chain(0.5, &t, &mut r) - 0.5).abs() < 1e-5);
        assert!((apply_chain(1.0, &t, &mut r) - 0.8).abs() < 1e-5);
    }

    #[test]
    fn test_deadzone() {
        let mut r = rt();
        let t = [TransformDef::Deadzone { lo: 0.4, hi: 0.6 }];
        // Inside deadzone -> 0
        assert!((apply_chain(0.5, &t, &mut r)).abs() < 1e-5);
        // Below deadzone -> rescaled
        let v = apply_chain(0.2, &t, &mut r);
        assert!(v > 0.0 && v < 0.5);
        // Above deadzone -> rescaled
        let v = apply_chain(0.8, &t, &mut r);
        assert!(v > 0.5 && v <= 1.0);
    }

    #[test]
    fn test_curve_ease_in_out() {
        let mut r = rt();
        let t = [TransformDef::Curve {
            curve_type: "ease_in_out".into(),
        }];
        // Smoothstep: 0 at 0, 1 at 1, 0.5 at 0.5
        assert!((apply_chain(0.0, &t, &mut r)).abs() < 1e-5);
        assert!((apply_chain(1.0, &t, &mut r) - 1.0).abs() < 1e-5);
        assert!((apply_chain(0.5, &t, &mut r) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_chain_composition() {
        let mut r = rt();
        // gate(0.5) -> invert -> clamp(0, 1)
        let chain = [
            TransformDef::Gate { threshold: 0.5 },
            TransformDef::Invert,
            TransformDef::Clamp { lo: 0.0, hi: 1.0 },
        ];
        // 0.3 -> gate=0 -> invert=1 -> clamp=1
        assert!((apply_chain(0.3, &chain, &mut r) - 1.0).abs() < 1e-5);
        // 0.7 -> gate=1 -> invert=0 -> clamp=0
        assert!((apply_chain(0.7, &chain, &mut r)).abs() < 1e-5);
    }

    #[test]
    fn every_offered_curve_actually_bends() {
        // The regression this pins: a name in the picker that no `apply_curve` arm
        // matches falls through to identity, so the transform looks broken rather
        // than absent. Four of the seven names the UI used to offer did exactly that.
        for &c in CURVE_TYPES {
            if c == "linear" {
                continue;
            }
            let bends = (1..10).any(|i| {
                let v = i as f32 / 10.0;
                (apply_curve(v, c) - v).abs() > 1e-3
            });
            assert!(
                bends,
                "curve '{c}' is offered in the picker but is identity"
            );
        }
    }

    #[test]
    fn legacy_curve_names_alias_onto_real_curves() {
        // Bindings saved by older builds keep loading (curve_type is a free String);
        // they now get the curve their name promised instead of a no-op.
        for (legacy, canonical) in [
            ("ease_in_quad", "ease_in"),
            ("ease_out_quad", "ease_out"),
            ("ease_in_cubic", "exp"),
        ] {
            assert!(
                (apply_curve(0.5, legacy) - apply_curve(0.5, canonical)).abs() < 1e-6,
                "'{legacy}' should alias '{canonical}'"
            );
        }
        // ease_out_cubic has no pre-existing twin — check it bends the right way.
        assert!(apply_curve(0.5, "ease_out_cubic") > 0.5);
        // Anything unrecognised stays identity, for hand-edited JSON.
        assert!((apply_curve(0.42, "not_a_curve") - 0.42).abs() < 1e-6);
    }
}

#[cfg(test)]
mod custom_curve_tests {
    use super::*;

    #[test]
    fn linear_points_evaluate_to_identity() {
        let pts = [[0.0, 0.0], [1.0, 1.0]];
        for x in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert!(
                (eval_custom_curve(&pts, x) - x).abs() < 1e-4,
                "x={x} -> {}",
                eval_custom_curve(&pts, x)
            );
        }
    }

    #[test]
    fn curve_passes_through_points_without_overshoot() {
        let pts = [[0.0, 0.0], [0.3, 0.7], [0.55, 0.72], [1.0, 1.0]];
        for p in pts {
            let y = eval_custom_curve(&pts, p[0]);
            assert!((y - p[1]).abs() < 1e-4, "missed point {:?}: {}", p, y);
        }
        let mut prev = f32::NEG_INFINITY;
        for i in 0..=100 {
            let x = i as f32 / 100.0;
            let y = eval_custom_curve(&pts, x);
            assert!(y >= prev - 1e-5, "non-monotone at x={x}: {y} < {prev}");
            assert!(
                (-1e-5..=1.0 + 1e-5).contains(&y),
                "out of range at x={x}: {y}"
            );
            prev = y;
        }
    }

    #[test]
    fn degenerate_inputs_do_not_panic() {
        assert_eq!(eval_custom_curve(&[], 0.5), 0.5);
        assert_eq!(eval_custom_curve(&[[0.4, 0.9]], 0.9), 0.9);
        // Hand-edited JSON with unsorted x must not panic.
        let _ = eval_custom_curve(&[[0.8, 0.1], [0.2, 0.9]], 0.5);
        // Outside the point range: held constant at the end values.
        let pts = [[0.2, 0.1], [0.9, 0.7]];
        assert!((eval_custom_curve(&pts, -1.0) - 0.1).abs() < 1e-6);
        assert!((eval_custom_curve(&pts, 2.0) - 0.7).abs() < 1e-6);
    }

    #[test]
    fn curve_to_points_keeps_endpoints_and_shape() {
        let pts = curve_to_points("ease_in_out");
        assert_eq!(pts.len(), 5);
        assert!((pts[0][0]).abs() < 1e-6 && (pts[0][1]).abs() < 1e-6);
        assert!((pts[4][0] - 1.0).abs() < 1e-6);
        assert!((pts[4][1] - 1.0).abs() < 1e-6);
        let lin = curve_to_points("linear");
        for (k, p) in lin.iter().enumerate() {
            assert!((p[0] - k as f32 / 4.0).abs() < 1e-6);
            assert!((p[1] - k as f32 / 4.0).abs() < 1e-6);
        }
    }

    #[test]
    fn custom_curve_serde_round_trip() {
        let t = TransformDef::CustomCurve {
            points: vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]],
        };
        let json = serde_json::to_string(&t).unwrap();
        assert!(json.contains("custom_curve"), "{json}");
        let back: TransformDef = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
    }
}
