//! Instrument curves: [`EnvelopeCurve`], an envelope drawn as cubic Bézier segments over time
//! with an optional sustain anchor, and [`KeyCurve`], a curve over note number
//! (`docs/architecture/modulation.md` "Instrument curves", ADR-0182).

use crate::bezier::Cubic;
use crate::error::InstrumentCurveError;

/// The most anchors an instrument curve may have.
pub const MAX_ANCHORS: usize = 64;

/// The latest x an envelope's anchor may have, in seconds.
pub const MAX_ENVELOPE_SECONDS: f64 = 180.0;

/// The highest note number, the end of a key curve's x range.
pub const MAX_NOTE: f64 = 127.0;

/// A handle: a Bézier control point given as an offset from its anchor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AnchorHandle {
    /// The offset in x.
    pub dx: f64,
    /// The offset in value.
    pub dy: f32,
}

impl AnchorHandle {
    /// A handle at offset (`dx`, `dy`).
    pub fn new(dx: f64, dy: f32) -> Self {
        AnchorHandle { dx, dy }
    }
}

/// An anchor of an instrument curve, with the handles that shape the segments either side of
/// it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Anchor {
    /// The anchor's x: seconds on an envelope, a note number on a key curve.
    pub x: f64,
    /// The anchor's value, in the curve's unit.
    pub value: f32,
    /// The handle shaping the segment that ends here; unused on the first anchor.
    pub in_handle: AnchorHandle,
    /// The handle shaping the segment that starts here; unused on the last anchor.
    pub out_handle: AnchorHandle,
}

impl Anchor {
    /// An anchor at (`x`, `value`) with both handles on the anchor.
    pub fn new(x: f64, value: f32) -> Self {
        Anchor {
            x,
            value,
            ..Anchor::default()
        }
    }

    /// This, with in-handle `in_handle` and out-handle `out_handle`.
    #[must_use]
    pub fn with_handles(self, in_handle: AnchorHandle, out_handle: AnchorHandle) -> Self {
        Anchor {
            in_handle,
            out_handle,
            ..self
        }
    }
}

/// The values a curve may take, in its unit: dB for an amplitude envelope, semitones for a
/// pitch envelope, and so on. Anchors must lie in it, and what the curve gives is clamped to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueRange {
    /// The lowest value.
    pub min: f32,
    /// The highest value.
    pub max: f32,
}

impl ValueRange {
    /// The range `min` to `max`.
    pub const fn new(min: f32, max: f32) -> Self {
        ValueRange { min, max }
    }

    /// Whether `value` is finite and in the range.
    pub fn contains(&self, value: f32) -> bool {
        value.is_finite() && self.min <= value && value <= self.max
    }

    /// `value` clamped to the range; NaN is the minimum.
    pub fn clamp(&self, value: f64) -> f64 {
        if value.is_nan() {
            f64::from(self.min)
        } else {
            value.clamp(f64::from(self.min), f64::from(self.max))
        }
    }

    /// The width of the range.
    pub fn span(&self) -> f32 {
        self.max - self.min
    }

    fn check(&self) -> Result<(), InstrumentCurveError> {
        if self.min.is_finite() && self.max.is_finite() && self.min < self.max {
            Ok(())
        } else {
            Err(InstrumentCurveError::InvalidRange)
        }
    }
}

/// An envelope drawn as a curve: anchors in strictly increasing time from 0 seconds, each pair
/// joined by a cubic Bézier segment that is a function of time, with at most one sustain anchor.
/// The part up to the sustain anchor plays on gate-on and holds there; the rest plays on
/// gate-off. Without a sustain anchor the envelope is one-shot. Always valid: it can only be made
/// through [`EnvelopeCurve::new`].
#[derive(Debug, Clone, PartialEq)]
pub struct EnvelopeCurve {
    anchors: Vec<Anchor>,
    sustain: Option<usize>,
    range: ValueRange,
}

impl EnvelopeCurve {
    /// An envelope through `anchors`, holding at anchor `sustain` if given, with values in
    /// `range`; or the first reason they do not make one: see [`check_anchors`], and the first
    /// anchor must be at 0 seconds, the last at most [`MAX_ENVELOPE_SECONDS`], and `sustain` an
    /// index of `anchors`.
    ///
    /// # Errors
    ///
    /// The [`InstrumentCurveError`] naming the first problem found.
    pub fn new(
        anchors: Vec<Anchor>,
        sustain: Option<usize>,
        range: ValueRange,
    ) -> Result<Self, InstrumentCurveError> {
        check_anchors(&anchors, range, (0.0, MAX_ENVELOPE_SECONDS))?;
        if anchors.first().map(|a| a.x) != Some(0.0) {
            return Err(InstrumentCurveError::StartNotAtZero);
        }
        if let Some(sustain) = sustain
            && sustain >= anchors.len()
        {
            return Err(InstrumentCurveError::SustainOutOfRange { sustain });
        }
        Ok(EnvelopeCurve {
            anchors,
            sustain,
            range,
        })
    }

    /// The anchors, in time order.
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// The sustain anchor's index, if there is one.
    pub fn sustain(&self) -> Option<usize> {
        self.sustain
    }

    /// The values the envelope may take.
    pub fn range(&self) -> ValueRange {
        self.range
    }

    /// The value at `seconds`, clamped to the range: the first anchor's value before it, the
    /// last's after it. Bisects the segment; for checks and drawing, not the audio thread, which
    /// reads a [`BakedEnvelope`](crate::BakedEnvelope).
    pub fn value_at(&self, seconds: f64) -> f32 {
        value_at(&self.anchors, self.range, seconds)
    }
}

/// A curve over note number, 0 to 127: anchors in strictly increasing note order, each pair
/// joined by a cubic Bézier segment that is a function of the note. Before the first anchor it
/// is the first anchor's value, after the last the last's. Always valid: it can only be made
/// through [`KeyCurve::new`].
#[derive(Debug, Clone, PartialEq)]
pub struct KeyCurve {
    anchors: Vec<Anchor>,
    range: ValueRange,
}

impl KeyCurve {
    /// A key curve through `anchors`, with values in `range`; or the first reason they do not
    /// make one (see [`check_anchors`]; every anchor's x must be from 0 to [`MAX_NOTE`]).
    ///
    /// # Errors
    ///
    /// The [`InstrumentCurveError`] naming the first problem found.
    pub fn new(anchors: Vec<Anchor>, range: ValueRange) -> Result<Self, InstrumentCurveError> {
        check_anchors(&anchors, range, (0.0, MAX_NOTE))?;
        Ok(KeyCurve { anchors, range })
    }

    /// The anchors, in note order.
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// The values the curve may take.
    pub fn range(&self) -> ValueRange {
        self.range
    }

    /// The value at `note`, clamped to the range. Bisects the segment; for checks and drawing,
    /// not the audio thread, which reads a [`KeyTable`](crate::KeyTable).
    pub fn value_at(&self, note: f64) -> f32 {
        value_at(&self.anchors, self.range, note)
    }
}

/// Checks that `anchors` make a valid instrument curve with values in `range` and x in
/// `x_range` (inclusive): there is at least one anchor and at most [`MAX_ANCHORS`], every x is
/// finite, in `x_range` and after the one before, every value is in `range`, every handle offset
/// is finite, and every segment is a function of x (the rule of `Curve::validate`).
///
/// # Errors
///
/// The [`InstrumentCurveError`] naming the first problem found.
pub fn check_anchors(
    anchors: &[Anchor],
    range: ValueRange,
    x_range: (f64, f64),
) -> Result<(), InstrumentCurveError> {
    range.check()?;
    if anchors.is_empty() {
        return Err(InstrumentCurveError::Empty);
    }
    if anchors.len() > MAX_ANCHORS {
        return Err(InstrumentCurveError::TooManyAnchors {
            count: anchors.len(),
        });
    }
    for (point, anchor) in anchors.iter().enumerate() {
        if !(anchor.x.is_finite() && x_range.0 <= anchor.x && anchor.x <= x_range.1) {
            return Err(InstrumentCurveError::XOutOfRange { point });
        }
        if !range.contains(anchor.value) {
            return Err(InstrumentCurveError::ValueOutOfRange { point });
        }
        let handles = [anchor.in_handle, anchor.out_handle];
        if handles
            .iter()
            .any(|h| !h.dx.is_finite() || !h.dy.is_finite())
        {
            return Err(InstrumentCurveError::NonFiniteHandle { point });
        }
    }
    for (segment, pair) in anchors.windows(2).enumerate() {
        if pair[1].x <= pair[0].x {
            return Err(InstrumentCurveError::NotIncreasing { point: segment + 1 });
        }
        if !cubic(&pair[0], &pair[1]).is_function_of_x() {
            return Err(InstrumentCurveError::NotFunctionOfX { segment });
        }
    }
    Ok(())
}

/// The segment from `start` to `end`, x measured from `start`.
pub(crate) fn cubic(start: &Anchor, end: &Anchor) -> Cubic {
    let span = end.x - start.x;
    Cubic {
        x: [start.out_handle.dx, span + end.in_handle.dx, span],
        y: [
            f64::from(start.value),
            f64::from(start.value) + f64::from(start.out_handle.dy),
            f64::from(end.value) + f64::from(end.in_handle.dy),
            f64::from(end.value),
        ],
    }
}

/// The value of the curve through valid, non-empty `anchors` at `x`, clamped to `range`.
fn value_at(anchors: &[Anchor], range: ValueRange, x: f64) -> f32 {
    let (Some(first), Some(last)) = (anchors.first(), anchors.last()) else {
        return range.min;
    };
    let value = if x.is_nan() || x <= first.x {
        f64::from(first.value)
    } else if x >= last.x {
        f64::from(last.value)
    } else {
        // `first.x < x < last.x`, so there are two anchors and the index is in 1..len.
        let after = anchors.partition_point(|a| a.x <= x);
        let (start, end) = (&anchors[after - 1], &anchors[after]);
        cubic(start, end).y_at(x - start.x)
    };
    range.clamp(value) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const DB: ValueRange = ValueRange::new(-96.0, 0.0);

    #[test]
    fn test_envelope_curve_new_accepts_a_sustained_envelope() -> Result<(), InstrumentCurveError> {
        let anchors = vec![
            Anchor::new(0.0, -96.0),
            Anchor::new(0.01, 0.0),
            Anchor::new(0.5, -12.0),
            Anchor::new(1.0, -96.0),
        ];
        let curve = EnvelopeCurve::new(anchors, Some(2), DB)?;
        assert_eq!(curve.sustain(), Some(2));
        assert_eq!(curve.value_at(0.5), -12.0);
        assert_eq!(curve.value_at(-1.0), -96.0);
        assert_eq!(curve.value_at(9.0), -96.0);
        Ok(())
    }

    #[test]
    fn test_envelope_curve_new_refuses_bad_envelopes() {
        let ok = || vec![Anchor::new(0.0, -96.0), Anchor::new(1.0, 0.0)];
        assert_eq!(
            EnvelopeCurve::new(Vec::new(), None, DB),
            Err(InstrumentCurveError::Empty)
        );
        assert_eq!(
            EnvelopeCurve::new(vec![Anchor::new(0.1, 0.0)], None, DB),
            Err(InstrumentCurveError::StartNotAtZero)
        );
        assert_eq!(
            EnvelopeCurve::new(ok(), Some(2), DB),
            Err(InstrumentCurveError::SustainOutOfRange { sustain: 2 })
        );
        let mut late = ok();
        late[1].x = MAX_ENVELOPE_SECONDS + 1.0;
        assert_eq!(
            EnvelopeCurve::new(late, None, DB),
            Err(InstrumentCurveError::XOutOfRange { point: 1 })
        );
        let mut same = ok();
        same.push(Anchor::new(1.0, 0.0));
        assert_eq!(
            EnvelopeCurve::new(same, None, DB),
            Err(InstrumentCurveError::NotIncreasing { point: 2 })
        );
        let mut loud = ok();
        loud[1].value = 0.5;
        assert_eq!(
            EnvelopeCurve::new(loud, None, DB),
            Err(InstrumentCurveError::ValueOutOfRange { point: 1 })
        );
        let mut nan = ok();
        nan[0].out_handle = AnchorHandle::new(f64::NAN, 0.0);
        assert_eq!(
            EnvelopeCurve::new(nan, None, DB),
            Err(InstrumentCurveError::NonFiniteHandle { point: 0 })
        );
        let mut back = ok();
        back[0].out_handle = AnchorHandle::new(-0.1, 0.0);
        assert_eq!(
            EnvelopeCurve::new(back, None, DB),
            Err(InstrumentCurveError::NotFunctionOfX { segment: 0 })
        );
        let many = (0..=MAX_ANCHORS)
            .map(|i| Anchor::new(i as f64, -1.0))
            .collect();
        assert_eq!(
            EnvelopeCurve::new(many, None, DB),
            Err(InstrumentCurveError::TooManyAnchors {
                count: MAX_ANCHORS + 1
            })
        );
        assert_eq!(
            EnvelopeCurve::new(ok(), None, ValueRange::new(1.0, 1.0)),
            Err(InstrumentCurveError::InvalidRange)
        );
    }

    #[test]
    fn test_key_curve_new_checks_the_note_range() -> Result<(), InstrumentCurveError> {
        let range = ValueRange::new(-48.0, 48.0);
        let curve = KeyCurve::new(vec![Anchor::new(0.0, -6.0), Anchor::new(127.0, 6.0)], range)?;
        assert!((curve.value_at(63.5)).abs() < 1e-4);
        assert_eq!(
            KeyCurve::new(vec![Anchor::new(128.0, 0.0)], range),
            Err(InstrumentCurveError::XOutOfRange { point: 0 })
        );
        assert_eq!(
            KeyCurve::new(vec![Anchor::new(-1.0, 0.0)], range),
            Err(InstrumentCurveError::XOutOfRange { point: 0 })
        );
        Ok(())
    }

    #[test]
    fn test_value_at_clamps_overshoot_to_the_range() -> Result<(), InstrumentCurveError> {
        let anchors = vec![
            Anchor::new(0.0, 0.0)
                .with_handles(AnchorHandle::default(), AnchorHandle::new(0.3, 50.0)),
            Anchor::new(1.0, 0.0),
        ];
        let curve = EnvelopeCurve::new(anchors, None, DB)?;
        assert_eq!(curve.value_at(0.3), 0.0);
        assert_eq!(curve.value_at(f64::NAN), 0.0);
        Ok(())
    }
}
