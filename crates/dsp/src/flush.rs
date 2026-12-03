//! Flushing: replacing a value too small to hear with 0, so that the state of a filter or a
//! feedback loop reaches silence instead of the subnormal floats, which x86-64 processors compute
//! with slowly (`docs/architecture/engine.md` "Subnormal floats").

/// The magnitude below which [`flush`] gives 0: −600 dBFS. It is far above the smallest normal
/// `f32` (about 1.2e-38), so a flushed state times any filter coefficient is still normal.
pub const FLUSH_BELOW: f32 = 1e-30;

/// `x`, or 0 if its magnitude is below [`FLUSH_BELOW`]. NaN and the infinities pass unchanged.
///
/// For the state of a recursion, where each sample waits for the one before: it is a branch the
/// processor predicts, so a signal does not wait for the comparison.
#[inline]
#[must_use]
pub fn flush(x: f32) -> f32 {
    // Subtracting 1 wraps 0 round to the largest number, so silence skips the call too.
    if x.abs().to_bits().wrapping_sub(1) < FLUSH_BELOW.to_bits() - 1 {
        return flushed();
    }
    x
}

/// What [`flush`] gives for a value it flushes: 0. A call, and marked cold, so that the compiler
/// keeps the branch rather than computing both outcomes and choosing one.
#[cold]
#[inline(never)]
fn flushed() -> f32 {
    0.0
}

/// [`flush`]es every sample, in place.
pub fn flush_all(samples: &mut [f32]) {
    for sample in samples {
        // Chosen without a branch, so the loop runs on several samples at once.
        *sample = if sample.abs() < FLUSH_BELOW {
            0.0
        } else {
            *sample
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flush_zeroes_only_below_the_threshold() {
        for x in [0.0, f32::MIN_POSITIVE, 1e-45, 1e-40, 9.99e-31] {
            assert_eq!(flush(x), 0.0, "{x}");
            assert_eq!(flush(-x), 0.0, "-{x}");
        }
        for x in [FLUSH_BELOW, 1e-20, 1.0, f32::MAX, f32::INFINITY] {
            assert_eq!(flush(x), x);
            assert_eq!(flush(-x), -x);
        }
        assert!(flush(f32::NAN).is_nan());
    }

    #[test]
    fn test_flush_all_flushes_each_sample() {
        let mut samples = [1.0, 1e-31, -1e-40, -0.5];
        flush_all(&mut samples);
        assert_eq!(samples, [1.0, 0.0, 0.0, -0.5]);
    }
}
