//! One FM operator, a sine oscillator modulated in phase (`docs/architecture/instruments.md`
//! "FM Synth", ADR-0177).

use std::f32::consts::TAU;

/// The phase deviation a modulator at full amplitude gives, in cycles: 4π radians.
pub(crate) const MODULATION_CYCLES: f32 = 2.0;
/// The phase deviation the feedback path gives at full feedback and full amplitude, in cycles:
/// π radians.
pub(crate) const FEEDBACK_CYCLES: f32 = 0.5;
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
}
