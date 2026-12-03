//! Decaying tails end in silence, not in the subnormal floats, which x86-64 processors compute with
//! slowly (`docs/architecture/engine.md` "Subnormal floats"): every effect and a feedback loop are
//! run until they are silent.
//!
//! The ignored tests time it: every effect and instrument, a feedback loop, clip playback and a
//! heavy project, with their state decaying and with subnormal input, against the same rig playing
//! a signal. Timings are only printed, never asserted on. Print them with:
//!
//! ```text
//! cargo test --release -p engine_bridge --test subnormals -- --ignored --nocapture --test-threads 1
//! ```
//!
//! A tail from full scale takes from seconds to minutes to reach the subnormals, so a tail here
//! starts from a signal already close to them: every effect but the amplifier and the dynamics
//! gain is linear, so the tail is the same one, entered later.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fs::File;
use std::hint::black_box;
use std::time::Instant;

use audio_buffers::Layout;
use audio_effects::{Bus, EFFECTS, Mixer, effect, parameter_name, presets};
use audio_engine::{ChannelClip, ClipAudio, TrackRenderer};
use engine_bridge::{Samples, render_graph};
use instruments::instrument;
use project_model::{
    AudioFile, Endpoint, NodeKind, SAMPLER_KIND, SampleZone, Session, Source, ZoneMode,
};
use signal_graph::{Config, Event, Graph, Message, Node, NodeId, Runner};
use wav_files::{Channels, SampleFormat, Spec, WavWriter};

type TestResult = Result<(), Box<dyn StdError>>;

/// Parameter names and the values they are set to.
type Settings = &'static [(&'static str, f32)];

/// Makes a rig.
type Build = fn() -> Result<Rig, Box<dyn StdError>>;

const RATE: u32 = 48_000;

/// The WASAPI shared-mode period at 48 kHz: 10 ms.
const BLOCK: usize = 480;

/// Blocks timed together: 100 ms.
const CHUNK: usize = 10;

/// How many times each rig is run; each chunk keeps its fastest run, which drops what other
/// programs on the machine cost.
const REPEATS: usize = 5;

/// A level whose tail soon enters the subnormals, whose largest is about 1.2e-38.
const NEAR_SUBNORMAL: f32 = 1e-36;

/// A level at which the signal is itself subnormal, as an imported 32-bit float WAV can be.
const SUBNORMAL: f32 = 1e-40;

/// A deterministic noise in −0.5..0.5.
fn noise(frame: usize) -> f32 {
    let x = (frame as u32).wrapping_mul(2_654_435_761).rotate_left(13) ^ 0x9E37_79B9;
    (x as f32 / u32::MAX as f32) - 0.5
}

/// A committed graph with its audio and event sources, and a stereo sink.
struct Rig {
    /// Kept while the runner runs.
    _graph: Graph,
    runner: Runner,
    sources: Vec<NodeId>,
    event_sources: Vec<NodeId>,
    sink: NodeId,
    frame: usize,
}

impl Rig {
    /// One block of noise at `level` from every source, with `events` at its start.
    fn block(&mut self, level: f32, events: &[Message]) -> TestResult {
        self.runner.begin_block(BLOCK)?;
        for &id in &self.sources {
            let source = self.runner.source_mut(id).ok_or("no source")?;
            for channel in 0..source.channels() {
                let samples = source.channel_mut(channel).ok_or("no channel")?;
                for (offset, sample) in samples.iter_mut().enumerate() {
                    *sample = level * noise(self.frame + offset + 7919 * channel);
                }
            }
        }
        for &id in &self.event_sources {
            let buffer = self.runner.event_source_mut(id).ok_or("no event source")?;
            for &message in events {
                buffer.push(Event { frame: 0, message });
            }
        }
        self.frame += BLOCK;
        Ok(())
    }

    /// Runs `chunks` chunks of noise at `level` and returns the time of each, in ns per frame.
    /// Only the graph is timed, not the making of the noise.
    fn time(&mut self, chunks: usize, level: f32) -> Result<Vec<f64>, Box<dyn StdError>> {
        let mut times = Vec::with_capacity(chunks);
        for _ in 0..chunks {
            let mut nanos = 0;
            for _ in 0..CHUNK {
                self.block(level, &[])?;
                let start = Instant::now();
                self.runner.process();
                nanos += start.elapsed().as_nanos();
                black_box(self.runner.sink(self.sink));
            }
            times.push(nanos as f64 / (CHUNK * BLOCK) as f64);
        }
        Ok(times)
    }

    /// Runs one block with `events` at its start, untimed.
    fn send(&mut self, level: f32, events: &[Message]) -> TestResult {
        self.block(level, events)?;
        self.runner.process();
        Ok(())
    }
}

/// `node` with each `(name, value)` set.
fn with(
    node: Option<Box<dyn Node>>,
    settings: &[(&str, f32)],
) -> Result<Box<dyn Node>, Box<dyn StdError>> {
    let node = node.ok_or("no such node")?;
    for &(name, value) in settings {
        node.parameters()
            .iter()
            .find(|p| p.info().name == name)
            .ok_or_else(|| format!("no parameter {name}"))?
            .set(value);
    }
    Ok(node)
}

/// A stereo source through `node` to a stereo sink.
fn through(node: Box<dyn Node>) -> Result<Rig, Box<dyn StdError>> {
    let (mut graph, runner) = Graph::new(Config::new(RATE, BLOCK))?;
    let node = graph.add_node(node);
    let source = graph.add_source(Layout::Stereo);
    let sink = graph.add_sink(Layout::Stereo);
    graph.connect(source, 0, node, 0)?;
    graph.connect(node, 0, sink, 0)?;
    graph.commit()?;
    Ok(Rig {
        _graph: graph,
        runner,
        sources: vec![source],
        event_sources: Vec::new(),
        sink,
        frame: 0,
    })
}

/// An event source into `node` to a stereo sink.
fn played(node: Box<dyn Node>) -> Result<Rig, Box<dyn StdError>> {
    let (mut graph, runner) = Graph::new(Config::new(RATE, BLOCK))?;
    let node = graph.add_node(node);
    let source = graph.add_event_source();
    let sink = graph.add_sink(Layout::Stereo);
    graph.connect(source, 0, node, 0)?;
    graph.connect(node, 0, sink, 0)?;
    graph.commit()?;
    Ok(Rig {
        _graph: graph,
        runner,
        sources: Vec::new(),
        event_sources: vec![source],
        sink,
        frame: 0,
    })
}

/// A patched feedback loop: a bus, a 10 ms feedback delay, and a mixer channel at −6 dB back into
/// the bus.
fn feedback_loop() -> Result<Rig, Box<dyn StdError>> {
    let (mut graph, runner) = Graph::new(Config::new(RATE, BLOCK))?;
    let source = graph.add_source(Layout::Stereo);
    let bus = graph.add_node(Box::new(Bus::new(Layout::Stereo)));
    let delay = graph.add_feedback_delay(Layout::Stereo, 0.01)?;
    let gain = parameter_name(0, audio_effects::Control::Gain);
    let mixer = graph.add_node(with(Some(Box::new(Mixer::new(1)?)), &[(&gain, -6.0)])?);
    let sink = graph.add_sink(Layout::Stereo);
    graph.connect(source, 0, bus, 0)?;
    graph.connect(bus, 0, delay, 0)?;
    graph.connect(delay, 0, mixer, 0)?;
    graph.connect(mixer, 0, bus, 0)?;
    graph.connect(bus, 0, sink, 0)?;
    graph.commit()?;
    Ok(Rig {
        _graph: graph,
        runner,
        sources: vec![source],
        event_sources: Vec::new(),
        sink,
        frame: 0,
    })
}

/// An equaliser with every stage on, its low bands narrow so they ring long.
const FULL_EQ: Settings = &[
    ("high-pass enabled", 1.0),
    ("high-pass cutoff", 30.0),
    ("high-pass order", 4.0),
    ("band 1 enabled", 1.0),
    ("band 1 gain", 6.0),
    ("band 2 enabled", 1.0),
    ("band 2 gain", -6.0),
    ("band 3 enabled", 1.0),
    ("band 3 gain", 3.0),
    ("band 4 enabled", 1.0),
    ("band 4 gain", -3.0),
    ("low-pass enabled", 1.0),
    ("low-pass order", 4.0),
];

/// A heavy project: 32 stereo tracks, each through a full equaliser and a compressor into one
/// mixer, with a room, a plate, a delay, a chorus, a flanger and an amplifier after it in
/// parallel.
fn heavy_project() -> Result<Rig, Box<dyn StdError>> {
    const TRACKS: usize = 32;
    let (mut graph, runner) = Graph::new(Config::new(RATE, BLOCK))?;
    let mixer = graph.add_node(Box::new(Mixer::new(TRACKS)?));
    let mut sources = Vec::new();
    for track in 0..TRACKS {
        let source = graph.add_source(Layout::Stereo);
        let eq = graph.add_node(with(effect("parametric-eq"), FULL_EQ)?);
        let dynamics = graph.add_node(with(effect("dynamics"), &[])?);
        graph.connect(source, 0, eq, 0)?;
        graph.connect(eq, 0, dynamics, 0)?;
        graph.connect(dynamics, 0, mixer, track)?;
        sources.push(source);
    }
    let sink = graph.add_sink(Layout::Stereo);
    graph.connect(mixer, 0, sink, 0)?;
    for (kind, settings) in [
        ("reverb", &[][..]),
        ("reverb", &[("algorithm", 1.0)]),
        ("delay", &[("time", 100.0), ("low-pass enabled", 1.0)]),
        ("chorus", &[]),
        ("flanger", &[]),
        ("amplifier", &[("oversampling", 1.0)]),
    ] {
        let node = graph.add_node(with(effect(kind), settings)?);
        graph.connect(mixer, 0, node, 0)?;
        graph.connect(node, 0, sink, 0)?;
    }
    graph.commit()?;
    Ok(Rig {
        _graph: graph,
        runner,
        sources,
        event_sources: Vec::new(),
        sink,
        frame: 0,
    })
}

fn median(times: &[f64]) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Keeps the faster of each pair of chunks.
fn keep_fastest(best: &mut Vec<f64>, run: Vec<f64>) {
    if best.is_empty() {
        *best = run;
    } else {
        best.iter_mut().zip(run).for_each(|(b, r)| *b = b.min(r));
    }
}

/// The chunks of one case, each the fastest of [`REPEATS`] runs.
#[derive(Default)]
struct Timings {
    signal: Vec<f64>,
    zeros: Vec<f64>,
    tail: Vec<f64>,
    subnormal: Vec<f64>,
}

impl Timings {
    /// Prints one row: ns per frame with a signal, and every other state against that. The tail is
    /// given at its slowest chunk and at its last.
    fn print(&self, label: &str) {
        let signal = median(&self.signal);
        let ratio = |ns: f64| {
            if ns.is_nan() {
                "-".to_owned()
            } else {
                format!("{:.2}", ns / signal)
            }
        };
        println!(
            "| {label} | {signal:.1} | {} | {} | {} | {} |",
            ratio(median(&self.zeros)),
            ratio(self.tail.iter().copied().fold(f64::NAN, f64::max)),
            ratio(self.tail.last().copied().unwrap_or(f64::NAN)),
            ratio(median(&self.subnormal)),
        );
    }
}

fn print_header(title: &str) {
    println!("\n{title} ({BLOCK} frames at {RATE} Hz; ratios are to the signal's time)");
    println!("| rig | signal, ns/frame | zeros | tail, slowest | tail, last | subnormal input |");
    println!("|---|---|---|---|---|---|");
}

/// Times the rig `build` makes with a signal, with zeros from rest, with `tail_seconds` of silence
/// after noise at `near`, and with subnormal noise.
fn time_audio(
    build: &dyn Fn() -> Result<Rig, Box<dyn StdError>>,
    near: f32,
    tail_seconds: usize,
) -> Result<Timings, Box<dyn StdError>> {
    let mut timings = Timings::default();
    for _ in 0..REPEATS {
        keep_fastest(&mut timings.signal, build()?.time(10, 1.0)?);
        keep_fastest(&mut timings.zeros, build()?.time(10, 0.0)?);
        let mut rig = build()?;
        rig.time(5, near)?;
        keep_fastest(&mut timings.tail, rig.time(10 * tail_seconds, 0.0)?);
        let mut rig = build()?;
        rig.time(5, SUBNORMAL)?;
        keep_fastest(&mut timings.subnormal, rig.time(10, SUBNORMAL)?);
    }
    Ok(timings)
}

/// The output of the next block of noise at `level`: its loudest sample, or an error for a
/// subnormal one.
fn loudest(rig: &mut Rig, level: f32) -> Result<f32, Box<dyn StdError>> {
    rig.send(level, &[])?;
    let sink = rig.runner.sink(rig.sink).ok_or("no sink")?;
    let mut loudest = 0.0_f32;
    for channel in 0..2 {
        for &sample in sink.channel(channel).ok_or("no channel")? {
            if sample.is_subnormal() {
                return Err(format!("a subnormal sample, {sample:e}").into());
            }
            loudest = loudest.max(sample.abs());
        }
    }
    Ok(loudest)
}

#[test]
fn test_tails_end_in_silence_without_a_subnormal_sample() -> TestResult {
    let blocks = |seconds: usize| seconds * RATE as usize / BLOCK;
    let run = |mut rig: Rig| -> TestResult {
        for _ in 0..10 {
            loudest(&mut rig, 1e-27)?;
        }
        // Silent for a second, so no echo is still to come.
        let mut silent = 0;
        for _ in 0..blocks(30) {
            silent = if loudest(&mut rig, 0.0)? == 0.0 {
                silent + 1
            } else {
                0
            };
            if silent == blocks(1) {
                return Ok(());
            }
        }
        Err("still sounding after 30 seconds".into())
    };
    for (label, kind, settings) in effect_cases() {
        run(through(with(effect(kind), settings)?)?).map_err(|e| format!("{label}: {e}"))?;
    }
    run(feedback_loop()?).map_err(|e| format!("feedback loop: {e}"))?;
    Ok(())
}

#[test]
fn test_subnormal_input_is_silence() -> TestResult {
    for (label, kind, settings) in effect_cases() {
        let mut rig = through(with(effect(kind), settings)?)?;
        for _ in 0..20 {
            assert_eq!(loudest(&mut rig, SUBNORMAL)?, 0.0, "{label}");
        }
    }
    Ok(())
}

/// Every effect at its defaults, at each preset, and at more values whose tails differ: a label,
/// the effect's kind and its settings.
fn effect_cases() -> Vec<(String, &'static str, Settings)> {
    let mut cases: Vec<(String, &str, Settings)> = Vec::new();
    for kind in EFFECTS {
        cases.push((kind.name.to_owned(), kind.id, &[]));
        for preset in presets(kind.id).filter(|p| !p.values.is_empty()) {
            let label = format!("{}: {}", kind.name, preset.name);
            cases.push((label, kind.id, preset.values));
        }
    }
    let more: [(&str, &str, Settings); 8] = [
        ("Equalizer: every stage", "parametric-eq", FULL_EQ),
        ("Reverb: plate", "reverb", &[("algorithm", 1.0)]),
        ("Reverb: room, 0.2 s", "reverb", &[("decay", 0.2)]),
        (
            "Reverb: plate, 0.2 s",
            "reverb",
            &[("algorithm", 1.0), ("decay", 0.2)],
        ),
        ("Delay: 10 ms", "delay", &[("time", 10.0)]),
        (
            "Delay: 10 ms, low-pass",
            "delay",
            &[
                ("time", 10.0),
                ("feedback", 80.0),
                ("low-pass enabled", 1.0),
                ("low-pass", 2_000.0),
            ],
        ),
        (
            "Dynamics: expander, RMS",
            "dynamics",
            &[("ratio below", 2.0), ("detector", 1.0)],
        ),
        (
            "Amplifier: hard, 4x",
            "amplifier",
            &[("drive", 12.0), ("oversampling", 2.0)],
        ),
    ];
    cases.extend(
        more.into_iter()
            .map(|(label, kind, settings)| (label.to_owned(), kind, settings)),
    );
    cases
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_effects() -> TestResult {
    print_header("Effects");
    for (label, kind, settings) in effect_cases() {
        // An RMS detector holds the square of its input.
        let rms = settings.contains(&("detector", 1.0));
        let near = if rms { 1e-18 } else { NEAR_SUBNORMAL };
        time_audio(&|| through(with(effect(kind), settings)?), near, 10)?.print(&label);
    }
    time_audio(&feedback_loop, NEAR_SUBNORMAL, 10)?.print("Patched feedback loop, 10 ms, -6 dB");
    Ok(())
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_dynamics_below_the_threshold() -> TestResult {
    // Below its threshold an expander works out a gain that above it is always 0 dB, so silence is
    // compared with a signal that is also below.
    print_header("Expander and gate, against a signal at -86 dBFS");
    for preset in presets("dynamics").filter(|p| ["Expander", "Gate"].contains(&p.name)) {
        let mut timings = Timings::default();
        for _ in 0..REPEATS {
            let build = || through(with(effect(preset.kind), preset.values)?);
            keep_fastest(&mut timings.signal, build()?.time(10, 1e-4)?);
            keep_fastest(&mut timings.zeros, build()?.time(10, 0.0)?);
        }
        timings.print(preset.name);
    }
    Ok(())
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_tails_from_full_scale() -> TestResult {
    print_header("Tails from full scale, without the shortcut");
    for (label, kind, settings) in [
        ("Reverb: room, 0.2 s", "reverb", &[("decay", 0.2)][..]),
        (
            "Delay: 10 ms, low-pass",
            "delay",
            &[
                ("time", 10.0),
                ("feedback", 80.0),
                ("low-pass enabled", 1.0),
                ("low-pass", 2_000.0),
            ],
        ),
        ("Equalizer: every stage", "parametric-eq", FULL_EQ),
        ("Flanger", "flanger", &[]),
        ("Dynamics", "dynamics", &[]),
    ] {
        time_audio(&|| through(with(effect(kind), settings)?), 1.0, 20)?.print(label);
    }
    Ok(())
}

fn fm() -> Result<Rig, Box<dyn StdError>> {
    played(with(instrument("fm"), &[])?)
}

fn synth() -> Result<Rig, Box<dyn StdError>> {
    played(with(instrument("synth"), &[])?)
}

/// A project's sampler, playing 4 seconds of noise at `level` from a 32-bit float file on every
/// key.
fn sampler_project(level: f32) -> Result<Rig, Box<dyn StdError>> {
    let frames = 4 * RATE as usize;
    let samples: Vec<f32> = (0..frames).map(|i| level * noise(i)).collect();
    let dir = std::env::temp_dir().join(format!("engine-bridge-subnormals-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let spec = Spec {
        channels: Channels::Mono,
        sample_rate: RATE,
        format: SampleFormat::Float32,
    };
    let mut writer = WavWriter::new(File::create(dir.join("noise.wav"))?, spec)?;
    writer.write(&[&samples])?;
    writer.finish()?;
    let mut session = Session::new();
    let keys = session.add_midi_track("keys")?;
    let sampler = session.add_node(NodeKind::Instrument {
        kind: SAMPLER_KIND.to_owned(),
        parameters: BTreeMap::new(),
        zones: vec![SampleZone {
            file: Source::Mono(AudioFile {
                name: "noise.wav".to_owned(),
                frames: frames as u64,
            }),
            low: 0,
            high: 127,
            root: 60,
            mode: ZoneMode::Gated,
            choke: None,
            tune: 0,
        }],
        curves: BTreeMap::new(),
    })?;
    session.connect(Endpoint::Track(keys), 0, Endpoint::Node(sampler), 0)?;
    session.connect(Endpoint::Node(sampler), 0, Endpoint::Output, 0)?;
    let mut files = Samples::new(&dir);
    let rendered = render_graph(session.state(), Config::new(RATE, BLOCK), &mut files)?;
    std::fs::remove_dir_all(&dir)?;
    if let Some(warning) = files.take_warnings().pop() {
        return Err(warning.into());
    }
    Ok(Rig {
        _graph: rendered.graph,
        runner: rendered.runner,
        sources: Vec::new(),
        event_sources: rendered.event_sources.into_values().collect(),
        sink: rendered.output,
        frame: 0,
    })
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_instruments() -> TestResult {
    print_header("Instruments: eight notes held, then released");
    let chord = |velocity| {
        (0..8)
            .map(|i| Message::note_on(0, 40 + 5 * i, velocity))
            .collect::<Option<Vec<_>>>()
            .ok_or("bad note")
    };
    let release = (0..8)
        .map(|i| Message::note_off(0, 40 + 5 * i, 0))
        .collect::<Option<Vec<_>>>()
        .ok_or("bad note")?;
    // Each is compared with a signal of its own, so a ratio shows the slowdown.
    let cases: [(&str, Build, Build); 4] = [
        ("FM Synth", fm, fm),
        ("Subtractive Synth", synth, synth),
        ("Sampler", || sampler_project(1.0), || sampler_project(1.0)),
        (
            "Sampler, subnormal file",
            || sampler_project(1.0),
            || sampler_project(SUBNORMAL),
        ),
    ];
    for (label, signal, build) in cases {
        let mut timings = Timings::default();
        for _ in 0..REPEATS {
            let mut rig = signal()?;
            rig.send(0.0, &chord(100)?)?;
            keep_fastest(&mut timings.signal, rig.time(10, 0.0)?);
            let mut rig = build()?;
            keep_fastest(&mut timings.zeros, rig.time(10, 0.0)?);
            rig.send(0.0, &chord(1)?)?;
            keep_fastest(&mut timings.subnormal, rig.time(10, 0.0)?);
            rig.send(0.0, &release)?;
            keep_fastest(&mut timings.tail, rig.time(50, 0.0)?);
        }
        timings.print(label);
    }
    println!("(\"zeros\" is before any note; \"subnormal input\" is the chord held at velocity 1)");

    print_header("Subtractive Synth: a held chord whose oscillator levels are turned down to 0");
    for order in [1.0, 2.0, 3.0, 4.0] {
        let mut timings = Timings::default();
        for _ in 0..REPEATS {
            let node = with(instrument("synth"), &[("filter order", order)])?;
            let levels: Vec<_> = node
                .parameters()
                .into_iter()
                .filter(|p| p.info().name.starts_with("osc") && p.info().name.ends_with("level"))
                .collect();
            let mut rig = played(node)?;
            rig.send(0.0, &chord(100)?)?;
            keep_fastest(&mut timings.signal, rig.time(10, 0.0)?);
            levels.iter().for_each(|p| p.set(0.0));
            keep_fastest(&mut timings.tail, rig.time(60, 0.0)?);
        }
        timings.print(&format!("filter order {order}"));
    }
    Ok(())
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_heavy_project() -> TestResult {
    print_header("A heavy project: 32 tracks of equaliser and compressor, six effects");
    let timings = time_audio(&heavy_project, NEAR_SUBNORMAL, 12)?;
    timings.print("Heavy project");
    let budget = 1e9 / f64::from(RATE);
    let share = |ns: f64| 100.0 * ns / budget;
    println!(
        "Share of real time: signal {:.1} %, tail at its slowest {:.1} %",
        share(median(&timings.signal)),
        share(timings.tail.iter().copied().fold(f64::NAN, f64::max)),
    );
    Ok(())
}

/// One stored file, held in memory.
struct Stored(Vec<f32>);

impl ClipAudio for Stored {
    fn read(
        &mut self,
        _file: usize,
        frame: u64,
        out: &mut [f32],
    ) -> Result<(), Box<dyn StdError + Send + Sync>> {
        let start = usize::try_from(frame)?;
        let samples = self.0.get(start..start + out.len()).ok_or("past the end")?;
        out.copy_from_slice(samples);
        Ok(())
    }
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn test_time_clip_playback() -> TestResult {
    const FRAMES: usize = RATE as usize;
    // Each file is a channel's 1-second clip at −3 dB, as the reader thread and export render it.
    let time = |level: f32| -> Result<Vec<f64>, Box<dyn StdError>> {
        let mut stored = Stored((0..FRAMES).map(|i| level * noise(i)).collect());
        let clip = ChannelClip {
            file: 0,
            offset: 0,
            length: FRAMES as u64,
            position: 0,
            gain: 0.7,
            fade_in: 0,
            fade_out: 0,
        };
        let mut renderer = TrackRenderer::new(vec![clip], RATE)?;
        let mut out = vec![0.0; FRAMES];
        let start = Instant::now();
        renderer.render(0, &mut out, &mut stored)?;
        let nanos = start.elapsed().as_nanos();
        black_box(&out);
        Ok(vec![nanos as f64 / FRAMES as f64])
    };
    print_header("Clip playback, one channel");
    let mut timings = Timings::default();
    for _ in 0..4 * REPEATS {
        keep_fastest(&mut timings.signal, time(1.0)?);
        keep_fastest(&mut timings.zeros, time(0.0)?);
        keep_fastest(&mut timings.subnormal, time(SUBNORMAL)?);
    }
    timings.print("Clip at -3 dB");
    Ok(())
}
