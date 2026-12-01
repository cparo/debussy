//! Instrument curves baked for the audio thread: [`BakedEnvelope`], a piecewise-linear table
//! flattened from an [`EnvelopeCurve`], and [`KeyTable`], a [`KeyCurve`] sampled at every note
//! (`docs/architecture/modulation.md` "Instrument curves", ADR-0182). Baking allocates and runs off
//! the audio thread; reading allocates nothing.

use crate::instrument_curve::{Anchor, EnvelopeCurve, KeyCurve, MAX_NOTE, ValueRange, cubic};

/// The most points a baked envelope holds.
pub const MAX_BAKED_POINTS: usize = 4_096;

/// The flattening tolerance as a fraction of the curve's value range: no point of the baked
/// table's lines is further than this from the curve, at the sampled parameters, before the
/// point limit forces a coarser table.
pub const BAKE_TOLERANCE: f32 = 1.0e-4;

/// The shortest glide, in seconds of envelope time: an offset fades over a part's first segment,
/// or over this when that segment is shorter or the part has none.
pub const MIN_GLIDE_SECONDS: f64 = 0.001;

/// How many times a segment may be halved in curve parameter while flattening.
const MAX_DEPTH: u32 = 10;

/// The number of notes a key table holds, 0 to 127.
pub const KEY_NOTES: usize = 128;

/// An envelope as a piecewise-linear table over time, flattened from an [`EnvelopeCurve`] so
/// that the audio thread only interpolates. It keeps where the envelope sustains and how long
/// each part's glide lasts (see [`CurvePlayer`](crate::CurvePlayer)).
#[derive(Debug, Clone, PartialEq)]
pub struct BakedEnvelope {
    /// The points' times in seconds, strictly increasing from 0.
    times: Vec<f64>,
    /// The points' values, in the curve's unit and range.
    values: Vec<f32>,
    /// The sustain anchor's time.
    sustain: Option<f64>,
    /// How long an offset takes to fade when the attack part starts.
    attack_glide: f64,
    /// How long an offset takes to fade when the release part starts.
    release_glide: f64,
}

impl BakedEnvelope {
    /// `curve`, flattened: each segment is halved in curve parameter until the line between its
    /// pieces' ends is within [`BAKE_TOLERANCE`] of the range of the curve at a quarter, half and
    /// three quarters of each piece, or [`MAX_DEPTH`] halvings. If the table would exceed
    /// [`MAX_BAKED_POINTS`], it is flattened again at twice the tolerance until it fits.
    pub fn new(curve: &EnvelopeCurve) -> Self {
        let anchors = curve.anchors();
        let range = curve.range();
        let mut tolerance = f64::from(range.span() * BAKE_TOLERANCE);
        let (times, values) = loop {
            let table = flatten(anchors, range, tolerance);
            if table.0.len() <= MAX_BAKED_POINTS {
                break table;
            }
            tolerance *= 2.0;
        };
        let glide = |part_start: usize| {
            let first = anchors
                .get(part_start + 1)
                .map_or(0.0, |next| next.x - anchors[part_start].x);
            first.max(MIN_GLIDE_SECONDS)
        };
        let sustain = curve.sustain();
        BakedEnvelope {
            times,
            values,
            sustain: sustain.map(|s| anchors[s].x),
            attack_glide: match sustain {
                Some(0) => MIN_GLIDE_SECONDS,
                _ => glide(0),
            },
            release_glide: sustain.map_or(MIN_GLIDE_SECONDS, glide),
        }
    }

    /// A one-shot envelope that is `value` throughout.
    pub fn constant(value: f32) -> Self {
        BakedEnvelope {
            times: vec![0.0],
            values: vec![value],
            sustain: None,
            attack_glide: MIN_GLIDE_SECONDS,
            release_glide: MIN_GLIDE_SECONDS,
        }
    }

    /// The number of points in the table.
    pub fn len(&self) -> usize {
        self.times.len()
    }

    /// Whether the table has no points; never, for a table made by [`BakedEnvelope::new`].
    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// The sustain anchor's time in seconds, if the envelope has one.
    pub fn sustain(&self) -> Option<f64> {
        self.sustain
    }

    /// The last point's time: how long the envelope runs, sustain aside.
    pub fn end(&self) -> f64 {
        self.times.last().copied().unwrap_or(0.0)
    }

    /// The value at time 0.
    pub fn start_value(&self) -> f32 {
        self.values.first().copied().unwrap_or(0.0)
    }

    /// The value at the end.
    pub fn end_value(&self) -> f32 {
        self.values.last().copied().unwrap_or(0.0)
    }

    /// How long, in seconds of envelope time, an offset fades over when the attack part starts.
    pub fn attack_glide(&self) -> f64 {
        self.attack_glide
    }

    /// How long, in seconds of envelope time, an offset fades over when the release part
    /// starts.
    pub fn release_glide(&self) -> f64 {
        self.release_glide
    }

    /// The value at `seconds`, interpolated linearly: the first value before 0 or at NaN, the
    /// last after the end. Finds the line by binary search.
    pub fn value_at(&self, seconds: f64) -> f32 {
        let mut cursor = 0;
        self.value_from(&mut cursor, seconds)
    }

    /// The value at `seconds`, as [`BakedEnvelope::value_at`] gives it, starting the search at
    /// line `cursor` and leaving it at the line read, so reads in time order cost constant time.
    /// Any cursor gives the right value.
    pub(crate) fn value_from(&self, cursor: &mut usize, seconds: f64) -> f32 {
        let (times, values) = (&self.times, &self.values);
        let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
            return 0.0;
        };
        if seconds.is_nan() || seconds <= first {
            *cursor = 0;
            return values[0];
        }
        if seconds >= last {
            return values[values.len() - 1];
        }
        // Here there are two points at least and `first < seconds < last`.
        let lines = times.len() - 1;
        let spans = |i: usize| times[i] <= seconds && seconds < times[i + 1];
        if !(*cursor < lines && spans(*cursor)) {
            *cursor = if *cursor + 1 < lines && spans(*cursor + 1) {
                *cursor + 1
            } else {
                times.partition_point(|&t| t <= seconds) - 1
            };
        }
        let i = *cursor;
        let along = (seconds - times[i]) / (times[i + 1] - times[i]);
        let (a, b) = (f64::from(values[i]), f64::from(values[i + 1]));
        (a + along * (b - a)) as f32
    }
}

/// The table of points flattened from `anchors` at `tolerance`, in value units.
fn flatten(anchors: &[Anchor], range: ValueRange, tolerance: f64) -> (Vec<f64>, Vec<f32>) {
    let mut table = Table::default();
    if let Some(first) = anchors.first() {
        table.push(first.x, range.clamp(f64::from(first.value)));
    }
    for pair in anchors.windows(2) {
        let segment = cubic(&pair[0], &pair[1]);
        let point = |t: f64| {
            let (x, y) = segment.point(t);
            (pair[0].x + x, range.clamp(y))
        };
        subdivide(
            &mut table,
            &point,
            (0.0, point(0.0)),
            (1.0, point(1.0)),
            tolerance,
            0,
        );
        // The anchor itself, exactly, so a sustain anchor's time is a point of the table.
        table.push(pair[1].x, range.clamp(f64::from(pair[1].value)));
    }
    (table.times, table.values)
}

/// Points being collected in time order.
#[derive(Default)]
struct Table {
    times: Vec<f64>,
    values: Vec<f32>,
}

impl Table {
    /// Adds the point if its time is after the last one's; a point no later, which only
    /// rounding makes, is skipped.
    fn push(&mut self, time: f64, value: f64) {
        if self.times.last().is_none_or(|&last| time > last) {
            self.times.push(time);
            self.values.push(value as f32);
        }
    }
}

/// Adds the inner points of the piece from `start` to `end`, each `(t, (x, y))`, halving it
/// until it is flat within `tolerance`.
fn subdivide(
    table: &mut Table,
    point: &dyn Fn(f64) -> (f64, f64),
    start: (f64, (f64, f64)),
    end: (f64, (f64, f64)),
    tolerance: f64,
    depth: u32,
) {
    let (t0, (x0, y0)) = start;
    let (t1, (x1, y1)) = end;
    let chord = |x: f64| {
        if x1 > x0 {
            y0 + (y1 - y0) * ((x - x0) / (x1 - x0))
        } else {
            y0
        }
    };
    let flat = [0.25, 0.5, 0.75].iter().all(|&k| {
        let (x, y) = point(t0 + k * (t1 - t0));
        (y - chord(x)).abs() <= tolerance
    });
    if flat || depth >= MAX_DEPTH {
        return;
    }
    let tm = 0.5 * (t0 + t1);
    let middle = (tm, point(tm));
    subdivide(table, point, start, middle, tolerance, depth + 1);
    table.push(middle.1.0, middle.1.1);
    subdivide(table, point, middle, end, tolerance, depth + 1);
}

/// A [`KeyCurve`] sampled at every note, 0 to 127, read by linear interpolation between notes.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyTable {
    values: [f32; KEY_NOTES],
}

impl KeyTable {
    /// `curve` sampled at each whole note.
    pub fn new(curve: &KeyCurve) -> Self {
        let mut values = [0.0; KEY_NOTES];
        for (note, value) in values.iter_mut().enumerate() {
            *value = curve.value_at(note as f64);
        }
        KeyTable { values }
    }

    /// A table of `value` at every note.
    pub fn constant(value: f32) -> Self {
        KeyTable {
            values: [value; KEY_NOTES],
        }
    }

    /// The value at `note`, interpolated between whole notes; clamped to 0 to 127, NaN is 0.
    pub fn value_at(&self, note: f32) -> f32 {
        let note = if note.is_nan() {
            0.0
        } else {
            note.clamp(0.0, MAX_NOTE as f32)
        };
        // From 0 to 127, so the cast is exact and in bounds.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let below = note.floor() as usize;
        let above = (below + 1).min(KEY_NOTES - 1);
        let along = note - note.floor();
        let (a, b) = (self.values[below], self.values[above]);
        a + along * (b - a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::InstrumentCurveError;
    use crate::instrument_curve::AnchorHandle;

    const DB: ValueRange = ValueRange::new(-96.0, 0.0);

    /// An envelope with curved segments: a fast convex rise, a slow fall to a sustain, and an
    /// S-shaped release.
    fn shaped() -> Result<EnvelopeCurve, InstrumentCurveError> {
        let h = AnchorHandle::new;
        EnvelopeCurve::new(
            vec![
                Anchor::new(0.0, -96.0).with_handles(h(0.0, 0.0), h(0.0, 80.0)),
                Anchor::new(0.02, 0.0).with_handles(h(-0.01, 0.0), h(0.1, -20.0)),
                Anchor::new(0.8, -18.0).with_handles(h(-0.3, 0.0), h(0.5, 0.0)),
                Anchor::new(2.0, -96.0).with_handles(h(-0.5, 0.0), h(0.0, 0.0)),
            ],
            Some(2),
            DB,
        )
    }

    #[test]
    fn test_baked_envelope_new_is_within_tolerance() -> Result<(), InstrumentCurveError> {
        let curve = shaped()?;
        let baked = BakedEnvelope::new(&curve);
        assert!(baked.len() < 1_000, "{} points", baked.len());
        let bound = f64::from(DB.span() * BAKE_TOLERANCE) * 2.0;
        for k in 0..=20_000 {
            let t = f64::from(k) * 1.0e-4;
            let error = f64::from(baked.value_at(t) - curve.value_at(t)).abs();
            assert!(error <= bound, "t {t}: error {error}");
        }
        Ok(())
    }

    #[test]
    fn test_baked_envelope_new_keeps_anchors_and_parts() -> Result<(), InstrumentCurveError> {
        let baked = BakedEnvelope::new(&shaped()?);
        assert_eq!(baked.sustain(), Some(0.8));
        assert_eq!(baked.value_at(0.8), -18.0);
        assert_eq!(baked.end(), 2.0);
        assert_eq!(baked.start_value(), -96.0);
        assert_eq!(baked.end_value(), -96.0);
        assert_eq!(baked.attack_glide(), 0.02);
        assert!((baked.release_glide() - 1.2).abs() < 1e-12);
        assert!(baked.times.windows(2).all(|w| w[0] < w[1]));
        Ok(())
    }

    #[test]
    fn test_baked_envelope_glides_have_a_floor() -> Result<(), InstrumentCurveError> {
        let single = EnvelopeCurve::new(vec![Anchor::new(0.0, -6.0)], Some(0), DB)?;
        let baked = BakedEnvelope::new(&single);
        assert_eq!(baked.attack_glide(), MIN_GLIDE_SECONDS);
        assert_eq!(baked.release_glide(), MIN_GLIDE_SECONDS);
        assert_eq!(baked.value_at(5.0), -6.0);
        Ok(())
    }

    #[test]
    fn test_baked_envelope_new_caps_the_points() -> Result<(), InstrumentCurveError> {
        // Many wild segments, each wanting the deepest subdivision.
        let h = AnchorHandle::new;
        let anchors = (0..crate::MAX_ANCHORS)
            .map(|i| {
                let value = if i % 2 == 0 { -96.0 } else { 0.0 };
                Anchor::new(i as f64 * 0.01, value).with_handles(h(0.0, 90.0), h(0.0, -90.0))
            })
            .collect();
        let curve = EnvelopeCurve::new(anchors, None, DB)?;
        let baked = BakedEnvelope::new(&curve);
        assert!(baked.len() <= MAX_BAKED_POINTS);
        Ok(())
    }

    #[test]
    fn test_value_from_matches_value_at_in_any_order() -> Result<(), InstrumentCurveError> {
        let baked = BakedEnvelope::new(&shaped()?);
        let mut cursor = 0;
        let times = (0..300)
            .map(|k| f64::from(k) * 0.01 - 0.5)
            .chain((0..300).rev().map(|k| f64::from(k) * 0.007))
            .chain([f64::NAN, 1.0, 0.0, f64::INFINITY]);
        for t in times {
            assert_eq!(baked.value_from(&mut cursor, t), baked.value_at(t), "t {t}");
        }
        // A cursor past the end of a shorter table still reads correctly.
        let mut far = baked.len() + 10;
        let short = BakedEnvelope::new(&EnvelopeCurve::new(
            vec![Anchor::new(0.0, -96.0), Anchor::new(1.0, 0.0)],
            None,
            DB,
        )?);
        assert!((short.value_from(&mut far, 0.5) + 48.0).abs() < 1e-4);
        Ok(())
    }

    #[test]
    fn test_key_table_interpolates_and_guards() -> Result<(), InstrumentCurveError> {
        let curve = KeyCurve::new(
            vec![Anchor::new(36.0, -12.0), Anchor::new(84.0, 12.0)],
            ValueRange::new(-48.0, 48.0),
        )?;
        let table = KeyTable::new(&curve);
        assert_eq!(table.value_at(0.0), -12.0);
        assert_eq!(table.value_at(127.0), 12.0);
        assert!(table.value_at(60.0).abs() < 1e-4);
        assert!((table.value_at(60.5) - 0.25).abs() < 1e-4);
        assert_eq!(table.value_at(f32::NAN), -12.0);
        assert_eq!(table.value_at(1.0e9), 12.0);
        assert_eq!(table.value_at(f32::NEG_INFINITY), -12.0);
        assert_eq!(KeyTable::constant(3.0).value_at(64.2), 3.0);
        let flat = BakedEnvelope::constant(-12.0);
        assert_eq!(
            (flat.value_at(3.0), flat.end(), flat.sustain()),
            (-12.0, 0.0, None)
        );
        Ok(())
    }
}
