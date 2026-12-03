//! The synthesizer run in a processing graph from an event source, every block inside the
//! real-time guard: note timing, release, voice stealing, pitch bend, velocity, reset and every
//! parameter's range, every curve's extremes, a curve drawn while a note plays; and the note
//! display's preview against the synth it pictures. The FM synthesizer runs under the same
//! guard.

use std::collections::BTreeMap;
use std::error::Error as StdError;

use audio_buffers::Layout;
use instruments::{
    CurveRole, InstrumentCurve, MAX_VOICES, bake_curves, curve_specs, instrument, note_curve,
    parameter_infos,
};
use realtime_guard::{GuardAllocator, assert_realtime};
use signal_graph::{Config, Event, Graph, Message, NodeId, Parameter, Runner};

#[global_allocator]
static ALLOCATOR: GuardAllocator = GuardAllocator;

type TestResult = Result<(), Box<dyn StdError>>;

/// `drawn` as a map by name.
fn map(drawn: &[(&str, InstrumentCurve)]) -> BTreeMap<String, InstrumentCurve> {
    drawn
        .iter()
        .map(|(name, c)| ((*name).to_owned(), c.clone()))
        .collect()
}

/// An amplitude envelope from silence up to 0 dB over `attack` seconds, down to `sustain` dB
/// over 0.2 s, held, and down to silence over `release`, each a straight line in dB.
fn amp(attack: f64, sustain: f32, release: f64) -> InstrumentCurve {
    InstrumentCurve::lines(
        &[
            (0.0, -96.0),
            (attack, 0.0),
            (attack + 0.2, sustain),
            (attack + 0.2 + release, -96.0),
        ],
        Some(2),
    )
}

const RATE: u32 = 48_000;
const BLOCK: usize = 128;

/// An event source feeding one synth, feeding a stereo sink.
struct Rig {
    graph: Graph,
    runner: Runner,
    synth: NodeId,
    source: NodeId,
    sink: NodeId,
}

impl Rig {
    /// A synth with each `(name, value)` set before it is added.
    fn new(settings: &[(&str, f32)]) -> Result<Self, Box<dyn StdError>> {
        Rig::of("synth", settings)
    }

    /// An instrument of kind `kind` with each `(name, value)` set before it is added.
    fn of(kind: &str, settings: &[(&str, f32)]) -> Result<Self, Box<dyn StdError>> {
        Rig::drawn(kind, settings, &[])
    }

    /// An instrument of kind `kind` with each `(name, value)` set and the curves `drawn` before
    /// it is added.
    fn drawn(
        kind: &str,
        settings: &[(&str, f32)],
        drawn: &[(&str, InstrumentCurve)],
    ) -> Result<Self, Box<dyn StdError>> {
        let (mut graph, runner) = Graph::new(Config::new(RATE, BLOCK))?;
        let node = instrument(kind).ok_or("no such instrument")?;
        for parameter in node.parameters() {
            if let Some((_, value)) = settings.iter().find(|(n, _)| *n == parameter.info().name) {
                parameter.set(*value);
            }
        }
        let synth = graph.add_node(node);
        if let Some(data) = bake_curves(kind, &map(drawn)) {
            graph.set_node_data(synth, data)?;
        }
        let source = graph.add_event_source();
        let sink = graph.add_sink(Layout::Stereo);
        graph.connect(source, 0, synth, 0)?;
        graph.connect(synth, 0, sink, 0)?;
        graph.commit()?;
        Ok(Rig {
            graph,
            runner,
            synth,
            source,
            sink,
        })
    }

    /// Draws `drawn` on the running instrument of kind `kind`, from the next block.
    fn draw(&mut self, kind: &str, drawn: &[(&str, InstrumentCurve)]) -> TestResult {
        let data = bake_curves(kind, &map(drawn)).ok_or("no curves")?;
        self.graph.set_node_data(self.synth, data)?;
        self.graph.commit()?;
        Ok(())
    }

    fn parameter(&self, name: &str) -> Result<Parameter, Box<dyn StdError>> {
        Ok(self
            .graph
            .parameters(self.synth)
            .ok_or("no synth")?
            .iter()
            .find(|p| p.info().name == name)
            .cloned()
            .ok_or("no such parameter")?)
    }

    /// Renders `frames` frames (a whole number of blocks), with each event at its frame counted
    /// from the start of this render, and returns the left channel. Checks that both channels
    /// are the same.
    fn render(
        &mut self,
        frames: usize,
        events: &[(usize, Message)],
    ) -> Result<Vec<f32>, Box<dyn StdError>> {
        let mut out = vec![0.0; frames];
        for (b, chunk) in out.chunks_mut(BLOCK).enumerate() {
            let start = b * BLOCK;
            assert_realtime(|| self.block(start, chunk, events))?;
        }
        Ok(out)
    }

    fn block(
        &mut self,
        start: usize,
        out: &mut [f32],
        events: &[(usize, Message)],
    ) -> Result<(), &'static str> {
        self.runner
            .begin_block(out.len())
            .map_err(|_| "block refused")?;
        let buffer = self
            .runner
            .event_source_mut(self.source)
            .ok_or("no event source")?;
        for &(frame, message) in events
            .iter()
            .filter(|(f, _)| (start..start + out.len()).contains(f))
        {
            // Within one block of 128 frames.
            #[allow(clippy::cast_possible_truncation)]
            let frame = (frame - start) as u32;
            if !buffer.push(Event { frame, message }) {
                return Err("event source full");
            }
        }
        self.runner.process();
        let sink = self.runner.sink(self.sink).ok_or("no sink")?;
        let (left, right) = (
            sink.channel(0).ok_or("no left")?,
            sink.channel(1).ok_or("no right")?,
        );
        if left != right {
            return Err("left and right differ");
        }
        out.copy_from_slice(left);
        Ok(())
    }
}

fn on(note: u8, velocity: u8) -> Result<Message, &'static str> {
    Message::note_on(0, note, velocity).ok_or("bad note on")
}

fn off(note: u8) -> Result<Message, &'static str> {
    Message::note_off(0, note, 0).ok_or("bad note off")
}

fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn rms(signal: &[f32]) -> f32 {
    (signal.iter().map(|s| s * s).sum::<f32>() / signal.len().max(1) as f32).sqrt()
}

/// The frequency of `signal` from its rising zero crossings, interpolated.
fn frequency(signal: &[f32]) -> f32 {
    let crossings: Vec<f32> = signal
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, w)| i as f32 + w[0] / (w[0] - w[1]))
        .collect();
    match (crossings.first(), crossings.last()) {
        (Some(first), Some(last)) if crossings.len() > 1 => {
            (crossings.len() - 1) as f32 * RATE as f32 / (last - first)
        }
        _ => 0.0,
    }
}

/// An amplitude envelope like [`amp`]`(attack, −1.94, 0.25)` whose attack rises fast from
/// silence and eases into its peak, as an amplitude ramp does.
fn eased(attack: f64) -> InstrumentCurve {
    let mut curve = amp(attack, -1.94, 0.25);
    curve.anchors[0].out_handle = modulation::AnchorHandle::new(0.0, 72.0);
    curve.anchors[1].in_handle = modulation::AnchorHandle::new(-attack / 2.0, 0.0);
    curve
}

/// A plain patch: one saw, the filter open, no filter envelope, and with [`plain_amp`], full
/// sustain.
const PLAIN: &[(&str, f32)] = &[
    ("osc 2 level", 0.0),
    ("cutoff", 20_000.0),
    ("envelope amount", 0.0),
    ("gain", 0.0),
];

/// The plain patch's amplitude envelope: up in 1 ms, held at 0 dB, released over 50 ms.
fn plain_amp() -> Vec<(&'static str, InstrumentCurve)> {
    vec![("amp envelope", amp(0.001, 0.0, 0.05))]
}

/// A synth playing [`PLAIN`] and [`plain_amp`] with each `(name, value)` of `extra` set.
fn plain(extra: &[(&str, f32)]) -> Result<Rig, Box<dyn StdError>> {
    Rig::drawn("synth", &[PLAIN, extra].concat(), &plain_amp())
}

#[test]
fn test_note_on_sounds_from_its_frame_and_silence_before() -> TestResult {
    let mut rig = plain(&[])?;
    let at = 300;
    let out = rig.render(2 * BLOCK + 512, &[(at, on(60, 100)?)])?;
    assert!(out[..at].iter().all(|&s| s == 0.0), "sound before the note");
    assert!(peak(&out[at..at + 64]) > 0.01, "no sound after the note");
    Ok(())
}

#[test]
fn test_note_off_decays_to_silence_after_the_release() -> TestResult {
    let mut rig = plain(&[])?;
    let out = rig.render(4_096, &[(0, on(60, 100)?), (2_048, off(60)?)])?;
    assert!(rms(&out[1_024..2_048]) > 0.1);
    // 50 ms release covers 99% in 2 400 frames; well past it, nothing is left.
    let after = rig.render(9_600, &[])?;
    assert!(
        peak(&after[4_800..]) < 1e-4,
        "still sounding: {}",
        peak(&after[4_800..])
    );
    Ok(())
}

#[test]
fn test_seventeenth_note_steals_without_a_click() -> TestResult {
    let mut rig = Rig::drawn(
        "synth",
        &[
            ("voices", 16.0),
            ("osc 2 level", 0.0),
            ("cutoff", 2_000.0),
            ("envelope amount", 0.0),
            ("gain", -24.0),
        ],
        &[("amp envelope", eased(0.01))],
    )?;
    let mut events = Vec::new();
    for k in 0..=MAX_VOICES {
        // Low notes, one every 512 frames, all held.
        #[allow(clippy::cast_possible_truncation)]
        events.push((k * 512, on(36 + k as u8, 100)?));
    }
    let out = rig.render(512 * (MAX_VOICES + 2), &events)?;
    // The steal is at the 17th note; the largest sample-to-sample step around it stays near
    // what the sustained voices make on their own.
    let steal = 512 * MAX_VOICES;
    let step = |range: std::ops::Range<usize>| {
        out[range]
            .windows(2)
            .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()))
    };
    let before = step(steal - 512..steal);
    let around = step(steal..steal + 512);
    assert!(
        around < 1.5 * before,
        "step {around} around the steal, {before} before"
    );
    assert!(out.iter().all(|s| s.is_finite()));
    Ok(())
}

#[test]
fn test_pitch_bend_up_two_semitones_raises_the_frequency() -> TestResult {
    let mut rig = plain(&[("osc 1 wave", 2.0)])?;
    let before = rig.render(9_600, &[(0, on(57, 100)?)])?;
    let bend = Message::pitch_bend(0, 16_383).ok_or("bad bend")?;
    let after = rig.render(9_600, &[(0, bend)])?;
    let (f0, f1) = (frequency(&before[2_400..]), frequency(&after[2_400..]));
    assert!((f0 - 220.0).abs() < 1.0, "{f0}");
    let ratio = f1 / f0;
    // 16 383 is one step short of the top: 2 · 8 191/8 192 semitones.
    let expected = (2.0 * 8_191.0 / 8_192.0 / 12.0_f32).exp2();
    assert!(
        (ratio - expected).abs() < 0.002,
        "{ratio} against {expected}"
    );
    Ok(())
}

#[test]
fn test_higher_velocity_is_louder() -> TestResult {
    let mut soft = plain(&[])?;
    let mut loud = plain(&[])?;
    let s = soft.render(4_096, &[(0, on(60, 30)?)])?;
    let l = loud.render(4_096, &[(0, on(60, 120)?)])?;
    assert!(rms(&l[1_024..]) > 1.5 * rms(&s[1_024..]));
    Ok(())
}

#[test]
fn test_reset_silences_at_once_and_releases_the_pedal() -> TestResult {
    let mut rig = Rig::drawn("synth", &[], &[("amp envelope", amp(0.005, -1.94, 5.0))])?;
    let pedal = Message::control_change(0, 64, 127).ok_or("bad pedal")?;
    rig.render(2_048, &[(0, pedal), (0, on(60, 100)?), (100, off(60)?)])?;
    rig.runner.reset();
    let out = rig.render(1_024, &[])?;
    assert_eq!(peak(&out), 0.0);
    // The pedal is up after the reset: a new note's release is not held.
    // Held by the pedal it would stay at the −1.94 dB sustain; released over 5 s, a second
    // in, it is near −21 dB.
    let out = rig.render(48_000, &[(0, on(62, 100)?), (512, off(62)?)])?;
    assert!(peak(&out[out.len() - 1_024..]) < 0.6 * peak(&out[..1_024]));
    Ok(())
}

#[test]
fn test_every_parameter_at_its_limits_plays_finite_bounded_audio() -> TestResult {
    every_parameter_at_its_limits("synth")
}

/// Every parameter of instrument kind `kind` at its minimum and its maximum plays a chord as
/// finite, bounded audio, and a reset silences it.
fn every_parameter_at_its_limits(kind: &str) -> TestResult {
    let rig = Rig::of(kind, &[])?;
    let infos: Vec<_> = rig
        .graph
        .parameters(rig.synth)
        .ok_or("no synth")?
        .iter()
        .map(|p| p.info().clone())
        .collect();
    drop(rig);
    let chord = [
        (0, on(48, 127)?),
        (0, on(67, 64)?),
        (0, on(96, 1)?),
        (3_000, off(48)?),
    ];
    for info in &infos {
        for value in [info.min, info.max] {
            let mut rig = Rig::of(kind, &[(&info.name, value)])?;
            rig.parameter(&info.name)?.set(value);
            let out = rig.render(6_144, &chord)?;
            assert!(out.iter().all(|s| s.is_finite()), "{} = {value}", info.name);
            assert!(
                peak(&out) < 64.0,
                "{} = {value}: peak {}",
                info.name,
                peak(&out)
            );
            rig.runner.reset();
            assert_eq!(
                peak(&rig.render(BLOCK, &[])?),
                0.0,
                "{} = {value}",
                info.name
            );
        }
    }
    Ok(())
}

#[test]
fn test_every_curve_at_its_extremes_plays_finite_bounded_audio() -> TestResult {
    every_curve_at_its_extremes("synth")
}

/// Every curve of instrument kind `kind` drawn at the bottom and the top of its range, and as a
/// steep zig-zag of the most anchors across it, plays a chord as finite, bounded audio, and a
/// reset silences it.
fn every_curve_at_its_extremes(kind: &str) -> TestResult {
    let chord = [
        (0, on(48, 127)?),
        (0, on(67, 64)?),
        (0, on(96, 1)?),
        (3_000, off(48)?),
    ];
    for spec in curve_specs(kind).ok_or("no such instrument")? {
        let (low, high) = (spec.range.min, spec.range.max);
        let curves = match spec.role {
            CurveRole::Envelope => {
                let zigzag: Vec<(f64, f32)> = (0..modulation::MAX_ANCHORS)
                    .map(|i| (i as f64 * 0.001, if i % 2 == 0 { low } else { high }))
                    .collect();
                vec![
                    InstrumentCurve::lines(&[(0.0, low)], None),
                    InstrumentCurve::lines(&[(0.0, high), (0.01, high)], Some(1)),
                    InstrumentCurve::lines(&zigzag, Some(31)),
                ]
            }
            CurveRole::Key => vec![
                InstrumentCurve::lines(&[(0.0, low), (127.0, high)], None),
                InstrumentCurve::lines(&[(0.0, high), (127.0, low)], None),
            ],
        };
        for curve in curves {
            assert_eq!(spec.check(&curve), Ok(()), "{}", spec.name);
            let mut rig = Rig::drawn(kind, &[], &[(spec.name.as_str(), curve)])?;
            let out = rig.render(6_144, &chord)?;
            assert!(out.iter().all(|s| s.is_finite()), "{}", spec.name);
            assert!(peak(&out) < 64.0, "{}: peak {}", spec.name, peak(&out));
            rig.runner.reset();
            assert_eq!(peak(&rig.render(BLOCK, &[])?), 0.0, "{}", spec.name);
        }
    }
    Ok(())
}

#[test]
fn test_curve_drawn_while_a_note_plays_takes_effect_without_a_jump() -> TestResult {
    let mut rig = plain(&[])?;
    // Past the 0.2 s decay to the sustain.
    let held = rig.render(12_288, &[(0, on(60, 100)?)])?;
    // The sustain lowered by 24 dB while the note holds: the voice keeps playing, at once at
    // the new level, and nothing allocates (every block runs inside the guard).
    rig.draw("synth", &[("amp envelope", amp(0.001, -24.0, 0.05))])?;
    let quieter = rig.render(4_096, &[])?;
    assert!(rms(&quieter) > 0.0, "the voice stopped");
    let ratio = rms(&quieter[1_024..]) / rms(&held[10_240..]);
    assert!((ratio - dsp::db_to_gain(-24.0)).abs() < 0.01, "{ratio}");
    // Released after the change: it falls silent over the new release.
    let out = rig.render(9_600, &[(0, off(60)?)])?;
    assert!(peak(&out[4_800..]) < 1e-4);
    Ok(())
}

#[test]
fn test_filter_order_change_takes_effect_from_rest() -> TestResult {
    let mut rig = plain(&[])?;
    let order = rig.parameter("filter order")?;
    // Stopped-only: the UI changes it only while stopped, but a held note may still sound.
    for value in [4.0, 1.0, 3.0, 2.0] {
        order.set(value);
        let out = rig.render(2_048, &[(0, on(60, 100)?)])?;
        assert!(out.iter().all(|s| s.is_finite()), "order {value}");
        assert!(rms(&out[1_024..]) > 0.01, "order {value}: silent");
    }
    Ok(())
}

#[test]
fn test_parameters_change_while_playing_without_a_jump() -> TestResult {
    let mut rig = Rig::new(&[("gain", -6.0)])?;
    rig.render(4_096, &[(0, on(60, 100)?)])?;
    let before = rig.render(1_024, &[])?;
    rig.parameter("cutoff")?.set(300.0);
    rig.parameter("gain")?.set(-30.0);
    let after = rig.render(2_048, &[])?;
    // Over the 10 ms ramp no step is larger than the steady note's own largest.
    let largest = |s: &[f32]| {
        s.windows(2)
            .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()))
    };
    let edge = largest(&[&before[1_023..], &after[..480]].concat());
    let typical = largest(&before);
    assert!(
        edge <= typical + 1e-4,
        "step {edge} while ramping, {typical} steady"
    );
    assert!(rms(&after[1_024..]) < 0.25 * rms(&before));
    Ok(())
}

/// The synth's default values with each `(name, value)` of `settings` set, in declaration order.
fn values(settings: &[(&str, f32)]) -> Result<Vec<f32>, Box<dyn StdError>> {
    values_of("synth", settings)
}

/// Instrument kind `kind`'s default values with each `(name, value)` of `settings` set, in
/// declaration order.
fn values_of(kind: &str, settings: &[(&str, f32)]) -> Result<Vec<f32>, Box<dyn StdError>> {
    Ok(parameter_infos(kind)
        .ok_or("no such instrument")?
        .iter()
        .map(|info| {
            settings
                .iter()
                .find(|(n, _)| *n == info.name)
                .map_or(info.default, |&(_, v)| v)
        })
        .collect())
}

#[test]
fn test_render_matches_the_live_synth() -> TestResult {
    // The LFO on the cutoff, a pulse and the 24 dB order, drawn envelopes, and settings the
    // preview ignores.
    let settings = [
        ("lfo depth", 0.5),
        ("lfo destination", 1.0),
        ("lfo shape", 5.0),
        ("osc 1 wave", 1.0),
        ("filter order", 4.0),
        ("voices", 3.0),
        ("amp velocity", 0.2),
    ];
    let drawn = [
        ("amp envelope", amp(0.005, -6.0, 0.1)),
        (
            "filter envelope",
            InstrumentCurve::lines(&[(0.0, 0.0), (0.05, 1.0), (0.3, 0.2), (0.4, 0.0)], Some(2)),
        ),
    ];
    let curve = note_curve("synth", &values(&settings)?, &map(&drawn), RATE).ok_or("no curve")?;
    let note = curve.render();
    let samples = note.samples();
    // Under a second at 48 kHz.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gate_off = (curve.gate_off() * RATE as f32).round() as usize;
    let mut rig = Rig::drawn("synth", &settings, &drawn)?;
    let frames = samples.len().div_ceil(BLOCK) * BLOCK;
    let out = rig.render(frames, &[(0, on(69, 127)?), (gate_off, off(69)?)])?;
    assert!(peak(samples) > 0.01);
    assert_eq!(&out[..samples.len()], samples);
    Ok(())
}

#[test]
fn test_render_leaves_a_live_synth_unchanged() -> TestResult {
    let (mut with, mut without) = (plain(&[])?, plain(&[])?);
    let events = [(0, on(60, 100)?)];
    assert_eq!(
        with.render(1_024, &events)?,
        without.render(1_024, &events)?
    );
    let curve = note_curve("synth", &values(PLAIN)?, &map(&plain_amp()), RATE).ok_or("no curve")?;
    let _note = curve.render();
    assert_eq!(with.render(1_024, &[])?, without.render(1_024, &[])?);
    Ok(())
}

/// The FNV-1a hash of `signal`'s bits.
fn fnv(signal: &[f32]) -> u64 {
    signal.iter().fold(0xCBF2_9CE4_8422_2325, |hash, s| {
        s.to_bits().to_le_bytes().iter().fold(hash, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
        })
    })
}

/// A busy polyphonic passage: more notes than voices so some are stolen, the pedal, a bend and
/// the LFO on, from a synth with `settings` and the curves `drawn`; the hash of what it plays.
fn passage_hash(
    settings: &[(&str, f32)],
    drawn: &[(&str, InstrumentCurve)],
) -> Result<u64, Box<dyn StdError>> {
    let base = [
        ("voices", 4.0),
        ("lfo depth", 0.3),
        ("lfo destination", 1.0),
    ];
    let mut curves = vec![("amp envelope", amp(0.005, -1.94, 0.2))];
    curves.extend(drawn.iter().cloned());
    let mut rig = Rig::drawn("synth", &[&base[..], settings].concat(), &curves)?;
    let pedal = |value| Message::control_change(0, 64, value).ok_or("bad pedal");
    let bend = Message::pitch_bend(0, 12_000).ok_or("bad bend")?;
    let mut events = Vec::new();
    for k in 0..7_u8 {
        let at = usize::from(k) * 1_000;
        events.push((at, on(48 + 5 * k, 40 + 12 * k)?));
        if k % 2 == 0 {
            events.push((at + 700, off(48 + 5 * k)?));
        }
    }
    events.extend([
        (2_500, pedal(127)?),
        (4_200, bend),
        (6_100, pedal(0)?),
        (8_000, off(53)?),
        (8_000, off(63)?),
        (8_000, off(73)?),
    ]);
    events.sort_by_key(|&(at, _)| at);
    Ok(fnv(&rig.render(24 * 1_024, &events)?))
}

/// What [`passage_hash`] gave with no noise chain sounding, once envelopes were drawn
/// (ADR-0182), in a debug build on macOS (the CI platform) with the pinned toolchain.
/// Optimisation, the toolchain and the system's maths functions change the float bits, so a release
/// build and other systems skip the comparison.
#[cfg(target_os = "macos")]
const PASSAGE_HASH: u64 = 6_423_514_124_176_779_204;

#[test]
#[cfg(target_os = "macos")]
#[cfg_attr(not(debug_assertions), ignore = "the hash is of a debug build")]
fn test_passage_plays_as_before() -> TestResult {
    assert_eq!(passage_hash(&[], &[])?, PASSAGE_HASH);
    Ok(())
}

/// Every noise parameter off its default except the level.
const NOISE_MOVED: &[(&str, f32)] = &[
    ("noise type", 2.0),
    ("noise filter octave", 2.0),
    ("noise filter gain", -6.0),
    ("noise filter q", 4.0),
    ("noise filter envelope amount", 3.0),
    ("noise amp velocity", 0.0),
    ("noise lfo rate", 9.0),
    ("noise lfo shape", 5.0),
    ("noise lfo destination", 2.0),
    ("noise lfo depth", 1.0),
];

#[test]
fn test_noise_at_level_zero_plays_as_before_whatever_its_settings() -> TestResult {
    let plain = passage_hash(&[], &[])?;
    assert_eq!(passage_hash(NOISE_MOVED, &noise_drawn())?, plain);
    assert_ne!(
        passage_hash(
            &[NOISE_MOVED, &[("noise level", 0.5)]].concat(),
            &noise_drawn()
        )?,
        plain
    );
    Ok(())
}

/// Both noise envelopes off their defaults.
fn noise_drawn() -> Vec<(&'static str, InstrumentCurve)> {
    vec![
        (
            "noise filter envelope",
            InstrumentCurve::lines(&[(0.0, 0.0), (0.1, 1.0), (0.4, 0.3), (2.4, 0.0)], Some(2)),
        ),
        ("noise amp envelope", amp(0.05, -6.0, 5.0)),
    ]
}

#[test]
fn test_noise_outlasts_the_amp_envelope_then_falls_silent() -> TestResult {
    // The oscillators silent: only the noise sounds, released over 0.5 s against the amp's 50 ms.
    let noise = |level| {
        let mut drawn = plain_amp();
        drawn.push(("noise amp envelope", amp(0.005, -1.94, 0.5)));
        Rig::drawn(
            "synth",
            &[
                PLAIN,
                &[
                    ("osc 1 level", 0.0),
                    ("noise level", level),
                    ("voices", 1.0),
                ],
            ]
            .concat(),
            &drawn,
        )
    };
    let mut rig = noise(1.0)?;
    let out = rig.render(4_096 + 48_000, &[(0, on(60, 100)?), (4_096, off(60)?)])?;
    assert!(
        rms(&out[1_024..4_096]) > 0.05,
        "{}",
        rms(&out[1_024..4_096])
    );
    // 200 ms after the note-off the amp envelope has long ended; the voice still plays noise.
    let late = 4_096 + 9_600;
    assert!(rms(&out[late..late + 1_024]) > 1e-3, "voice freed early");
    let after = rig.render(48_000, &[])?;
    assert!(peak(&after[24_000..]) < 1e-4, "{}", peak(&after[24_000..]));
    // At level 0 nothing sounds at all.
    let mut quiet = noise(0.0)?;
    let out = quiet.render(8_192, &[(0, on(60, 100)?), (4_096, off(60)?)])?;
    assert_eq!(peak(&out), 0.0);
    Ok(())
}

#[test]
fn test_render_matches_the_live_synth_with_noise() -> TestResult {
    let settings = [
        ("noise level", 0.7),
        ("noise type", 1.0),
        ("noise filter envelope amount", 2.0),
        ("noise lfo depth", 0.5),
        ("noise lfo shape", 5.0),
        ("noise lfo destination", 1.0),
        ("voices", 3.0),
        ("noise amp velocity", 0.2),
    ];
    let drawn = [("noise amp envelope", amp(0.005, -1.94, 0.3))];
    let curve = note_curve("synth", &values(&settings)?, &map(&drawn), RATE).ok_or("no curve")?;
    let note = curve.render();
    let samples = note.samples();
    // Under a second at 48 kHz.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gate_off = (curve.gate_off() * RATE as f32).round() as usize;
    let mut rig = Rig::drawn("synth", &settings, &drawn)?;
    let frames = samples.len().div_ceil(BLOCK) * BLOCK;
    let out = rig.render(frames, &[(0, on(69, 127)?), (gate_off, off(69)?)])?;
    assert!(peak(samples) > 0.01);
    assert_eq!(&out[..samples.len()], samples);
    Ok(())
}

/// A plain FM patch: algorithm 32 with operator 1 alone at 0 dB, and 0 dB gain; with
/// [`fm_flat`], every operator's envelope flat and released over 50 ms.
const FM_PLAIN: &[(&str, f32)] = &[
    ("algorithm", 31.0),
    ("op 2 level", -96.0),
    ("op 3 level", -96.0),
    ("op 4 level", -96.0),
    ("op 5 level", -96.0),
    ("op 6 level", -96.0),
    ("gain", 0.0),
];

/// Every operator's envelope up in 1 ms, held at 0 dB, released over 50 ms.
fn fm_flat() -> Vec<(&'static str, InstrumentCurve)> {
    let flat = InstrumentCurve::lines(
        &[(0.0, -96.0), (0.001, 0.0), (0.002, 0.0), (0.052, -96.0)],
        Some(2),
    );
    [
        "op 1 envelope",
        "op 2 envelope",
        "op 3 envelope",
        "op 4 envelope",
        "op 5 envelope",
        "op 6 envelope",
    ]
    .into_iter()
    .map(|name| (name, flat.clone()))
    .collect()
}

#[test]
fn test_fm_note_on_off_and_a_parameter_change_mid_block() -> TestResult {
    let mut rig = Rig::drawn("fm", FM_PLAIN, &fm_flat())?;
    let at = 300;
    let out = rig.render(4 * BLOCK, &[(at, on(69, 127)?)])?;
    assert!(out[..at].iter().all(|&s| s == 0.0), "sound before the note");
    assert!(peak(&out[at..]) > 0.9, "no sound after the note");
    let held = rig.render(4_096, &[])?;
    assert!(
        (frequency(&held) - 440.0).abs() < 1.0,
        "{}",
        frequency(&held)
    );
    // A modulator raised while the note holds: brighter, no step past full scale.
    rig.parameter("op 2 level")?.set(-6.0);
    rig.parameter("algorithm")?.set(0.0);
    let changed = rig.render(2_048, &[(64, on(64, 90)?)])?;
    assert!(changed.iter().all(|s| s.is_finite() && s.abs() <= 3.0));
    let out = rig.render(24_000, &[(0, off(69)?), (0, off(64)?)])?;
    assert!(
        peak(&out[out.len() - 1_024..]) == 0.0,
        "still sounding after release"
    );
    Ok(())
}

#[test]
fn test_fm_seventeenth_note_steals_and_reset_silences() -> TestResult {
    let mut rig = Rig::drawn("fm", &[FM_PLAIN, &[("voices", 16.0)]].concat(), &fm_flat())?;
    let notes: Result<Vec<_>, _> = (0..17)
        .map(|i| on(40 + i, 100).map(|m| (i as usize * 64, m)))
        .collect();
    let out = rig.render(4_096, &notes?)?;
    assert!(out.iter().all(|s| s.is_finite()));
    rig.runner.reset();
    assert_eq!(peak(&rig.render(BLOCK, &[])?), 0.0);
    Ok(())
}

#[test]
fn test_fm_every_parameter_at_its_limits_plays_finite_bounded_audio() -> TestResult {
    every_parameter_at_its_limits("fm")
}

#[test]
fn test_fm_every_curve_at_its_extremes_plays_finite_bounded_audio() -> TestResult {
    every_curve_at_its_extremes("fm")
}

#[test]
fn test_fm_render_matches_the_live_synth() -> TestResult {
    // The LFO on pitch and amplitude with a delay, feedback, a fixed operator, key scaling and
    // settings the preview ignores.
    let settings = [
        ("lfo pitch depth", 0.3),
        ("lfo amp depth", 0.5),
        ("lfo delay", 0.2),
        ("op 1 amp mod", 1.0),
        ("feedback", 0.7),
        ("op 6 level", -10.0),
        ("op 4 mode", 1.0),
        ("voices", 3.0),
        ("op 1 velocity", 0.2),
    ];
    let drawn = [
        (
            "op 2 key level",
            InstrumentCurve::lines(&[(0.0, -24.0), (60.0, 0.0), (127.0, 0.0)], None),
        ),
        (
            "op 1 key rate",
            InstrumentCurve::lines(&[(0.0, -1.25), (127.0, 1.4)], None),
        ),
        (
            "pitch envelope",
            InstrumentCurve::lines(&[(0.0, 2.0), (0.05, 0.0), (0.1, 0.0)], Some(1)),
        ),
    ];
    let curve =
        note_curve("fm", &values_of("fm", &settings)?, &map(&drawn), RATE).ok_or("no curve")?;
    let note = curve.render();
    let samples = note.samples();
    // Under ten seconds at 48 kHz.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let gate_off = (curve.gate_off() * RATE as f32).round() as usize;
    let mut rig = Rig::drawn("fm", &settings, &drawn)?;
    let frames = samples.len().div_ceil(BLOCK) * BLOCK;
    let out = rig.render(frames, &[(0, on(69, 127)?), (gate_off, off(69)?)])?;
    assert!(peak(samples) > 0.01);
    assert_eq!(&out[..samples.len()], samples);
    Ok(())
}
