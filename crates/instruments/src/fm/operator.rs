//! One FM operator, a sine oscillator modulated in phase, and its keyboard scaling
//! (`docs/architecture/instruments.md` "FM synthesizer", ADR-0177).

use std::f32::consts::TAU;

/// The phase deviation a modulator at full amplitude gives, in cycles: 4π radians.
pub(crate) const MODULATION_CYCLES: f32 = 2.0;
/// The phase deviation the feedback path gives at full feedback and full amplitude, in cycles:
/// π radians.
pub(crate) const FEEDBACK_CYCLES: f32 = 0.5;
/// How far from the break point, in semitones, a keyboard level curve reaches its full depth.
const SCALING_SPAN: f32 = 48.0;
/// How sharply an exponential keyboard level curve bends: its depth at a share *x* of the span
/// is `(2^(k·x) − 1) / (2^k − 1)` of the full depth.
const EXP_BEND: f32 = 4.0;
/// The note at which keyboard rate scaling leaves the envelope times as set: middle C.
const RATE_SCALING_CENTRE: f32 = 60.0;
/// The semitones over which keyboard rate scaling at full amount doubles the envelope rates.
const RATE_SCALING_DOUBLING: f32 = 24.0;

/// A sine oscillator with a phase input. Never allocates.
#[derive(Debug, Clone, Default)]
pub(crate) struct Operator {
    /// The phase in cycles, `0 ≤ phase < 1`.
    phase: f64,
}

impl Operator {
    /// The next output: `amplitude · sin(2π · (phase + modulation))`, with `modulation` in
    /// cycles; then the phase advances by `increment` cycles.
    pub fn next(&mut self, increment: f64, modulation: f32, amplitude: f32) -> f32 {
        // The phase is below 1, well inside `f32`'s precision for one sample's sine.
        #[allow(clippy::cast_possible_truncation)]
        let phase = self.phase as f32;
        let out = amplitude * (TAU * (phase + modulation)).sin();
        let next = self.phase + increment;
        self.phase = next - next.floor();
        if !self.phase.is_finite() {
            self.phase = 0.0;
        }
        out
    }

    /// Returns the phase to 0.
    pub fn reset(&mut self) {
        self.phase = 0.0;
    }
}

/// The shape of one side of a keyboard level curve, in the order of the `curve` parameters'
/// choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Curve {
    /// Falling linearly in dB with distance.
    #[default]
    NegativeLinear,
    /// Falling slowly near the break point, then faster.
    NegativeExponential,
    /// Rising slowly near the break point, then faster.
    PositiveExponential,
    /// Rising linearly in dB with distance.
    PositiveLinear,
}

/// The curves by name, in choice order.
pub(crate) const CURVES: [(&str, Curve); 4] = [
    ("-lin", Curve::NegativeLinear),
    ("-exp", Curve::NegativeExponential),
    ("+exp", Curve::PositiveExponential),
    ("+lin", Curve::PositiveLinear),
];

impl Curve {
    /// The level offset in dB at a share `x` (0 to 1) of the span from the break point, at
    /// `depth` dB.
    fn offset(self, x: f32, depth: f32) -> f32 {
        let exp = || ((EXP_BEND * x).exp2() - 1.0) / (EXP_BEND.exp2() - 1.0);
        match self {
            Curve::NegativeLinear => -depth * x,
            Curve::NegativeExponential => -depth * exp(),
            Curve::PositiveExponential => depth * exp(),
            Curve::PositiveLinear => depth * x,
        }
    }
}

/// One operator's keyboard level scaling.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct KeyScaling {
    /// The note with no offset.
    pub break_point: f32,
    /// The depth below and above the break point, in dB.
    pub depth: [f32; 2],
    /// The curve below and above the break point.
    pub curve: [Curve; 2],
}

impl KeyScaling {
    /// The level offset for `note`, in dB: the curve on the note's side of the break point,
    /// reaching its depth [`SCALING_SPAN`] semitones away and staying there beyond.
    pub fn level(&self, note: f32) -> f32 {
        let distance = note - self.break_point;
        let x = (distance.abs() / SCALING_SPAN).min(1.0);
        let side = usize::from(distance > 0.0);
        let offset = self.curve[side].offset(x, self.depth[side]);
        if offset.is_finite() { offset } else { 0.0 }
    }
}

/// The factor keyboard rate scaling divides envelope times by for `note` at `amount` (0 to 1):
/// 1 at middle C, doubling every [`RATE_SCALING_DOUBLING`] semitones above it at full amount and
/// halving as far below.
pub(crate) fn rate_scale(note: f32, amount: f32) -> f32 {
    let scale = (amount * (note - RATE_SCALING_CENTRE) / RATE_SCALING_DOUBLING).exp2();
    if scale.is_finite() { scale } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_operator_next_is_a_sine_and_modulation_shifts_its_phase() {
        let mut op = Operator::default();
        assert_eq!(op.next(0.25, 0.0, 1.0), 0.0);
        assert!((op.next(0.25, 0.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((op.next(0.25, 0.0, 0.5)).abs() < 1e-6);
        // A quarter cycle of modulation at phase ¾ reads phase 1: 0.
        assert!(op.next(0.25, 0.25, 1.0).abs() < 1e-5);
        op.reset();
        assert!((op.next(0.0, 0.25, 1.0) - 1.0).abs() < 1e-6);
        // A bad increment does not poison the phase.
        op.next(f64::NAN, 0.0, 1.0);
        assert_eq!(op.next(0.0, 0.0, 1.0), 0.0);
    }

    #[test]
    fn test_key_scaling_at_above_and_below_the_break_point() {
        let scaling = KeyScaling {
            break_point: 60.0,
            depth: [24.0, 12.0],
            curve: [Curve::NegativeLinear, Curve::PositiveLinear],
        };
        assert_eq!(scaling.level(60.0), 0.0);
        assert_eq!(scaling.level(36.0), -12.0);
        assert_eq!(scaling.level(12.0), -24.0);
        assert_eq!(scaling.level(0.0), -24.0);
        assert_eq!(scaling.level(84.0), 6.0);
        assert_eq!(scaling.level(127.0), 12.0);
    }

    #[test]
    fn test_key_scaling_exponential_curves_bend_away_from_the_break_point() {
        let scaling = KeyScaling {
            break_point: 60.0,
            depth: [48.0, 48.0],
            curve: [Curve::NegativeExponential, Curve::PositiveExponential],
        };
        let near = scaling.level(72.0);
        assert!(near > 0.0 && near < 12.0, "{near}");
        assert!((scaling.level(108.0) - 48.0).abs() < 1e-4);
        assert!(scaling.level(48.0) > -12.0);
        assert!((scaling.level(12.0) + 48.0).abs() < 1e-4);
    }

    #[test]
    fn test_rate_scale_doubles_every_two_octaves_at_full_amount() {
        assert_eq!(rate_scale(60.0, 1.0), 1.0);
        assert_eq!(rate_scale(84.0, 1.0), 2.0);
        assert_eq!(rate_scale(36.0, 1.0), 0.5);
        assert_eq!(rate_scale(96.0, 0.0), 1.0);
        assert_eq!(rate_scale(f32::NAN, 1.0), 1.0);
    }
}
