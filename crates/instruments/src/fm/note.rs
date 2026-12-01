//! The FM synth's note preview (`docs/architecture/effect-displays.md` "Synth note display",
//! ADR-0172): one note rendered offline by the voice code [`Fm`](super::Fm) plays with, on state
//! of its own, so it never touches a running synth.

use std::collections::BTreeMap;

use dsp::db_to_gain;
use modulation::Lfo;
use signal_graph::Parameter;

use super::algorithms::OPERATORS;
use super::{
    Block, KEY_RATE, LFO_SEED, OP_ENV, Parameters, Tone, Values, configure, configure_lfo,
    curve_specs, render,
};
use crate::curves::{BakedCurves, InstrumentCurve};
use crate::note_curve::{Envelopes, NOTE, NoteCurve, Source};

/// A fresh set of parameters at `values` (in declaration order, clamped and rounded as a
/// running synth's are); `None` for values of the wrong length.
fn parameters_at(values: &[f32]) -> Option<Parameters> {
    let p = Parameters::new().ok()?;
    let all = p.all();
    if all.len() != values.len() {
        return None;
    }
    for (parameter, &value) in all.iter().zip(values) {
        parameter.set(value);
    }
    Some(p)
}

/// Sets each of `parameters` to its default.
fn to_default<'a>(parameters: impl IntoIterator<Item = &'a Parameter>) {
    for parameter in parameters {
        parameter.set(parameter.info().default);
    }
}

/// The note curve of an FM synth whose parameters stand at `values` (in declaration order) with
/// `curves` drawn, at `sample_rate`; `None` for values of the wrong length. The values that
/// cannot change a lone note at full velocity and no bend are set to their defaults, so changing
/// one leaves the curve equal.
pub(crate) fn note_curve(
    values: &[f32],
    curves: &BTreeMap<String, InstrumentCurve>,
    sample_rate: u32,
) -> Option<NoteCurve> {
    let p = parameters_at(values)?;
    to_default([&p.voices, &p.bend_range]);
    to_default(p.operators.iter().map(|op| &op.velocity));
    if p.lfo_pitch_depth.get() == 0.0 && p.lfo_amp_depth.get() == 0.0 {
        to_default([
            &p.lfo_rate,
            &p.lfo_delay,
            &p.lfo_shape,
            &p.lfo_key_sync,
            &p.pitch_mod_sensitivity,
        ]);
    }
    let algorithm = super::ALGORITHMS[p.algorithm_index()];
    let specs = curve_specs();
    let (mut settle, mut release) = (0.0_f64, 0.0_f64);
    for i in (0..OPERATORS).filter(|&i| algorithm.is_carrier(i)) {
        let envelope = specs[OP_ENV + i].pick(curves);
        // The specs list the envelopes (pitch, then one per operator) before the key curves.
        let key_rate = &specs[OP_ENV + OPERATORS + KEY_RATE + i];
        let rate = f64::from(key_rate.value_at(curves, NOTE.into())).exp2();
        settle = settle.max(envelope.settle() / rate);
        release = release.max(envelope.release() / rate);
    }
    // At most minutes, well inside `f32`.
    #[allow(clippy::cast_possible_truncation)]
    let envelopes = Envelopes {
        settle: settle as f32,
        release: release as f32,
    };
    let kept = specs
        .iter()
        .filter_map(|spec| curves.get_key_value(&spec.name))
        .map(|(name, curve)| (name.clone(), curve.clone()))
        .collect();
    let values = p.all().iter().map(Parameter::get).collect();
    Some(NoteCurve::new(
        Source::Fm,
        (values, kept),
        sample_rate,
        envelopes,
    ))
}

/// `frames` samples of an A4 at velocity 127 from an FM synth at `values` with `curves` drawn,
/// at `sample_rate`, released at frame `gate_off`, after the output gain: what a running synth
/// with the same values and curves, prepared at the same rate, plays for that note from rest.
/// Silence for values of the wrong length. Allocates.
pub(crate) fn render_note(
    (values, curves): (&[f32], &BTreeMap<String, InstrumentCurve>),
    sample_rate: u32,
    gate_off: usize,
    frames: usize,
) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    let Some(p) = parameters_at(values) else {
        return out;
    };
    let sample_rate = sample_rate.max(1);
    // Sample rates are exact in `f32` well past any audio rate.
    #[allow(clippy::cast_precision_loss)]
    let rate = sample_rate as f32;
    let curves = BakedCurves::bake(&curve_specs(), curves);
    let mut pool = Tone::pool(1, rate);
    let block = Block::new(&p, rate);
    for voice in pool.voices.iter_mut() {
        configure(voice, &block, &curves);
        voice.reset(&curves);
    }
    let mut lfo = Lfo::new(sample_rate, LFO_SEED);
    configure_lfo(&mut lfo, &p);
    let values = Values::of(&p);
    let gain = db_to_gain(p.gain.get());
    let sync = p.osc_key_sync.get() >= 0.5;
    pool.note_on(NOTE, 1.0, 1, 0.0, false, (sync, &curves));
    for (n, out) in out.iter_mut().enumerate() {
        if n == gate_off {
            pool.note_off(NOTE, &curves);
        }
        let frame = block.frame(&values, lfo.next_value());
        if pool.voices[0].is_free() {
            continue;
        }
        let sample = render(&mut pool.voices[0], &frame, &curves);
        *out = sample * pool.step_fade(0, 0.0, &curves) * gain;
    }
    out
}

#[cfg(test)]
mod tests {
    use dsp::{Stft, note_to_hz};

    use super::*;

    /// The curves of the default patch with `drawn` set by name.
    fn curves(drawn: &[(&str, InstrumentCurve)]) -> BTreeMap<String, InstrumentCurve> {
        drawn
            .iter()
            .map(|(name, c)| ((*name).to_owned(), c.clone()))
            .collect()
    }

    /// An envelope that rises to 0 dB in 1 ms, holds there, and releases over 0.5 s.
    fn full() -> InstrumentCurve {
        InstrumentCurve::lines(
            &[(0.0, -96.0), (0.001, 0.0), (0.002, 0.0), (0.502, -96.0)],
            Some(2),
        )
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const RATE: u32 = 48_000;

    /// The FM synth's default values with `changes` set by name.
    fn values_with(changes: &[(&str, f32)]) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        Ok(crate::registry::values_with("fm", changes).ok_or("no fm")?)
    }

    /// `frames` of a held A4 from the defaults with `changes` and operators `full` drawn with
    /// [`full`] envelopes.
    fn held(
        changes: &[(&str, f32)],
        full_ops: &[usize],
        frames: usize,
    ) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        let names: Vec<String> = full_ops
            .iter()
            .map(|n| format!("op {n} envelope"))
            .collect();
        let drawn: Vec<(&str, InstrumentCurve)> =
            names.iter().map(|n| (n.as_str(), full())).collect();
        let values = values_with(changes)?;
        Ok(render_note(
            (&values, &curves(&drawn)),
            RATE,
            frames,
            frames,
        ))
    }

    /// A lone carrier, operator 1, at 0 dB (with a [`full`] envelope), on algorithm 32, every
    /// other operator silent, at 0 dB gain.
    fn lone_carrier() -> Vec<(String, f32)> {
        let mut changes = vec![
            ("algorithm".to_owned(), 31.0),
            ("gain".to_owned(), 0.0),
            ("op 1 level".to_owned(), 0.0),
        ];
        for op in 2..=6 {
            changes.push((format!("op {op} level"), -96.0));
        }
        changes
    }

    fn as_refs(changes: &[(String, f32)]) -> Vec<(&str, f32)> {
        changes.iter().map(|(n, v)| (n.as_str(), *v)).collect()
    }

    /// The share of `signal`'s spectral energy (one 8192-sample frame) above 1.5 × `hz`.
    fn energy_above(signal: &[f32], hz: f32) -> Result<f32, Box<dyn std::error::Error>> {
        let mut stft = Stft::new(8192)?;
        let mut magnitudes = vec![0.0; stft.bins()];
        stft.magnitudes(&signal[..8192], &mut magnitudes)?;
        let bin_hz = RATE as f32 / 8192.0;
        let total: f32 = magnitudes.iter().map(|m| m * m).sum();
        let above: f32 = magnitudes
            .iter()
            .enumerate()
            .filter(|(k, _)| *k as f32 * bin_hz > 1.5 * hz)
            .map(|(_, m)| m * m)
            .sum();
        Ok(above / total)
    }

    #[test]
    fn test_render_lone_carrier_is_a_full_scale_sine_at_the_note() -> TestResult {
        let note = held(&as_refs(&lone_carrier()), &[1], 48_000)?;
        let settled = &note[480..];
        let peak = settled.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((peak - 1.0).abs() < 1e-3, "{peak}");
        let crossings = settled
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        // About 440 upward crossings a second.
        let expected = 440.0 * settled.len() as f32 / RATE as f32;
        assert!((crossings as f32 - expected).abs() <= 2.0, "{crossings}");
        Ok(())
    }

    #[test]
    fn test_render_fixed_mode_ignores_the_note_and_detune_shifts_it() -> TestResult {
        let mut changes = lone_carrier();
        changes.push(("op 1 mode".to_owned(), 1.0));
        changes.push(("op 1 fixed".to_owned(), 1_000.0));
        let note = held(&as_refs(&changes), &[1], 48_000)?;
        let crossings = note
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        assert!((crossings as f32 - 1_000.0).abs() <= 2.0, "{crossings}");
        changes.push(("op 1 detune".to_owned(), 50.0));
        let note = held(&as_refs(&changes), &[1], 48_000)?;
        let crossings = note
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        let expected = 1_000.0 * (50.0f32 / 1_200.0).exp2();
        assert!((crossings as f32 - expected).abs() <= 2.0, "{crossings}");
        Ok(())
    }

    #[test]
    fn test_render_modulation_index_rises_with_modulator_level() -> TestResult {
        // Algorithm 1: operator 2 modulates carrier 1; 3 to 6 silent.
        let mut base = lone_carrier();
        base[0].1 = 0.0;
        base.retain(|(n, _)| n != "op 2 level");
        let mut energies = Vec::new();
        for level in [-96.0, -30.0, -12.0, 0.0] {
            let mut changes = base.clone();
            changes.push(("op 2 level".to_owned(), level));
            let note = held(&as_refs(&changes), &[1, 2], 16_384)?;
            energies.push(energy_above(&note[4_096..], note_to_hz(69.0))?);
        }
        assert!(energies[0] < 0.01, "{energies:?}");
        assert!(energies.is_sorted(), "{energies:?}");
        assert!(energies[3] > 0.5, "{energies:?}");
        Ok(())
    }

    #[test]
    fn test_render_full_feedback_stays_bounded() -> TestResult {
        let mut changes = lone_carrier();
        changes.push(("feedback".to_owned(), 1.0));
        // Algorithm 32's feedback is on operator 6: make it the carrier that sounds.
        changes.retain(|(n, _)| n != "op 6 level");
        changes.push(("op 6 level".to_owned(), 0.0));
        let note = held(&as_refs(&changes), &[1, 6], 48_000)?;
        assert!(note.iter().all(|s| s.is_finite() && s.abs() <= 2.0 + 1e-3));
        let brighter = energy_above(&note[4_096..], note_to_hz(69.0))?;
        assert!(brighter > 0.1, "{brighter}");
        Ok(())
    }

    #[test]
    fn test_render_voice_frees_itself_after_the_carriers_release() -> TestResult {
        let values = values_with(&as_refs(&lone_carrier()))?;
        let drawn = curves(&[("op 1 envelope", full())]);
        let note = render_note((&values, &drawn), RATE, 4_800, 48_000);
        // Operator 1 releases over 0.5 s: silent by then.
        assert!(note[4_800 + 25_000..].iter().all(|s| *s == 0.0));
        assert!(note[4_800 + 1_000] != 0.0);
        Ok(())
    }

    #[test]
    fn test_note_curve_span_follows_the_carriers_envelopes() -> TestResult {
        let short = InstrumentCurve::lines(&[(0.0, -96.0), (0.1, 0.0), (0.2, -96.0)], Some(1));
        let slow = InstrumentCurve::lines(&[(0.0, -96.0), (9.0, 0.0), (9.5, -96.0)], Some(1));
        let carrier = InstrumentCurve::lines(
            &[
                (0.0, -96.0),
                (0.5, 0.0),
                (1.0, -10.0),
                (1.5, -20.0),
                (2.5, -96.0),
            ],
            Some(3),
        );
        let mut drawn = curves(&[
            ("op 1 envelope", carrier),
            ("op 3 envelope", short.clone()),
            ("op 5 envelope", short),
            ("op 2 envelope", slow),
        ]);
        let curve = note_curve(&values_with(&[])?, &drawn, RATE).ok_or("no curve")?;
        assert!(
            (curve.gate_off() - 1.75).abs() < 1e-3,
            "{}",
            curve.gate_off()
        );
        // A keyboard rate curve that plays operator 1 twice as fast at A4 halves its time.
        drawn.insert(
            "op 1 key rate".to_owned(),
            InstrumentCurve::lines(&[(0.0, 1.0)], None),
        );
        let faster = note_curve(&values_with(&[])?, &drawn, RATE).ok_or("no curve")?;
        assert!(
            (faster.gate_off() - 1.0).abs() < 1e-3,
            "{}",
            faster.gate_off()
        );
        Ok(())
    }

    #[test]
    fn test_note_curve_ignores_values_that_cannot_change_the_note() -> TestResult {
        let curve = |changes: &[(&str, f32)]| -> Result<NoteCurve, Box<dyn std::error::Error>> {
            Ok(note_curve(&values_with(changes)?, &BTreeMap::new(), RATE).ok_or("no curve")?)
        };
        let base = curve(&[])?;
        for change in [
            ("voices", 3.0),
            ("bend range", 12.0),
            ("op 1 velocity", 0.1),
        ] {
            assert_eq!(curve(&[change])?, base, "{}", change.0);
        }
        assert_eq!(curve(&[("lfo rate", 9.0)])?, base);
        assert_ne!(curve(&[("op 1 ratio", 2.0)])?, base);
        let mut wrong = values_with(&[])?;
        wrong.push(0.0);
        assert!(note_curve(&wrong, &BTreeMap::new(), RATE).is_none());
        Ok(())
    }

    #[test]
    fn test_render_is_deterministic_and_the_default_patch_sounds() -> TestResult {
        let values = values_with(&[])?;
        let none = BTreeMap::new();
        let a = render_note((&values, &none), RATE, 24_000, 48_000);
        assert_eq!(a, render_note((&values, &none), RATE, 24_000, 48_000));
        let peak = a.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1 && peak < 1.0, "{peak}");
        Ok(())
    }
}
