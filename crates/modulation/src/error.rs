//! The errors this crate returns.

use thiserror::Error;

/// Why a list of points is not a valid [`Curve`](crate::Curve)
/// (`docs/architecture/automation.md` "Curves").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CurveError {
    /// The point's frame is not after the frame of the point before it.
    #[error("point {point} is not after the point before it")]
    NotIncreasing {
        /// The point's index.
        point: usize,
    },
    /// The point's value is not a finite number from 0 to 1.
    #[error("point {point} has a value outside 0 to 1")]
    ValueOutOfRange {
        /// The point's index.
        point: usize,
    },
    /// One of the point's handle offsets is not finite.
    #[error("point {point} has a handle that is not finite")]
    NonFiniteHandle {
        /// The point's index.
        point: usize,
    },
    /// The segment's handles make it turn back in time, so it is not a function of time.
    #[error("segment {segment} turns back in time")]
    NotFunctionOfTime {
        /// The segment's index: segment `i` joins point `i` to point `i + 1`.
        segment: usize,
    },
}

/// Why anchors do not make a valid instrument curve, an
/// [`EnvelopeCurve`](crate::EnvelopeCurve) or a [`KeyCurve`](crate::KeyCurve)
/// (`docs/architecture/modulation.md` "Instrument curves").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InstrumentCurveError {
    /// The curve has no anchors.
    #[error("the curve has no points")]
    Empty,
    /// The curve has more anchors than [`MAX_ANCHORS`](crate::MAX_ANCHORS).
    #[error("the curve has {count} points, more than allowed")]
    TooManyAnchors {
        /// How many it has.
        count: usize,
    },
    /// The anchor's x is not finite or is outside the curve's x range.
    #[error("point {point} is outside the curve's range")]
    XOutOfRange {
        /// The anchor's index.
        point: usize,
    },
    /// An envelope's first anchor is not at x = 0.
    #[error("the envelope does not start at 0")]
    StartNotAtZero,
    /// The anchor's x is not after the x of the anchor before it.
    #[error("point {point} is not after the point before it")]
    NotIncreasing {
        /// The anchor's index.
        point: usize,
    },
    /// The anchor's value is not a finite number in the curve's value range.
    #[error("point {point} has a value outside the curve's range")]
    ValueOutOfRange {
        /// The anchor's index.
        point: usize,
    },
    /// One of the anchor's handle offsets is not finite.
    #[error("point {point} has a handle that is not finite")]
    NonFiniteHandle {
        /// The anchor's index.
        point: usize,
    },
    /// The segment's handles make it turn back in x.
    #[error("segment {segment} turns back")]
    NotFunctionOfX {
        /// The segment's index: segment `i` joins anchor `i` to anchor `i + 1`.
        segment: usize,
    },
    /// The sustain anchor's index is not an anchor of the curve.
    #[error("the sustain point {sustain} is not a point of the curve")]
    SustainOutOfRange {
        /// The index given.
        sustain: usize,
    },
    /// The value range is empty or not finite.
    #[error("the value range is empty or not finite")]
    InvalidRange,
}
