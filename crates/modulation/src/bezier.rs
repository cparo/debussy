//! Cubic Bézier segments that are functions of x, shared by automation curves
//! (`docs/architecture/automation.md` "Curves") and instrument curves
//! (`docs/architecture/modulation.md` "Instrument curves").

/// The number of bisection steps that find a segment's curve parameter for an x. Fixed, so an
/// evaluation always costs the same and gives the same answer; 52 steps narrow the parameter to
/// within 2⁻⁵², the precision of an `f64` near 1.
const BISECTION_STEPS: u32 = 52;

/// One segment's control values, with x measured from its start, so `x0` is 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cubic {
    /// The x control values `x1`, `x2` and `x3`, relative to `x0`.
    pub(crate) x: [f64; 3],
    /// The y control values `y0` to `y3`.
    pub(crate) y: [f64; 4],
}

impl Cubic {
    /// Whether x never decreases along the segment: with `a = x1 − x0`, `b = x2 − x1` and
    /// `c = x3 − x2`, `x′(t)` is never negative on `[0, 1]` exactly when `a ≥ 0`, `c ≥ 0`, and
    /// `b ≥ 0` or `b² ≤ ac`.
    pub(crate) fn is_function_of_x(&self) -> bool {
        let [x1, x2, x3] = self.x;
        let (a, b, c) = (x1, x2 - x1, x3 - x2);
        a >= 0.0 && c >= 0.0 && (b >= 0.0 || b * b <= a * c)
    }

    /// The y at `x`, measured from the segment's start and inside it: the curve parameter `t`
    /// with `x(t) = x` found by bisection, then `y(t)`. Unclamped.
    pub(crate) fn y_at(&self, x: f64) -> f64 {
        let [x1, x2, x3] = self.x;
        let (mut low, mut high) = (0.0_f64, 1.0_f64);
        for _ in 0..BISECTION_STEPS {
            let mid = 0.5 * (low + high);
            if bezier(0.0, x1, x2, x3, mid) < x {
                low = mid;
            } else {
                high = mid;
            }
        }
        let [y0, y1, y2, y3] = self.y;
        bezier(y0, y1, y2, y3, 0.5 * (low + high))
    }

    /// The point `(x, y)` at curve parameter `t`, x measured from the segment's start.
    pub(crate) fn point(&self, t: f64) -> (f64, f64) {
        let [x1, x2, x3] = self.x;
        let [y0, y1, y2, y3] = self.y;
        (bezier(0.0, x1, x2, x3, t), bezier(y0, y1, y2, y3, t))
    }
}

/// The cubic Bézier with control values `p0` to `p3` at parameter `t`, in Bernstein form.
pub(crate) fn bezier(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let s = 1.0 - t;
    s * s * s * p0 + 3.0 * s * s * t * p1 + 3.0 * s * t * t * p2 + t * t * t * p3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_point_ends_are_the_anchors() {
        let cubic = Cubic {
            x: [1.0, 2.0, 3.0],
            y: [0.5, 0.0, 1.0, 0.25],
        };
        assert_eq!(cubic.point(0.0), (0.0, 0.5));
        assert_eq!(cubic.point(1.0), (3.0, 0.25));
    }

    #[test]
    fn test_y_at_straight_line() {
        let cubic = Cubic {
            x: [1.0, 2.0, 3.0],
            y: [0.0, 1.0, 2.0, 3.0],
        };
        for k in 0..=30 {
            let x = f64::from(k) / 10.0;
            assert!((cubic.y_at(x) - x).abs() < 1e-12, "x {x}");
        }
    }
}
