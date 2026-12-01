//! The FM synth's note preview (`docs/architecture/effect-displays.md` "Synth note display",
//! ADR-0172): one note rendered offline by the voice code [`Fm`](super::Fm) plays with, on state
//! of its own, so it never touches a running synth.

use dsp::db_to_gain;
use modulation::Lfo;
use signal_graph::Parameter;

use super::algorithms::OPERATORS;
use super::{Block, LFO_SEED, Parameters, Tone, Values, configure, configure_lfo, render};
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

/// The note curve of an FM synth whose parameters stand at `values` (in declaration order), at
/// `sample_rate`; `None` for values of the wrong length. The values that cannot change a lone
/// note at full velocity and no bend are set to their defaults, so changing one leaves the curve
/// equal.
pub(crate) fn note_curve(values: &[f32], sample_rate: u32) -> Option<NoteCurve> {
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
    let mut envelopes = Envelopes {
        settle: 0.0,
        release: 0.0,
    };
    for i in (0..OPERATORS).filter(|&i| algorithm.is_carrier(i)) {
        let times = p.operators[i].envelope.times();
        envelopes.settle = envelopes.settle.max(times[0] + times[1] + times[2]);
        envelopes.release = envelopes.release.max(times[3]);
    }
    let values = p.all().iter().map(Parameter::get).collect();
    Some(NoteCurve::new(Source::Fm, values, sample_rate, envelopes))
}

/// `frames` samples of an A4 at velocity 127 from an FM synth at `values`, at `sample_rate`,
/// released at frame `gate_off`, after the output gain: what a running synth with the same
/// values, prepared at the same rate, plays for that note from rest. Silence for values of the
/// wrong length. Allocates.
pub(crate) fn render_note(
    values: &[f32],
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
    let mut pool = Tone::pool(1, rate);
    let block = Block::new(&p, rate);
    for voice in pool.voices.iter_mut() {
        configure(voice, &block);
        voice.reset();
    }
    let mut lfo = Lfo::new(sample_rate, LFO_SEED);
    configure_lfo(&mut lfo, &p);
    let values = Values::of(&p);
    let gain = db_to_gain(p.gain.get());
    pool.note_on(NOTE, 1.0, 1, 0.0, false, p.osc_key_sync.get() >= 0.5);
    for (n, out) in out.iter_mut().enumerate() {
        if n == gate_off {
            pool.note_off(NOTE);
        }
        let frame = block.frame(&values, lfo.next_value());
        if pool.voices[0].is_free() {
            continue;
        }
        let sample = render(&mut pool.voices[0], &frame);
        *out = sample * pool.step_fade(0, 0.0) * gain;
    }
    out
}

#[cfg(test)]
mod tests {
    use dsp::{Stft, note_to_hz};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const RATE: u32 = 48_000;

    /// The FM synth's default values with `changes` set by name.
    fn values_with(changes: &[(&str, f32)]) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        Ok(crate::registry::values_with("fm", changes).ok_or("no fm")?)
    }

    /// `frames` of a held A4 from the defaults with `changes`.
    fn held(
        changes: &[(&str, f32)],
        frames: usize,
    ) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
        Ok(render_note(&values_with(changes)?, RATE, frames, frames))
    }

    /// A lone carrier, operator 1, at 0 dB with a flat envelope, on algorithm 32, every other
    /// operator silent, at 0 dB gain.
    fn lone_carrier() -> Vec<(String, f32)> {
        let mut changes = vec![
            ("algorithm".to_owned(), 31.0),
            ("gain".to_owned(), 0.0),
            ("op 1 level".to_owned(), 0.0),
            ("op 1 time 1".to_owned(), 0.001),
        ];
        for n in 1..=3 {
            changes.push((format!("op 1 level {n}"), 0.0));
        }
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
        let note = held(&as_refs(&lone_carrier()), 48_000)?;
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
        let note = held(&as_refs(&changes), 48_000)?;
        let crossings = note
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        assert!((crossings as f32 - 1_000.0).abs() <= 2.0, "{crossings}");
        changes.push(("op 1 detune".to_owned(), 50.0));
        let note = held(&as_refs(&changes), 48_000)?;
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
            for n in 1..=3 {
                changes.push((format!("op 2 level {n}"), 0.0));
            }
            let note = held(&as_refs(&changes), 16_384)?;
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
        for n in 1..=3 {
            changes.push((format!("op 6 level {n}"), 0.0));
        }
        let note = held(&as_refs(&changes), 48_000)?;
        assert!(note.iter().all(|s| s.is_finite() && s.abs() <= 2.0 + 1e-3));
        let brighter = energy_above(&note[4_096..], note_to_hz(69.0))?;
        assert!(brighter > 0.1, "{brighter}");
        Ok(())
    }

    #[test]
    fn test_render_voice_frees_itself_after_the_carriers_release() -> TestResult {
        let values = values_with(&as_refs(&lone_carrier()))?;
        let note = render_note(&values, RATE, 4_800, 48_000);
        // Release time 4 defaults to 0.5 s on operator 1: silent by then.
        assert!(note[4_800 + 25_000..].iter().all(|s| *s == 0.0));
        assert!(note[4_800 + 1_000] != 0.0);
        Ok(())
    }

    #[test]
    fn test_note_curve_span_follows_the_carriers_envelopes() -> TestResult {
        let curve = note_curve(
            &values_with(&[
                ("op 1 time 1", 0.5),
                ("op 1 time 2", 0.5),
                ("op 1 time 3", 0.5),
                ("op 1 time 4", 1.0),
                ("op 3 time 3", 0.1),
                ("op 5 time 3", 0.1),
                ("op 2 time 3", 9.0),
            ])?,
            RATE,
        )
        .ok_or("no curve")?;
        assert!(
            (curve.gate_off() - 1.75).abs() < 1e-3,
            "{}",
            curve.gate_off()
        );
        Ok(())
    }

    #[test]
    fn test_note_curve_ignores_values_that_cannot_change_the_note() -> TestResult {
        let curve = |changes: &[(&str, f32)]| -> Result<NoteCurve, Box<dyn std::error::Error>> {
            Ok(note_curve(&values_with(changes)?, RATE).ok_or("no curve")?)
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
        assert!(note_curve(&wrong, RATE).is_none());
        Ok(())
    }

    #[test]
    fn test_render_is_deterministic_and_the_default_patch_sounds() -> TestResult {
        let values = values_with(&[])?;
        let a = render_note(&values, RATE, 24_000, 48_000);
        assert_eq!(a, render_note(&values, RATE, 24_000, 48_000));
        let peak = a.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1 && peak < 1.0, "{peak}");
        Ok(())
    }
}
