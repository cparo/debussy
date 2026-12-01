//! The curves an instrument draws: its envelopes and keyboard scaling, declared per kind with
//! their units, ranges and defaults, and baked for the audio thread
//! (`docs/architecture/instruments.md` "Curve envelopes", ADR-0182).

use std::collections::BTreeMap;

use modulation::{
    Anchor, AnchorHandle, BakedEnvelope, EnvelopeCurve, InstrumentCurveError, KeyCurve, KeyTable,
    MAX_ANCHORS, ValueRange,
};

/// The most curves a node of an instrument kind this build does not know may carry.
pub const MAX_CURVES: usize = 64;

/// The range of an amplitude envelope, in dB.
pub(crate) const AMP_DB: ValueRange = ValueRange::new(-96.0, 0.0);
/// The range of a filter envelope, as a share of its amount.
pub(crate) const AMOUNT: ValueRange = ValueRange::new(0.0, 1.0);
/// The range of a pitch envelope, in semitones.
pub(crate) const PITCH: ValueRange = ValueRange::new(-48.0, 48.0);
/// The range of a keyboard level curve, in dB.
pub(crate) const KEY_LEVEL: ValueRange = ValueRange::new(-48.0, 48.0);
/// The range of a keyboard rate curve, in octaves of speed (log2 of the factor).
pub(crate) const KEY_RATE: ValueRange = ValueRange::new(-3.0, 3.0);

/// What a curve is drawn over and how it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveRole {
    /// An envelope over time in seconds, with an optional sustain anchor.
    Envelope,
    /// A keyboard scaling curve over note number, 0 to 127.
    Key,
}

/// An instrument curve as a project saves it: anchors and, for an envelope, the sustain anchor's
/// index. Checked against its [`CurveSpec`] with [`CurveSpec::check`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InstrumentCurve {
    /// The anchors, in x order.
    pub anchors: Vec<Anchor>,
    /// The sustain anchor's index; `None` for a one-shot envelope or a key curve.
    pub sustain: Option<usize>,
}

impl InstrumentCurve {
    /// A curve through `anchors`, holding at `sustain`.
    pub fn new(anchors: Vec<Anchor>, sustain: Option<usize>) -> Self {
        InstrumentCurve { anchors, sustain }
    }

    /// Straight lines through `points`, each `(x, value)`, with every handle a third of the way
    /// along its line, holding at `sustain`.
    pub fn lines(points: &[(f64, f32)], sustain: Option<usize>) -> Self {
        let mut anchors: Vec<Anchor> = points.iter().map(|&(x, v)| Anchor::new(x, v)).collect();
        for i in 1..anchors.len() {
            let (dx, dy) = (
                anchors[i].x - anchors[i - 1].x,
                anchors[i].value - anchors[i - 1].value,
            );
            anchors[i - 1].out_handle = AnchorHandle::new(dx / 3.0, dy / 3.0);
            anchors[i].in_handle = AnchorHandle::new(-dx / 3.0, -dy / 3.0);
        }
        InstrumentCurve { anchors, sustain }
    }

    /// The x of the sustain anchor if there is one, else of the last anchor: when an envelope
    /// settles. 0 for no anchors.
    pub fn settle(&self) -> f64 {
        let last = self.anchors.last().map_or(0.0, |a| a.x);
        self.sustain
            .and_then(|s| self.anchors.get(s))
            .map_or(last, |a| a.x)
    }

    /// How long the part after the sustain anchor lasts; 0 for no sustain anchor.
    pub fn release(&self) -> f64 {
        let last = self.anchors.last().map_or(0.0, |a| a.x);
        self.sustain
            .and_then(|s| self.anchors.get(s))
            .map_or(0.0, |a| last - a.x)
    }

    /// Checks only the limits every curve has, for a curve of an instrument kind this build does
    /// not know: 1 to [`MAX_ANCHORS`] anchors, finite numbers, and a sustain index among them.
    ///
    /// # Errors
    ///
    /// The [`InstrumentCurveError`] naming the first problem found.
    pub fn check_limits(&self) -> Result<(), InstrumentCurveError> {
        if self.anchors.is_empty() {
            return Err(InstrumentCurveError::Empty);
        }
        if self.anchors.len() > MAX_ANCHORS {
            return Err(InstrumentCurveError::TooManyAnchors {
                count: self.anchors.len(),
            });
        }
        for (point, a) in self.anchors.iter().enumerate() {
            if !a.x.is_finite() {
                return Err(InstrumentCurveError::XOutOfRange { point });
            }
            if !a.value.is_finite() {
                return Err(InstrumentCurveError::ValueOutOfRange { point });
            }
            let handles = [a.in_handle, a.out_handle];
            if handles
                .iter()
                .any(|h| !h.dx.is_finite() || !h.dy.is_finite())
            {
                return Err(InstrumentCurveError::NonFiniteHandle { point });
            }
        }
        match self.sustain {
            Some(sustain) if sustain >= self.anchors.len() => {
                Err(InstrumentCurveError::SustainOutOfRange { sustain })
            }
            _ => Ok(()),
        }
    }
}

/// One curve an instrument kind declares.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveSpec {
    /// The name projects save it by, such as `"amp envelope"`; never changes once released.
    pub name: String,
    /// What it is drawn over.
    pub role: CurveRole,
    /// The values it may take.
    pub range: ValueRange,
    /// The unit of its values, such as `"dB"`.
    pub unit: &'static str,
    /// The dialog group it is drawn in.
    pub group: String,
    /// Its caption within that group, such as `"Key level"`; empty when the group's heading
    /// names it.
    pub label: &'static str,
    /// The dialog row of that group.
    pub row: u32,
    /// The curve a node has until it is drawn.
    pub default: InstrumentCurve,
}

impl CurveSpec {
    /// An envelope named `name` in `group` and `row`, over `range` in `unit`, at `default`.
    pub(crate) fn envelope(
        name: impl Into<String>,
        group: impl Into<String>,
        row: u32,
        (range, unit): (ValueRange, &'static str),
        default: InstrumentCurve,
    ) -> Self {
        CurveSpec {
            name: name.into(),
            role: CurveRole::Envelope,
            range,
            unit,
            group: group.into(),
            label: "",
            row,
            default,
        }
    }

    /// A keyboard curve named `name`, captioned `label`, in `group` and `row`, over `range` in
    /// `unit`, flat at `value`.
    pub(crate) fn key(
        (name, label): (impl Into<String>, &'static str),
        group: impl Into<String>,
        row: u32,
        (range, unit): (ValueRange, &'static str),
        value: f32,
    ) -> Self {
        CurveSpec {
            name: name.into(),
            role: CurveRole::Key,
            range,
            unit,
            group: group.into(),
            label,
            row,
            default: InstrumentCurve::lines(&[(0.0, value), (127.0, value)], None),
        }
    }

    /// This spec captioned `label` within its group, such as `"Pitch envelope"` in the LFO's.
    pub(crate) fn with_label(mut self, label: &'static str) -> Self {
        self.label = label;
        self
    }

    /// Checks that `curve` is a valid curve of this spec: an envelope within
    /// [`EnvelopeCurve::new`]'s rules, or a key curve within [`KeyCurve::new`]'s with no
    /// sustain anchor, its values in this spec's range.
    ///
    /// # Errors
    ///
    /// The [`InstrumentCurveError`] naming the first problem found.
    pub fn check(&self, curve: &InstrumentCurve) -> Result<(), InstrumentCurveError> {
        match self.role {
            CurveRole::Envelope => self.envelope_of(curve).map(|_| ()),
            CurveRole::Key => self.key_of(curve).map(|_| ()),
        }
    }

    /// This spec's curve among `curves`: the one of its name if it is valid, else its default.
    pub fn pick<'a>(
        &'a self,
        curves: &'a BTreeMap<String, InstrumentCurve>,
    ) -> &'a InstrumentCurve {
        curves
            .get(&self.name)
            .filter(|c| self.check(c).is_ok())
            .unwrap_or(&self.default)
    }

    /// The value at `x` of this spec's curve among `curves` (see [`CurveSpec::pick`]); for
    /// checks and previews, off the audio thread.
    pub(crate) fn value_at(&self, curves: &BTreeMap<String, InstrumentCurve>, x: f64) -> f32 {
        let curve = self.pick(curves);
        match self.role {
            CurveRole::Envelope => self.envelope_of(curve).map(|e| e.value_at(x)),
            CurveRole::Key => self.key_of(curve).map(|k| k.value_at(x)),
        }
        .unwrap_or(self.range.min)
    }

    fn envelope_of(&self, curve: &InstrumentCurve) -> Result<EnvelopeCurve, InstrumentCurveError> {
        EnvelopeCurve::new(curve.anchors.clone(), curve.sustain, self.range)
    }

    fn key_of(&self, curve: &InstrumentCurve) -> Result<KeyCurve, InstrumentCurveError> {
        if let Some(sustain) = curve.sustain {
            return Err(InstrumentCurveError::SustainOutOfRange { sustain });
        }
        KeyCurve::new(curve.anchors.clone(), self.range)
    }

    /// The envelope this spec's `curve` makes, baked, or its default's if `curve` is invalid.
    fn bake_envelope(&self, curve: Option<&InstrumentCurve>) -> BakedEnvelope {
        let made = curve
            .and_then(|c| self.envelope_of(c).ok())
            .or_else(|| self.envelope_of(&self.default).ok());
        // The declared defaults are valid; a constant at the bottom of the range stands in for
        // safety.
        made.map_or(BakedEnvelope::constant(self.range.min), |envelope| {
            BakedEnvelope::new(&envelope)
        })
    }

    /// The key table this spec's `curve` makes, or its default's if `curve` is invalid.
    fn bake_key(&self, curve: Option<&InstrumentCurve>) -> KeyTable {
        curve
            .and_then(|c| self.key_of(c).ok())
            .or_else(|| self.key_of(&self.default).ok())
            .map_or(KeyTable::constant(0.0), |k| KeyTable::new(&k))
    }
}

/// An instrument's curves, baked for the audio thread, in the order its kind declares them:
/// envelopes in one list, key curves in the other. A node takes it as its data
/// (`signal_graph::Node::set_data`).
#[derive(Debug, Clone, PartialEq)]
pub struct BakedCurves {
    /// The envelopes, in declaration order.
    pub(crate) envelopes: Vec<BakedEnvelope>,
    /// The key curves, in declaration order.
    pub(crate) keys: Vec<KeyTable>,
}

impl BakedCurves {
    /// `curves` baked against `specs`: each spec's curve by name, or its default where it is
    /// missing or invalid. Allocates; off the audio thread.
    pub fn bake(specs: &[CurveSpec], curves: &BTreeMap<String, InstrumentCurve>) -> Self {
        let mut baked = BakedCurves {
            envelopes: Vec::new(),
            keys: Vec::new(),
        };
        for spec in specs {
            let curve = curves.get(&spec.name);
            match spec.role {
                CurveRole::Envelope => baked.envelopes.push(spec.bake_envelope(curve)),
                CurveRole::Key => baked.keys.push(spec.bake_key(curve)),
            }
        }
        baked
    }

    /// Every spec's default, baked.
    pub fn defaults(specs: &[CurveSpec]) -> Self {
        BakedCurves::bake(specs, &BTreeMap::new())
    }

    /// Whether this has `envelopes` envelopes and `keys` key curves, as a kind expects.
    pub(crate) fn fits(&self, envelopes: usize, keys: usize) -> bool {
        self.envelopes.len() == envelopes && self.keys.len() == keys
    }
}

/// The default amplitude envelope: from silence up to 0 dB over `attack`, down to `sustain` dB
/// over `decay`, held, and down to silence over `release`, each a straight line in dB except
/// the attack, which rises fast and then eases into its peak, as an amplitude ramp does.
pub(crate) fn amp_adsr(attack: f64, decay: f64, sustain: f32, release: f64) -> InstrumentCurve {
    let mut curve = InstrumentCurve::lines(
        &[
            (0.0, AMP_DB.min),
            (attack, 0.0),
            (attack + decay, sustain),
            (attack + decay + release, AMP_DB.min),
        ],
        Some(2),
    );
    // A handle straight up from the start, and one level into the peak.
    curve.anchors[0].out_handle = AnchorHandle::new(0.0, 72.0);
    curve.anchors[1].in_handle = AnchorHandle::new(-attack / 2.0, 0.0);
    curve
}

/// The default filter envelope: from 0 up to 1 over `attack`, falling to `sustain` over `decay`
/// and to 0 over `release`, each fall quick at first and easing out, as an exponential decay
/// does.
pub(crate) fn amount_adsr(attack: f64, decay: f64, sustain: f32, release: f64) -> InstrumentCurve {
    let mut curve = InstrumentCurve::lines(
        &[
            (0.0, 0.0),
            (attack, 1.0),
            (attack + decay, sustain),
            (attack + decay + release, 0.0),
        ],
        Some(2),
    );
    let a = &mut curve.anchors;
    a[1].out_handle = AnchorHandle::new(decay / 6.0, -(1.0 - sustain) * 0.75);
    a[2].in_handle = AnchorHandle::new(-decay / 2.0, 0.0);
    a[2].out_handle = AnchorHandle::new(release / 6.0, -sustain * 0.75);
    a[3].in_handle = AnchorHandle::new(-release / 2.0, 0.0);
    curve
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defaults_are_valid() {
        let specs = [
            CurveSpec::envelope(
                "a",
                "g",
                0,
                (AMP_DB, "dB"),
                amp_adsr(0.005, 0.2, -2.0, 0.25),
            ),
            CurveSpec::envelope("f", "g", 0, (AMOUNT, ""), amount_adsr(0.005, 0.3, 0.3, 0.3)),
            CurveSpec::key(("k", ""), "g", 0, (KEY_LEVEL, "dB"), 0.0),
        ];
        for spec in &specs {
            assert_eq!(spec.check(&spec.default), Ok(()), "{}", spec.name);
        }
    }

    #[test]
    fn test_check_refuses_out_of_range_and_sustained_key_curves() {
        let spec = CurveSpec::key(("k", ""), "g", 0, (KEY_RATE, ""), 0.0);
        let loud = InstrumentCurve::lines(&[(0.0, 4.0)], None);
        assert_eq!(
            spec.check(&loud),
            Err(InstrumentCurveError::ValueOutOfRange { point: 0 })
        );
        let held = InstrumentCurve::lines(&[(0.0, 0.0)], Some(0));
        assert_eq!(
            spec.check(&held),
            Err(InstrumentCurveError::SustainOutOfRange { sustain: 0 })
        );
    }

    #[test]
    fn test_bake_uses_defaults_for_missing_and_invalid_curves() {
        let specs = [
            CurveSpec::envelope(
                "a",
                "g",
                0,
                (AMP_DB, "dB"),
                amp_adsr(0.005, 0.2, -2.0, 0.25),
            ),
            CurveSpec::key(("k", ""), "g", 0, (KEY_LEVEL, "dB"), 3.0),
        ];
        let mut curves = BTreeMap::new();
        curves.insert("k".to_owned(), InstrumentCurve::lines(&[(0.0, 99.0)], None));
        let baked = BakedCurves::bake(&specs, &curves);
        assert_eq!(baked, BakedCurves::defaults(&specs));
        assert!(baked.fits(1, 1));
        assert_eq!(baked.keys[0].value_at(64.0), 3.0);
        curves.insert(
            "k".to_owned(),
            InstrumentCurve::lines(&[(0.0, -6.0), (127.0, 6.0)], None),
        );
        let baked = BakedCurves::bake(&specs, &curves);
        assert!((baked.keys[0].value_at(127.0) - 6.0).abs() < 1e-4);
    }

    #[test]
    fn test_settle_and_release() {
        let curve = amp_adsr(0.01, 0.2, -6.0, 0.5);
        assert!((curve.settle() - 0.21).abs() < 1e-12);
        assert!((curve.release() - 0.5).abs() < 1e-12);
        let one_shot = InstrumentCurve::lines(&[(0.0, 0.0), (2.0, -96.0)], None);
        assert_eq!((one_shot.settle(), one_shot.release()), (2.0, 0.0));
    }

    #[test]
    fn test_check_limits() {
        assert_eq!(
            InstrumentCurve::default().check_limits(),
            Err(InstrumentCurveError::Empty)
        );
        let nan = InstrumentCurve::lines(&[(f64::NAN, 0.0)], None);
        assert_eq!(
            nan.check_limits(),
            Err(InstrumentCurveError::XOutOfRange { point: 0 })
        );
        let ok = InstrumentCurve::lines(&[(-5.0, 1e9)], Some(0));
        assert_eq!(ok.check_limits(), Ok(()));
    }
}
