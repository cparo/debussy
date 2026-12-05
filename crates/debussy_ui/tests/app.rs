//! The interface's update logic with fake services and the real bridge and engine, without a
//! window: gestures and undo steps, mute and solo, transport, undo while playing, zoom and
//! waveform lanes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use audio_analysis::Bucket;
use audio_buffers::Layout;
use audio_effects::Mode;
use audio_engine::{
    Engine, NoteSink, Processor, Streams, TakeInfo, TakeSink, TrackFeeds, TransportState,
};
use debussy_ui::{
    App, ClickPreferences, DeviceChoice, DialogFocus, DialogMessage, ExportKind, ExportOffer,
    ExportSettings, ImportedTrack, Menu, Message, MidiInputChoice, MidiOutRoute, MidiOutputChoice,
    MidiTakeFile, MixerFocus, NewNode, PassMarker, Recovered, RecoveredMidi, RecoveredPass,
    Renaming, SPECTRUM_BANDS, SampleImport, Selection, Services, Spectrum, TakeFiles, TakeStatus,
    Takes,
};
use engine_bridge::{Bridge, Samples};
use midi::{LIVE_QUEUE_CAPACITY, LiveInput, OutProducer};
use platform_interfaces::test_doubles::FakeMidi;
use platform_interfaces::{MidiDevices, MidiDirection, MidiEndpointId, MidiInput};
use project_model::{
    AudioFile, Clip, Endpoint, NodeId, NodeKind, Session, Source, State, TrackId, TrackKind,
};
use signal_graph::{Config, NodeId as GraphNodeId};

/// What the fake services saw.
#[derive(Default)]
struct Calls {
    track_feeds: usize,
    saves: usize,
    /// Whether saving fails.
    save_fails: bool,
    waveform: Vec<(String, u64, u64)>,
    spectrogram: Vec<(String, u64, u64)>,
    samples: Vec<(String, u64, usize)>,
    /// Each export's path and settings.
    exports: Vec<(PathBuf, ExportSettings)>,
    /// How many times Share/Archive… ran.
    archives: usize,
    /// Each sample import asked for: whether it was a kit.
    sample_imports: Vec<bool>,
    /// What the next sample import gives instead of the usual files.
    sample_result: Option<Result<SampleImport, String>>,
    /// Whether the save dialog is cancelled.
    export_cancelled: bool,
    /// Whether MP3 is offered.
    mp3: bool,
    device: Option<String>,
    /// Devices present beyond the two built in, as if plugged in.
    plugged: Vec<DeviceChoice>,
    /// An error stopping the device, reported once.
    audio_error: Option<String>,
    /// Whether the device has gone with the engine's real-time side.
    lost: bool,
    /// The device asked for with each rebuilt engine, and the latest one's real-time side.
    adopted: Vec<Option<String>>,
    processor: Option<Processor>,
    /// Each call to open or close the device's inputs.
    input: Vec<bool>,
    /// Input channels the device has.
    inputs: usize,
    /// The files of each recording pass started.
    started: Vec<Vec<String>>,
    kept: Vec<String>,
    discarded: Vec<String>,
    /// The crash marker: each pass marked, where each began, and how often it was cleared.
    marked: Vec<PassMarker>,
    marked_started: Vec<TakeInfo>,
    marker_clears: usize,
    /// What opening the project found of a pass a crash cut off.
    recovered: Option<Recovered>,
    /// The MIDI endpoints each opened, in order.
    midi_opened: Vec<String>,
    /// The MIDI output routes each sync was given.
    midi_out_syncs: Vec<Vec<MidiOutRoute>>,
    /// MIDI output nodes reported lost.
    midi_out_lost: Vec<NodeId>,
    /// Each MIDI output endpoint's remembered latency.
    midi_out_latency: BTreeMap<String, f32>,
    /// The MIDI endpoints, shared with the fake services.
    midi: FakeMidi,
    /// The click preferences remembered.
    click: ClickPreferences,
    /// How many times they were remembered.
    click_saves: usize,
}

/// What the fake take sinks report when they end.
type Ended = Arc<Mutex<Vec<TakeStatus>>>;

/// A take sink that counts what it is given and reports it finished when it ends.
struct FakeSink {
    take: usize,
    frames: u64,
    ended: Option<Ended>,
}

impl TakeSink for FakeSink {
    fn write(&mut self, samples: &[f32]) -> usize {
        if self.ended.is_some() {
            self.frames += samples.len() as u64;
        }
        samples.len()
    }

    fn end(&mut self) {
        if let Some(ended) = self.ended.take() {
            ended
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(TakeStatus::Finished {
                    take: self.take,
                    frames: self.frames,
                });
        }
    }
}

/// Each MIDI take's messages, by take number.
type Captured = Arc<Mutex<BTreeMap<usize, Vec<(u64, [u8; 3])>>>>;

/// A note sink that keeps what it is given and reports it finished when it ends.
struct FakeNotes {
    take: usize,
    captured: Captured,
    ended: Option<Ended>,
}

impl NoteSink for FakeNotes {
    fn write(&mut self, frame: u64, message: signal_graph::Message) -> bool {
        if self.ended.is_some() {
            let mut bytes = [0; 3];
            for (to, from) in bytes.iter_mut().zip(message.bytes()) {
                *to = *from;
            }
            self.captured
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(self.take)
                .or_default()
                .push((frame, bytes));
        }
        true
    }

    fn end(&mut self, frames: u64) {
        if let Some(ended) = self.ended.take() {
            ended
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(TakeStatus::Finished {
                    take: self.take,
                    frames,
                });
        }
    }
}

struct NoStreams;

impl Streams for NoStreams {
    fn seek(&mut self, _frame: u64) -> Result<(), Box<dyn Error + Send + Sync>> {
        Ok(())
    }
}

struct Fake {
    calls: Rc<RefCell<Calls>>,
    streams: NoStreams,
    ended: Ended,
    captured: Captured,
    midi: FakeMidi,
    midi_open: BTreeMap<TrackId, Box<dyn MidiInput>>,
}

impl Services for Fake {
    fn streams(&mut self) -> &mut dyn Streams {
        &mut self.streams
    }

    fn track_feeds(
        &mut self,
        _state: &State,
        _sources: &BTreeMap<TrackId, GraphNodeId>,
    ) -> Result<Vec<TrackFeeds>, String> {
        self.calls.borrow_mut().track_feeds += 1;
        Ok(Vec::new())
    }

    fn waveform(&mut self, file: &str, start: u64, spc: u64, out: &mut [Bucket]) -> usize {
        self.calls
            .borrow_mut()
            .waveform
            .push((file.to_owned(), start, spc));
        out.fill(Bucket {
            min: -0.5,
            max: 0.5,
            rms: 0.25,
        });
        out.len()
    }

    fn samples(&mut self, file: &str, start: u64, out: &mut [f32]) -> usize {
        self.calls
            .borrow_mut()
            .samples
            .push((file.to_owned(), start, out.len()));
        out.fill(0.5);
        out.len()
    }

    fn spectrogram(&mut self, file: &str, start: u64, spc: u64, out: &mut [Spectrum]) -> usize {
        self.calls
            .borrow_mut()
            .spectrogram
            .push((file.to_owned(), start, spc));
        out.fill([-30.0; SPECTRUM_BANDS]);
        out.len()
    }

    fn save(&mut self, _session: &Session) -> Result<(), String> {
        let mut calls = self.calls.borrow_mut();
        calls.saves += 1;
        if calls.save_fails {
            return Err("disk full".into());
        }
        Ok(())
    }

    fn import_samples(&mut self, kit: bool) -> Result<SampleImport, String> {
        self.calls.borrow_mut().sample_imports.push(kit);
        if let Some(result) = self.calls.borrow_mut().sample_result.take() {
            return result;
        }
        let names: &[&str] = if kit {
            &["Kicks/kick", "snare", "Hats/closed", "Hats/open", "vox"]
        } else {
            &["piano"]
        };
        Ok(SampleImport {
            imported: names
                .iter()
                .map(|name| ImportedTrack {
                    name: (*name).into(),
                    layout: Layout::Mono,
                    source: Source::Mono(AudioFile {
                        name: format!("{}.wav", name.replace('/', "-")),
                        frames: 4800,
                    }),
                    frames: 4800,
                })
                .collect(),
            skipped: if kit {
                vec!["long: a sample can be at most 60 seconds long".into()]
            } else {
                Vec::new()
            },
        })
    }

    fn import(&mut self) -> Result<Vec<ImportedTrack>, String> {
        let file = |name: &str| AudioFile {
            name: name.into(),
            frames: 4800,
        };
        Ok(vec![
            ImportedTrack {
                name: "Keys".into(),
                layout: Layout::Stereo,
                source: Source::Stereo {
                    left: file("keys L.wav"),
                    right: file("keys R.wav"),
                },
                frames: 4800,
            },
            ImportedTrack {
                name: "Bass".into(),
                layout: Layout::Mono,
                source: Source::Mono(file("bass.wav")),
                frames: 4800,
            },
        ])
    }

    fn export_settings(&mut self) -> ExportSettings {
        ExportSettings {
            mono: true,
            ..ExportSettings::default()
        }
    }

    fn export_offer(&mut self) -> ExportOffer {
        ExportOffer {
            flac: true,
            aac_kbps: vec![128, 192, 256],
            mp3: self.calls.borrow().mp3,
            note: None,
        }
    }

    fn archive(&mut self, _session: &Session) -> Result<Option<String>, String> {
        let mut calls = self.calls.borrow_mut();
        calls.archives += 1;
        Ok((!calls.export_cancelled).then(|| "Song.debussy.zip".to_owned()))
    }

    fn pick_export_path(&mut self, settings: &ExportSettings) -> Option<PathBuf> {
        let calls = self.calls.borrow();
        (!calls.export_cancelled)
            .then(|| PathBuf::from(format!("Mix.{}", settings.format.extension())))
    }

    fn export(
        &mut self,
        _state: &State,
        path: &Path,
        settings: &ExportSettings,
    ) -> Result<String, String> {
        self.calls
            .borrow_mut()
            .exports
            .push((path.to_owned(), *settings));
        Ok(path.display().to_string())
    }

    fn devices(&mut self) -> (Vec<DeviceChoice>, Option<String>) {
        let mut choices = vec![
            DeviceChoice {
                id: "a".into(),
                name: "Built-in".into(),
                converts_to: None,
            },
            DeviceChoice {
                id: "b".into(),
                name: "Interface".into(),
                converts_to: None,
            },
        ];
        choices.extend(self.calls.borrow().plugged.iter().cloned());
        (
            choices,
            Some(
                self.calls
                    .borrow()
                    .device
                    .clone()
                    .unwrap_or_else(|| "a".into()),
            ),
        )
    }

    fn audio_error(&mut self) -> Option<String> {
        self.calls.borrow_mut().audio_error.take()
    }

    fn audio_lost(&mut self) -> bool {
        self.calls.borrow().lost
    }

    fn adopt_engine(&mut self, processor: Processor, device: Option<&str>) -> Result<(), String> {
        let mut calls = self.calls.borrow_mut();
        calls.lost = false;
        calls.adopted.push(device.map(str::to_owned));
        calls.processor = Some(processor);
        Ok(())
    }

    fn set_device(&mut self, id: &str) -> Result<(), String> {
        self.calls.borrow_mut().device = Some(id.into());
        Ok(())
    }

    fn set_input(&mut self, input: bool) -> Result<(), String> {
        self.calls.borrow_mut().input.push(input);
        Ok(())
    }

    fn input_channels(&mut self) -> usize {
        let calls = self.calls.borrow();
        if calls.input.last() == Some(&true) {
            calls.inputs
        } else {
            0
        }
    }

    fn device_latency(&mut self) -> u64 {
        LATENCY
    }

    fn midi_latency(&mut self) -> u64 {
        MIDI_LATENCY
    }

    fn midi_inputs(&mut self) -> Vec<MidiInputChoice> {
        self.midi
            .endpoints()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.direction == MidiDirection::Input && e.online)
            .map(|e| MidiInputChoice {
                id: e.id.0,
                name: e.name,
            })
            .collect()
    }

    fn midi_inputs_changed(&mut self) -> bool {
        false
    }

    fn open_midi_input(&mut self, track: TrackId, id: &str) -> Result<LiveInput, String> {
        self.midi_open.remove(&track);
        let (producer, input) = midi::channel(LIVE_QUEUE_CAPACITY).map_err(|e| e.to_string())?;
        let opened = self
            .midi
            .open_input(&MidiEndpointId(id.to_owned()), Box::new(producer))
            .map_err(|e| e.to_string())?;
        self.midi_open.insert(track, opened);
        self.calls.borrow_mut().midi_opened.push(id.to_owned());
        Ok(input)
    }

    fn midi_refusal(&mut self) -> Option<String> {
        let error = self.midi_open.values_mut().find_map(|i| i.take_error());
        error.map(|e| e.to_string())
    }

    fn close_midi_input(&mut self, track: TrackId) {
        self.midi_open.remove(&track);
    }

    fn midi_outputs(&mut self) -> Vec<MidiOutputChoice> {
        self.midi
            .endpoints()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.direction == MidiDirection::Output && e.online)
            .map(|e| MidiOutputChoice {
                id: e.id.0,
                name: e.name,
            })
            .collect()
    }

    fn sync_midi_outputs(&mut self, routes: &[MidiOutRoute]) -> Vec<(GraphNodeId, OutProducer)> {
        let mut calls = self.calls.borrow_mut();
        let new = routes
            .iter()
            .filter(|r| {
                !calls
                    .midi_out_syncs
                    .last()
                    .is_some_and(|last| last.iter().any(|l| l.node == r.node && l.sink == r.sink))
            })
            .filter_map(|r| Some((r.sink, midi::out_channel(16).ok()?.0)))
            .collect();
        calls.midi_out_syncs.push(routes.to_vec());
        new
    }

    fn midi_output_lost(&mut self, node: NodeId) -> bool {
        self.calls.borrow().midi_out_lost.contains(&node)
    }

    fn midi_output_latency(&mut self, port: &str) -> f32 {
        self.calls
            .borrow()
            .midi_out_latency
            .get(port)
            .copied()
            .unwrap_or(0.0)
    }

    fn set_midi_output_latency(&mut self, port: &str, ms: f32) -> Result<(), String> {
        self.calls
            .borrow_mut()
            .midi_out_latency
            .insert(port.to_owned(), ms);
        Ok(())
    }

    fn take_messages(&mut self, take: usize) -> Vec<(u64, [u8; 3])> {
        self.captured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&take)
            .unwrap_or_default()
    }

    fn start_takes(&mut self, tracks: &[(String, usize)], midi: usize) -> Result<Takes, String> {
        let mut take = 0;
        let mut all = Vec::new();
        let takes = tracks
            .iter()
            .map(|(name, channels)| {
                let files: Vec<String> =
                    (0..*channels).map(|c| format!("{name} {c}.wav")).collect();
                all.extend(files.iter().cloned());
                let sinks = files
                    .iter()
                    .map(|_| {
                        take += 1;
                        Box::new(FakeSink {
                            take: take - 1,
                            frames: 0,
                            ended: Some(Arc::clone(&self.ended)),
                        }) as Box<dyn TakeSink>
                    })
                    .collect();
                TakeFiles { files, sinks }
            })
            .collect();
        let midi = (0..midi)
            .map(|i| MidiTakeFile {
                file: format!("take-{i}.midilog"),
                sink: Box::new(FakeNotes {
                    take: take + i,
                    captured: Arc::clone(&self.captured),
                    ended: Some(Arc::clone(&self.ended)),
                }),
            })
            .collect();
        self.calls.borrow_mut().started.push(all);
        Ok(Takes { audio: takes, midi })
    }

    fn take_status(&mut self) -> Vec<TakeStatus> {
        std::mem::take(&mut *self.ended.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn take_overruns(&mut self) -> u64 {
        0
    }

    fn keep_takes(&mut self, files: &[String]) -> Result<(), String> {
        self.calls.borrow_mut().kept.extend_from_slice(files);
        Ok(())
    }

    fn discard_takes(&mut self, files: &[String]) {
        self.calls.borrow_mut().discarded.extend_from_slice(files);
    }

    fn mark_pass(&mut self, marker: &PassMarker) -> Result<(), String> {
        self.calls.borrow_mut().marked.push(marker.clone());
        Ok(())
    }

    fn mark_pass_started(&mut self, info: TakeInfo) -> Result<(), String> {
        self.calls.borrow_mut().marked_started.push(info);
        Ok(())
    }

    fn clear_pass_marker(&mut self) {
        self.calls.borrow_mut().marker_clears += 1;
    }

    fn take_recovered(&mut self) -> Option<Recovered> {
        self.calls.borrow_mut().recovered.take()
    }

    fn click_preferences(&mut self) -> ClickPreferences {
        self.calls.borrow().click
    }

    fn set_click_preferences(&mut self, preferences: ClickPreferences) -> Result<(), String> {
        let mut calls = self.calls.borrow_mut();
        calls.click = preferences;
        calls.click_saves += 1;
        Ok(())
    }
}

/// Like the disk recorder's takes, dropping a sink ends it.
impl Drop for FakeSink {
    fn drop(&mut self) {
        self.end();
    }
}

/// The fake device's input plus output latency.
const LATENCY: u64 = 100;
/// The fake device's output latency plus one block.
const MIDI_LATENCY: u64 = 300;

/// A project with one mono track at frame 4096 for 65536 frames, routed through a 1-channel
/// mixer, and the app over it.
/// The app, the engine's real-time side, what the fake services saw, and the mixer's id.
type Fixture = (App, Processor, Rc<RefCell<Calls>>, NodeId);

fn app() -> Result<Fixture, Box<dyn Error>> {
    app_with_gain(0.0)
}

/// The fixture with the clip at `gain_db`.
fn app_with_gain(gain_db: f32) -> Result<Fixture, Box<dyn Error>> {
    app_with(gain_db, None)
}

/// The fixture with the clip at `gain_db`, opening to find `recovered`.
fn app_with(gain_db: f32, recovered: Option<Recovered>) -> Result<Fixture, Box<dyn Error>> {
    let mut session = Session::new_project();
    let track = session.add_track("Vocal", Layout::Mono)?;
    let file = AudioFile {
        name: "vox.wav".into(),
        frames: 100_000,
    };
    let mut clip = Clip::new(Source::Mono(file), 0, 65_536, 4096);
    clip.gain_db = gain_db;
    session.add_clip(track, clip)?;
    app_over(&session, recovered)
}

/// The app over `session`'s state, as [`app_with`] makes it.
fn app_over(session: &Session, recovered: Option<Recovered>) -> Result<Fixture, Box<dyn Error>> {
    let mixer = session.state().project_mixer().ok_or("no project mixer")?;
    let session = Session::open(session.state().clone(), BTreeMap::new());
    let (bridge, runner) = Bridge::new(session.state(), Config::new(48_000, 512), Samples::none())?;
    let output = bridge.output().ok_or("no output")?;
    let (engine, processor) = Engine::new(runner, output, 48_000)?;
    let calls = Rc::new(RefCell::new(Calls {
        inputs: 2,
        recovered,
        ..Calls::default()
    }));
    let midi = calls.borrow().midi.clone();
    let services = Box::new(Fake {
        calls: Rc::clone(&calls),
        streams: NoStreams,
        ended: Ended::default(),
        captured: Captured::default(),
        midi,
        midi_open: BTreeMap::new(),
    });
    Ok((
        App::new(session, 48_000, bridge, engine, services),
        processor,
        calls,
        mixer,
    ))
}

/// The first mixer channel's gain and mode parameters.
const GAIN: &str = "channel 1 gain";
const MODE: &str = "channel 1 mode";

fn block(processor: &mut Processor) -> Result<(), Box<dyn Error>> {
    let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
    processor.process(&[], 0, 0, &mut l, &mut r)?;
    Ok(())
}

#[test]
fn test_slider_drag_is_live_and_release_records_one_step() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    assert!(!app.session().can_undo());
    for value in [-1.0, -3.0, -7.5] {
        app.update(Message::Dialog(DialogMessage::Slide {
            node: mixer,
            name: GAIN.to_owned(),
            value,
        }));
    }
    // Live in the graph and shown, but not yet an undo step or in the model.
    assert_eq!(
        app.bridge()
            .parameter(mixer, "channel 1 gain")
            .map(|p| p.get()),
        Some(-7.5)
    );
    assert_eq!(app.parameter_value(mixer, GAIN), -7.5);
    assert!(!app.session().can_undo());
    app.update(Message::Dialog(DialogMessage::Release));
    assert!(app.session().can_undo());
    assert_eq!(app.parameter_value(mixer, GAIN), -7.5);
    app.update(Message::Undo);
    assert!(!app.session().can_undo(), "the drag was one step");
    assert_eq!(app.parameter_value(mixer, GAIN), 0.0);
    assert_eq!(
        app.bridge()
            .parameter(mixer, "channel 1 gain")
            .map(|p| p.get()),
        Some(0.0)
    );
    Ok(())
}

#[test]
fn test_mute_and_solo_are_steps() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Dialog(DialogMessage::SetParameter {
        node: mixer,
        name: MODE.to_owned(),
        value: Mode::Mute.value(),
    }));
    assert_eq!(
        Mode::from_value(app.parameter_value(mixer, MODE)),
        Mode::Mute
    );
    app.update(Message::Dialog(DialogMessage::SetParameter {
        node: mixer,
        name: MODE.to_owned(),
        value: Mode::Solo.value(),
    }));
    assert_eq!(
        Mode::from_value(app.parameter_value(mixer, MODE)),
        Mode::Solo
    );
    app.update(Message::Undo);
    assert_eq!(
        Mode::from_value(app.parameter_value(mixer, MODE)),
        Mode::Mute
    );
    Ok(())
}

/// Adds an effect of `kind` from the board's "+", returning its node.
fn add_effect(app: &mut App, kind: &'static str) -> Result<NodeId, Box<dyn Error>> {
    app.update(Message::AddNode(NewNode::Effect(kind)));
    match app.selection() {
        Some(Selection::Node(node)) => Ok(node),
        _ => Err("the new effect is not selected".into()),
    }
}

#[test]
fn test_preset_sets_every_parameter_as_one_step() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let dynamics = add_effect(&mut app, "dynamics")?;
    let matching = |app: &App| {
        let infos = audio_effects::parameter_infos("dynamics").unwrap_or_default();
        audio_effects::matching_preset("dynamics", &infos, |n| app.parameter_value(dynamics, n))
            .map(|p| p.name)
    };
    // A new dynamics node is at its defaults: the Compressor.
    assert_eq!(matching(&app), Some("Compressor"));
    app.update(Message::Dialog(DialogMessage::SetParameter {
        node: dynamics,
        name: "knee".to_owned(),
        value: 2.0,
    }));
    assert_eq!(matching(&app), None);
    app.update(Message::Dialog(DialogMessage::ApplyPreset {
        node: dynamics,
        preset: "Limiter",
    }));
    assert_eq!(matching(&app), Some("Limiter"));
    assert_eq!(app.parameter_value(dynamics, "lookahead"), 5.0);
    // Values the preset leaves alone return to their defaults.
    assert_eq!(app.parameter_value(dynamics, "knee"), 6.0);
    app.update(Message::Undo);
    assert_eq!(matching(&app), None);
    assert_eq!(app.parameter_value(dynamics, "knee"), 2.0);
    // While playing, a preset that would change a stopped-only value is refused; others apply.
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Dialog(DialogMessage::ApplyPreset {
        node: dynamics,
        preset: "Limiter",
    }));
    assert!(app.status().is_some());
    assert_eq!(app.parameter_value(dynamics, "lookahead"), 0.0);
    app.update(Message::Dialog(DialogMessage::ApplyPreset {
        node: dynamics,
        preset: "Gate",
    }));
    assert_eq!(matching(&app), Some("Gate"));
    Ok(())
}

#[test]
fn test_preset_of_another_kind_is_ignored() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let eq = add_effect(&mut app, "parametric-eq")?;
    let revision = app.session().revision();
    app.update(Message::Dialog(DialogMessage::ApplyPreset {
        node: eq,
        preset: "Compressor",
    }));
    assert_eq!(app.session().revision(), revision);
    Ok(())
}

#[test]
fn test_effect_parameters_show_defaults_and_record_changes() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let eq = add_effect(&mut app, "parametric-eq")?;
    let state = app.session().state();
    let node = state.node(eq).ok_or("no node")?;
    assert!(matches!(&node.kind, NodeKind::Effect { kind, .. } if kind == "parametric-eq"));
    // Unset values show the effect's defaults.
    assert_eq!(app.parameter_value(eq, "band 1 frequency"), 100.0);
    assert_eq!(app.parameter_value(eq, "band 4 frequency"), 8_000.0);
    assert_eq!(app.parameter_value(eq, "high-pass cutoff"), 80.0);
    app.update(Message::Dialog(DialogMessage::Slide {
        node: eq,
        name: "band 2 gain".to_owned(),
        value: 4.5,
    }));
    app.update(Message::Dialog(DialogMessage::Release));
    app.update(Message::Dialog(DialogMessage::SetParameter {
        node: eq,
        name: "band 2 enabled".to_owned(),
        value: 1.0,
    }));
    let NodeKind::Effect { parameters, .. } =
        &app.session().state().node(eq).ok_or("no node")?.kind
    else {
        return Err("not an effect".into());
    };
    assert_eq!(parameters.get("band 2 gain"), Some(&4.5));
    assert_eq!(parameters.get("band 2 enabled"), Some(&1.0));
    assert_eq!(
        app.bridge().parameter(eq, "band 2 gain").map(|p| p.get()),
        Some(4.5)
    );
    Ok(())
}

#[test]
fn test_filter_order_changes_only_while_stopped() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let filter = add_effect(&mut app, "parametric-eq")?;
    let order = |value| {
        Message::Dialog(DialogMessage::SetParameter {
            node: filter,
            name: "high-pass order".to_owned(),
            value,
        })
    };
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(order(4.0));
    assert!(app.status().is_some());
    assert_eq!(app.parameter_value(filter, "high-pass order"), 2.0);
    // The cutoff may move while playing.
    app.update(Message::Dialog(DialogMessage::Slide {
        node: filter,
        name: "high-pass cutoff".to_owned(),
        value: 120.0,
    }));
    assert_eq!(app.parameter_value(filter, "high-pass cutoff"), 120.0);
    app.update(Message::Dialog(DialogMessage::Release));
    app.update(Message::Pause);
    block(&mut processor)?;
    app.update(order(4.0));
    assert_eq!(app.parameter_value(filter, "high-pass order"), 4.0);
    Ok(())
}

#[test]
fn test_transport_loads_feeds_once_and_follows_the_engine() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    app.update(Message::Play);
    block(&mut processor)?;
    assert_eq!(app.engine().real_time_state(), TransportState::Playing);
    assert!(app.wants_ticks());
    // Undo is refused while playing.
    app.update(Message::Undo);
    assert!(app.status().is_some());
    app.update(Message::Tick);
    app.update(Message::Pause);
    block(&mut processor)?;
    assert_eq!(app.engine().real_time_state(), TransportState::Paused);
    app.update(Message::Play);
    app.update(Message::Stop);
    block(&mut processor)?;
    assert_eq!(app.engine().real_time_state(), TransportState::Stopped);
    // The clips did not change, so the feeds were made once.
    assert_eq!(calls.borrow().track_feeds, 1);
    // Playback changes nothing to save.
    assert_eq!(calls.borrow().saves, 0);
    Ok(())
}

#[test]
fn test_zoom_and_lanes_follow_the_clips() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    // Eight steps in from 1024 frames per column: the summaries' finest bucket.
    for _ in 0..8 {
        app.update(Message::ZoomIn);
    }
    let last = calls
        .borrow()
        .waveform
        .last()
        .cloned()
        .ok_or("no waveform reads")?;
    assert_eq!(last.2, 64);
    // At 64 frames per column the clip starts at column 64 (frame 4096) and reads from the
    // file's start.
    assert_eq!(last, ("vox.wav".to_owned(), 0, 64));
    for _ in 0..40 {
        app.update(Message::ZoomOut);
    }
    // Zoom out stops at the project: 69 632 frames over 1024 columns.
    let last = calls
        .borrow()
        .waveform
        .last()
        .cloned()
        .ok_or("no waveform reads")?;
    assert_eq!(last.2, 68);
    // Back on the grid, finer than 64 frames per column so the view is short enough to scroll,
    // scrolling forward past the clip's start reads samples from inside the file.
    app.update(Message::ZoomIn);
    app.update(Message::ZoomIn);
    app.update(Message::Pan(0.1));
    let last = calls
        .borrow()
        .samples
        .last()
        .cloned()
        .ok_or("no waveform reads")?;
    assert_eq!(last.0, "vox.wav");
    assert!(last.1 > 0);
    // The view builds.
    let _ = app.view();
    Ok(())
}

#[test]
fn test_import_adds_one_step_per_file_onto_the_mixer() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Import);
    let state = app.session().state();
    assert_eq!(state.tracks.len(), 3);
    // Vocal on channel 1, Keys L/R on 2 and 3, Bass on 4.
    assert!(matches!(
        state.node(mixer).map(|n| &n.kind),
        Some(NodeKind::Mixer { channels: 4, .. })
    ));
    assert_eq!(state.tracks[1].clips.len(), 1);
    app.update(Message::Undo);
    assert_eq!(
        app.session().state().tracks.len(),
        2,
        "each file is one step"
    );
    let _ = app.view();
    Ok(())
}

#[test]
fn test_export_and_device_choice() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    let interface = DeviceChoice {
        id: "b".into(),
        name: "Interface".into(),
        converts_to: None,
    };
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Device(interface.clone()));
    assert_eq!(calls.borrow().device, None, "no switching while playing");
    app.update(Message::Stop);
    block(&mut processor)?;
    app.update(Message::Device(interface));
    assert_eq!(calls.borrow().device.as_deref(), Some("b"));
    Ok(())
}

#[test]
fn test_archive_reports_the_file_and_stays_quiet_when_cancelled() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    app.update(Message::Archive);
    assert_eq!(app.status(), Some("Archived Song.debussy.zip"));
    calls.borrow_mut().export_cancelled = true;
    app.update(Message::Archive);
    assert_eq!(app.status(), None);
    assert_eq!(calls.borrow().archives, 2);
    Ok(())
}

#[test]
fn test_export_dialog_chooses_settings_before_the_save_dialog() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    // Opens on the remembered settings (mono here); nothing is exported until Export….
    app.update(Message::Export);
    let remembered = ExportSettings {
        mono: true,
        ..ExportSettings::default()
    };
    let mp3 = ExportSettings {
        format: ExportKind::Mp3,
        mp3_kbps: 128,
        ..remembered
    };
    // Without LAME, MP3 cannot be chosen (its bit rate is kept for later).
    app.update(Message::ExportSettings(mp3));
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert_eq!(
        calls.borrow().exports,
        vec![(
            PathBuf::from("Mix.wav"),
            ExportSettings {
                mp3_kbps: 128,
                ..remembered
            }
        )]
    );
    assert_eq!(app.status(), Some("Exported Mix.wav"));
    // With it, MP3 at 128 kbit/s; the next dialog opens on those settings.
    calls.borrow_mut().mp3 = true;
    app.update(Message::Export);
    app.update(Message::ExportSettings(mp3));
    app.update(Message::ConfirmExport);
    app.update(Message::Export);
    app.update(Message::ConfirmExport);
    assert_eq!(
        calls.borrow().exports.get(1..),
        Some(
            &[
                (PathBuf::from("Mix.mp3"), mp3),
                (PathBuf::from("Mix.mp3"), mp3)
            ][..]
        )
    );
    // Escape, Cancel and a cancelled save dialog export nothing.
    app.update(Message::Export);
    app.update(Message::ClearRange);
    app.update(Message::ConfirmExport);
    app.update(Message::Export);
    app.update(Message::CancelExport);
    calls.borrow_mut().export_cancelled = true;
    app.update(Message::Export);
    app.update(Message::ConfirmExport);
    assert_eq!(calls.borrow().exports.len(), 3);
    Ok(())
}

#[test]
fn test_seek_sets_the_return_point_and_stop_returns_there() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::Seek(9600));
    block(&mut processor)?;
    assert_eq!(app.return_point(), 9600);
    assert_eq!(app.engine().playhead(), 9600);
    app.update(Message::Play);
    for _ in 0..8 {
        block(&mut processor)?;
    }
    // Seeking while playing plays on from there, and stop returns there.
    app.update(Message::Seek(48_000));
    for _ in 0..8 {
        block(&mut processor)?;
    }
    assert_eq!(app.engine().real_time_state(), TransportState::Playing);
    assert!(app.engine().playhead() > 48_000);
    assert_eq!(app.return_point(), 48_000);
    // Pausing and playing again does not move the return point.
    app.update(Message::Pause);
    block(&mut processor)?;
    app.update(Message::Play);
    for _ in 0..4 {
        block(&mut processor)?;
    }
    app.update(Message::Stop);
    block(&mut processor)?;
    assert_eq!(app.engine().real_time_state(), TransportState::Stopped);
    assert_eq!(app.engine().playhead(), 48_000);
    Ok(())
}

#[test]
fn test_stop_shows_the_return_point_before_the_real_time_side_runs() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::Seek(9600));
    block(&mut processor)?;
    app.update(Message::Play);
    for _ in 0..8 {
        block(&mut processor)?;
    }
    app.update(Message::Stop);
    // The redraw that follows the click reads the playhead before the audio thread runs again.
    assert_eq!(app.engine().playhead(), 9600);
    Ok(())
}

#[test]
fn test_zoom_in_stops_at_two_frames_per_column() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    for _ in 0..40 {
        app.update(Message::ZoomIn);
    }
    assert_eq!(app.samples_per_column(), 2);
    // The clip starts at frame 4096, past the lane's 2048 frames; seeking into it brings it
    // into view.
    app.update(Message::Seek(5000));
    let last = calls
        .borrow()
        .samples
        .last()
        .cloned()
        .ok_or("no sample reads")?;
    assert_eq!(last.0, "vox.wav");
    Ok(())
}

#[test]
fn test_fine_zooms_carry_the_trace_with_clip_gain() -> Result<(), Box<dyn Error>> {
    // +6.02 dB doubles the fake's 0.5 samples.
    let (mut app, _processor, calls, _) = app_with_gain(20.0 * 2f32.log10())?;
    // At 64 frames per column, the summaries: columns, no trace.
    for _ in 0..8 {
        app.update(Message::ZoomIn);
    }
    let lane = &app.lanes()[0].1[0];
    assert!(lane.trace.is_empty());
    assert!(lane.columns.iter().any(Option::is_some));
    assert!(calls.borrow().samples.is_empty());
    // One step finer, the trace: a frame per column's frame, plus the closing one.
    app.update(Message::ZoomIn);
    let spc = app.samples_per_column();
    assert!(spc < 64);
    let lane = &app.lanes()[0].1[0];
    assert!(lane.columns.is_empty());
    assert_eq!(lane.samples_per_column, spc);
    assert_eq!(
        lane.trace.len(),
        debussy_ui::LANE_COLUMNS * spc as usize + 1
    );
    // Blank before the clip's start at frame 4096, the gained audio after.
    let at =
        |frame: u64| lane.trace[((frame - app.view_start()) as usize).min(lane.trace.len() - 1)];
    assert!(app.view_start() < 4096);
    assert_eq!(at(app.view_start()), None);
    let value = at(4096).ok_or("no audio at the clip's start")?;
    assert!((value - 1.0).abs() < 1e-3, "{value}");
    Ok(())
}

#[test]
fn test_lanes_wait_behind_a_node_dialog_until_it_closes() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, mixer) = app()?;
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    // Zoomed to the trace with the dialog open: the lane is not recomputed, nor audio read.
    for _ in 0..9 {
        app.update(Message::ZoomIn);
    }
    assert!(app.lanes()[0].1[0].trace.is_empty());
    assert!(calls.borrow().samples.is_empty());
    // Closing the dialog brings the lanes up to date.
    app.update(Message::Select(None));
    assert!(!app.lanes()[0].1[0].trace.is_empty());
    // A new track gets its lanes at once even behind a dialog, for the patch board's ports.
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    app.update(Message::AddTrack(Layout::Stereo));
    assert_eq!(app.lane_centres()[1].1.len(), 2);
    Ok(())
}

#[test]
fn test_seek_out_of_view_brings_it_into_view() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let far = app.view_span() * 10;
    app.update(Message::Seek(far));
    assert!(app.view_start() <= far && far < app.view_start() + app.view_span());
    Ok(())
}

#[test]
fn test_two_zoom_steps_halve_or_double_the_time_shown() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    // Ten steps in, to 32 frames per column, so the view is shorter than the project and can
    // zoom out again.
    for _ in 0..10 {
        app.update(Message::ZoomIn);
    }
    let spc = app.samples_per_column();
    app.update(Message::ZoomIn);
    let step = app.samples_per_column();
    assert!(step < spc && step > spc / 2);
    app.update(Message::ZoomIn);
    assert_eq!(app.samples_per_column(), spc / 2);
    for _ in 0..4 {
        app.update(Message::ZoomOut);
    }
    assert_eq!(app.samples_per_column(), spc * 2);
    Ok(())
}

/// The fixture's end: its clip at frame 4096 for 65 536 frames.
const PROJECT_END: u64 = 4096 + 65_536;

#[test]
fn test_zoom_out_stops_at_the_project_length() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    for _ in 0..12 {
        app.update(Message::ZoomIn);
    }
    app.update(Message::Pan(1.0));
    for _ in 0..20 {
        app.update(Message::ZoomOut);
    }
    assert_eq!(app.view_start(), 0);
    assert!(app.view_span() >= PROJECT_END);
    assert!(app.view_span() < PROJECT_END + debussy_ui::LANE_COLUMNS as u64);
    let (start, spc) = (app.view_start(), app.samples_per_column());
    app.update(Message::ZoomOut);
    assert_eq!((app.view_start(), app.samples_per_column()), (start, spc));
    let _ = app.view();
    Ok(())
}

#[test]
fn test_pan_stops_at_the_project_end() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    for _ in 0..12 {
        app.update(Message::ZoomIn);
    }
    // The project's last frame and the end itself, where a playhead stops, are shown.
    app.update(Message::Pan(100.0));
    assert_eq!(app.view_start() + app.view_span(), PROJECT_END + 1);
    app.update(Message::Pan(1.0));
    assert_eq!(app.view_start() + app.view_span(), PROJECT_END + 1);
    app.update(Message::Pan(-100.0));
    assert_eq!(app.view_start(), 0);
    Ok(())
}

#[test]
fn test_pan_forward_keeps_a_view_past_the_end() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::Seek(2_000_000));
    let start = app.view_start();
    assert!(start > PROJECT_END);
    app.update(Message::Pan(1.0));
    assert_eq!(app.view_start(), start);
    Ok(())
}

#[test]
fn test_zoom_out_near_the_end_stays_within_the_project() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    for _ in 0..12 {
        app.update(Message::ZoomIn);
    }
    app.update(Message::Pan(100.0));
    app.update(Message::ZoomOut);
    assert!(app.view_start() + app.view_span() <= PROJECT_END + 1);
    Ok(())
}

#[test]
fn test_zoom_out_disabled_when_project_fits() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let (start, spc) = (app.view_start(), app.samples_per_column());
    let reads = calls.borrow().waveform.len();
    app.update(Message::ZoomOut);
    assert_eq!((app.view_start(), app.samples_per_column()), (start, spc));
    assert_eq!(calls.borrow().waveform.len(), reads);
    Ok(())
}

#[test]
fn test_zoom_in_from_fit_returns_to_the_grid() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    for _ in 0..12 {
        app.update(Message::ZoomIn);
    }
    for _ in 0..20 {
        app.update(Message::ZoomOut);
    }
    let fit = app.samples_per_column();
    app.update(Message::ZoomIn);
    // The coarsest grid level under the fit's 68: 64 frames per column.
    assert_eq!(app.samples_per_column(), 64);
    assert!(app.samples_per_column() < fit);
    Ok(())
}

#[test]
fn test_zoom_keeps_the_view_centre_when_the_cursor_is_out_of_view() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    // Seek ahead, then pan away so the cursor is out of view.
    app.update(Message::Seek(2_000_000));
    block(&mut processor)?;
    app.update(Message::Pan(-3.0));
    let centre = app.view_start() + app.view_span() / 2;
    app.update(Message::ZoomIn);
    app.update(Message::ZoomIn);
    let after = app.view_start() + app.view_span() / 2;
    assert!(centre.abs_diff(after) <= app.samples_per_column());
    // With the cursor in view, it stays at the same place on screen.
    app.update(Message::Seek(app.view_start() + app.view_span() / 4));
    block(&mut processor)?;
    let at = app.engine().playhead();
    let before = (at - app.view_start()) as f64 / app.view_span() as f64;
    app.update(Message::ZoomOut);
    let after = (at - app.view_start()) as f64 / app.view_span() as f64;
    assert!((before - after).abs() < 0.01);
    Ok(())
}

#[test]
fn test_spectrogram_display_reads_spectra_per_channel() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    app.update(Message::SetDisplay(debussy_ui::Display::Spectrogram));
    assert_eq!(app.display(), debussy_ui::Display::Spectrogram);
    let reads = calls.borrow().spectrogram.clone();
    assert_eq!(reads.len(), 1);
    // Each spectrogram column spans LANE_COLUMNS / SPECTRUM_COLUMNS waveform columns.
    let ratio = (debussy_ui::LANE_COLUMNS / debussy_ui::SPECTRUM_COLUMNS) as u64;
    assert_eq!(reads[0].2, ratio * app.samples_per_column());
    let _ = app.view();
    Ok(())
}

#[test]
fn test_tone_opens_dark_and_toggles() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    assert_eq!(app.tone(), debussy_ui::Tone::Dark);
    app.update(Message::ToggleTone);
    assert_eq!(app.tone(), debussy_ui::Tone::Light);
    app.update(Message::ToggleTone);
    assert_eq!(app.tone(), debussy_ui::Tone::Dark);
    let _ = app.view();
    Ok(())
}

#[test]
fn test_rescaled_sets_scale_factor_and_ignores_nonsense() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    assert_eq!(app.scale_factor(), 1.0);
    app.update(Message::Rescaled(2.0));
    assert_eq!(app.scale_factor(), 2.0);
    app.update(Message::Rescaled(0.0));
    app.update(Message::Rescaled(f32::NAN));
    assert_eq!(app.scale_factor(), 2.0);
    let _ = app.view();
    Ok(())
}

#[test]
fn test_menus_open_toggle_and_close_on_a_choice() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::OpenMenu(debussy_ui::Menu::App));
    assert_eq!(app.menu(), Some(debussy_ui::Menu::App));
    let _ = app.view();
    app.update(Message::OpenMenu(debussy_ui::Menu::App));
    assert_eq!(app.menu(), None);
    app.update(Message::OpenMenu(debussy_ui::Menu::AddTrack));
    app.update(Message::Tick);
    assert_eq!(
        app.menu(),
        Some(debussy_ui::Menu::AddTrack),
        "ticks leave it open"
    );
    app.update(Message::AddTrack(Layout::Stereo));
    assert_eq!(app.menu(), None);
    Ok(())
}

#[test]
fn test_tracks_are_added_renamed_and_deleted_as_steps() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddTrack(Layout::Stereo));
    let track = app.session().state().tracks[1].clone();
    assert_eq!(track.name, "Track 2");
    assert_eq!(track.layout(), Some(Layout::Stereo));
    app.update(Message::StartRename(Renaming::Track(track.id)));
    app.update(Message::RenameText("  Piano ".into()));
    app.update(Message::FinishRename);
    assert_eq!(app.session().state().tracks[1].name, "Piano");
    // Renaming to nothing, or to the same name, is not a step.
    app.update(Message::StartRename(Renaming::Track(track.id)));
    app.update(Message::RenameText(String::new()));
    app.update(Message::FinishRename);
    assert_eq!(app.session().state().tracks[1].name, "Piano");
    // Doing something else finishes a rename.
    app.update(Message::StartRename(Renaming::Track(track.id)));
    app.update(Message::RenameText("Keys".into()));
    app.update(Message::ZoomIn);
    assert_eq!(app.session().state().tracks[1].name, "Keys");
    app.update(Message::DeleteTrack(track.id));
    assert_eq!(app.session().state().tracks.len(), 1);
    // Undo the delete, then the rename to Keys.
    for _ in 0..2 {
        app.update(Message::Undo);
    }
    assert_eq!(app.session().state().tracks[1].name, "Piano");
    Ok(())
}

#[test]
fn test_add_midi_track_adds_one_undoable_midi_track() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddMidiTrack);
    let track = app.session().state().tracks[1].clone();
    assert_eq!(track.name, "Track 2");
    assert_eq!(track.kind, TrackKind::Midi);
    let _ = app.view();
    app.update(Message::Undo);
    assert_eq!(app.session().state().tracks.len(), 1);
    Ok(())
}

#[test]
fn test_import_into_a_track_takes_files_of_its_layout() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let vocal = app.session().state().tracks[0].id;
    app.update(Message::Seek(100_000));
    block(&mut processor)?;
    app.update(Message::ImportInto(vocal));
    // The fake imports a stereo file, refused on a mono track, then a mono one.
    let track = &app.session().state().tracks[0];
    assert_eq!(app.session().state().tracks.len(), 1);
    assert_eq!(track.clips.len(), 2);
    assert_eq!(track.clips[1].1.position, 100_000);
    assert!(app.status().is_some_and(|s| s.starts_with("Keys")));
    Ok(())
}

#[test]
fn test_track_edits_wait_for_the_transport_to_stop() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let vocal = app.session().state().tracks[0].id;
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::AddTrack(Layout::Mono));
    app.update(Message::DeleteTrack(vocal));
    app.update(Message::ImportInto(vocal));
    assert_eq!(app.session().state().tracks.len(), 1);
    assert!(!app.session().can_undo());
    assert!(app.status().is_some());
    Ok(())
}

#[test]
fn test_divider_is_clamped() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    assert_eq!(app.split(), 0.6);
    app.update(Message::Split(0.01));
    assert!(app.split() >= 0.2);
    app.update(Message::Split(0.99));
    assert!(app.split() <= 0.85);
    Ok(())
}

#[test]
fn test_board_ports_line_up_with_the_lanes() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddTrack(Layout::Stereo));
    let centres = app.lane_centres();
    // A 26 px header over 128 px lanes: the vocal's one lane, then the new track's two.
    assert_eq!(centres[0].1, vec![90.0]);
    assert_eq!(centres[1].1, vec![244.0, 372.0]);
    let board = app.board(iced::Size::new(400.0, 300.0));
    let gutter: Vec<f32> = board
        .pins
        .iter()
        .filter(|(p, _)| matches!(p.endpoint, project_model::Endpoint::Track(_)))
        .map(|(_, at)| at.y)
        .collect();
    assert_eq!(gutter.len(), 3);
    assert!(gutter.iter().all(|y| [90.0, 244.0, 372.0].contains(y)));
    // Three wires into the mixer, two out to L and R.
    assert_eq!(board.wires.len(), 5);
    Ok(())
}

fn input(node: NodeId, port: usize) -> debussy_ui::Pin {
    debussy_ui::Pin {
        endpoint: project_model::Endpoint::Node(node),
        output: false,
        port,
        side: None,
    }
}

#[test]
fn test_wires_connect_free_inputs_and_delete_as_steps() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    let vocal = app.session().state().tracks[0].id;
    let out = debussy_ui::Pin {
        endpoint: project_model::Endpoint::Track(vocal),
        output: true,
        port: 0,
        side: None,
    };
    // Channel 1 is taken: dropping there does nothing.
    app.update(Message::StartWire(out));
    app.update(Message::FinishWire(Some(input(mixer, 0))));
    assert!(!app.session().can_undo());
    set_channels(&mut app, mixer, "2");
    app.update(Message::StartWire(out));
    app.update(Message::FinishWire(Some(input(mixer, 1))));
    let state = app.session().state();
    let wire = state
        .connections
        .iter()
        .find(|c| c.to == project_model::Endpoint::Node(mixer) && c.input == 1)
        .ok_or("not connected")?
        .id;
    // Dropped nowhere: nothing.
    app.update(Message::StartWire(out));
    app.update(Message::FinishWire(None));
    let count = app.session().state().connections.len();
    app.update(Message::Select(Some(debussy_ui::Selection::Wire(wire))));
    app.update(Message::DeleteSelection);
    assert_eq!(app.session().state().connections.len(), count - 1);
    assert_eq!(app.selection(), None);
    app.update(Message::Undo);
    assert_eq!(app.session().state().connections.len(), count);
    Ok(())
}

#[test]
fn test_picked_up_wire_end_moves_to_a_free_input_as_a_step() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    let vocal = app.session().state().tracks[0].id;
    let out = debussy_ui::Pin {
        endpoint: project_model::Endpoint::Track(vocal),
        output: true,
        port: 0,
        side: None,
    };
    let wire = app
        .session()
        .state()
        .connections
        .iter()
        .find(|c| c.from == out.endpoint)
        .ok_or("vocal not wired")?
        .id;
    let ends_at = |app: &App| {
        app.session()
            .state()
            .connection(wire)
            .map(|c| (c.to, c.input))
    };
    let start = ends_at(&app).ok_or("no wire")?;
    // Dropped nowhere, or back where it was: the wire stays, and nothing is recorded.
    app.update(Message::PickUpWire(wire, out, false));
    app.update(Message::FinishWire(None));
    assert_eq!(ends_at(&app), Some(start));
    set_channels(&mut app, mixer, "4");
    let steps = app.session().revision();
    app.update(Message::PickUpWire(wire, out, false));
    app.update(Message::FinishWire(Some(input(mixer, start.1))));
    assert_eq!(app.session().revision(), steps);
    // Dropped on a free input: it moves there, as one step.
    app.update(Message::PickUpWire(wire, out, false));
    app.update(Message::FinishWire(Some(input(mixer, 3))));
    assert_eq!(
        ends_at(&app),
        Some((project_model::Endpoint::Node(mixer), 3))
    );
    // And back again.
    app.update(Message::PickUpWire(wire, out, false));
    app.update(Message::FinishWire(Some(input(mixer, start.1))));
    assert_eq!(app.status(), None);
    assert_eq!(ends_at(&app), Some(start));
    app.update(Message::Undo);
    app.update(Message::Undo);
    assert_eq!(ends_at(&app), Some(start));
    Ok(())
}

#[test]
fn test_every_moved_wire_end_can_be_dragged_back() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::AddTrack(Layout::Stereo));
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(Message::StepMixerChannels(mixer, 1));
    app.update(Message::StepMixerChannels(mixer, 1));
    app.update(Message::AddNode(debussy_ui::NewNode::FeedbackDelay));
    app.update(Message::Select(Some(Selection::Node(mixer))));
    app.update(Message::Dialog(DialogMessage::TogglePort(GAIN.to_owned())));
    app.update(Message::Dialog(DialogMessage::TogglePort(
        "channel 2 gain".to_owned(),
    )));
    app.update(Message::Select(None));
    app.update(Message::StartWire(debussy_ui::Pin {
        endpoint: project_model::Endpoint::Curve(curve),
        output: true,
        port: 0,
        side: None,
    }));
    app.update(Message::FinishWire(Some(debussy_ui::Pin {
        endpoint: project_model::Endpoint::CurvePort(mixer, 1),
        output: false,
        port: 0,
        side: None,
    })));
    let board = app.board(iced::Size::new(800.0, 600.0));
    let inputs: Vec<debussy_ui::Pin> = board.pins.keys().filter(|p| !p.output).copied().collect();
    let end = |app: &App, id| {
        app.session()
            .state()
            .connection(id)
            .map(|c| (c.to, c.input, c.to_side))
    };
    let mut moves = 0;
    let mut failures = Vec::new();
    for wire in &board.wires {
        let start = end(&app, wire.connection);
        for &target in &inputs {
            let revision = app.session().revision();
            pick_up_wire(&mut app, wire.connection, wire.from);
            app.update(Message::FinishWire(Some(target)));
            if app.session().revision() == revision {
                continue;
            }
            moves += 1;
            let there = app.status().map(str::to_owned);
            pick_up_wire(&mut app, wire.connection, wire.from);
            app.update(Message::FinishWire(Some(wire.to)));
            if app.session().revision() == revision + 1 || app.status().is_some() {
                failures.push(format!(
                    "{:?} -> {:?} -> {:?}: {there:?} / {:?}",
                    wire.from,
                    target,
                    wire.to,
                    app.status()
                ));
                app.update(Message::Undo);
            } else {
                app.update(Message::Undo);
                app.update(Message::Undo);
            }
            if end(&app, wire.connection) != start {
                return Err(format!("undo did not restore {wire:?}").into());
            }
        }
    }
    assert!(moves > 10, "only {moves} moves tried");
    assert!(failures.is_empty(), "{failures:#?}");
    Ok(())
}

/// Picks up the far end of connection `id`'s wire from `from`, as a press on its input does.
fn pick_up_wire(app: &mut App, id: project_model::ConnectionId, from: debussy_ui::Pin) {
    let board = app.board(iced::Size::new(800.0, 600.0));
    let pair = board.wires.iter().filter(|w| w.connection == id).count() > 1;
    app.update(Message::PickUpWire(id, from, pair));
}

/// Drags on the board canvas with real mouse events from pin `at` to pin `on`, feeding every
/// message the canvas publishes to `app` as the window would, rebuilding the view between events.
fn drag_on_board(
    app: &mut App,
    state: &mut debussy_ui::BoardState,
    at: debussy_ui::Pin,
    on: debussy_ui::Pin,
) -> Result<(), Box<dyn Error>> {
    use iced::widget::canvas::{self, Program};
    use iced::{Rectangle, mouse};
    let size = iced::Size::new(800.0, 600.0);
    let bounds = Rectangle::new(iced::Point::ORIGIN, size);
    let board = app.board(size);
    let (from, to) = (board.pins[&at], board.pins[&on]);
    let nudged = from + iced::Vector::new(5.0, 5.0);
    let events = [
        (from, mouse::Event::ButtonPressed(mouse::Button::Left)),
        (nudged, mouse::Event::CursorMoved { position: nudged }),
        (to, mouse::Event::CursorMoved { position: to }),
        (to, mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    for (point, event) in events {
        let view = app.board_view(size);
        let action = view.update(
            state,
            &canvas::Event::Mouse(event),
            bounds,
            mouse::Cursor::Available(point),
        );
        if let Some(message) = action.and_then(|a| a.into_inner().0) {
            app.update(message);
        }
    }
    Ok(())
}

#[test]
fn test_one_side_of_a_filter_pair_drags_to_a_mixer_and_back() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::StepMixerChannels(mixer, 1));
    let a = add_effect(&mut app, "parametric-eq")?;
    let b = add_effect(&mut app, "parametric-eq")?;
    app.update(Message::Select(None));
    let pins = |app: &App, node, output| -> Vec<debussy_ui::Pin> {
        app.board(iced::Size::new(800.0, 600.0))
            .pins
            .keys()
            .filter(|p| p.endpoint == project_model::Endpoint::Node(node) && p.output == output)
            .copied()
            .collect()
    };
    let mut state = debussy_ui::BoardState::default();
    let (a_out, b_in) = (pins(&app, a, true), pins(&app, b, false));
    // Left to left and right to right, each its own wire.
    drag_on_board(&mut app, &mut state, a_out[0], b_in[0])?;
    drag_on_board(&mut app, &mut state, a_out[1], b_in[1])?;
    let sides = |app: &App| -> Vec<(project_model::Endpoint, usize, Option<project_model::Side>)> {
        app.session()
            .state()
            .connections
            .iter()
            .filter(|c| c.from == project_model::Endpoint::Node(a))
            .map(|c| (c.to, c.input, c.to_side))
            .collect()
    };
    let wired = sides(&app);
    assert_eq!(wired.len(), 2);
    let mixer_in = pins(&app, mixer, false)
        .into_iter()
        .find(|p| p.port == 1)
        .ok_or("no channel 2")?;
    drag_on_board(&mut app, &mut state, b_in[0], mixer_in)?;
    assert_eq!(
        sides(&app)[0],
        (project_model::Endpoint::Node(mixer), 1, None)
    );
    // Back onto the left side, beside the right side's wire.
    drag_on_board(&mut app, &mut state, mixer_in, b_in[0])?;
    assert_eq!(app.status(), None);
    assert_eq!(sides(&app), wired);
    Ok(())
}

#[test]
fn test_nodes_are_added_moved_and_deleted_as_steps() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddNode(debussy_ui::NewNode::FeedbackDelay));
    let delay = app.session().state().nodes.last().ok_or("no node")?.id;
    assert_eq!(app.selection(), Some(debussy_ui::Selection::Node(delay)));
    let _ = app.view();
    // A drag shows live and records one step on drop.
    for x in [10.0, 50.0, 90.0] {
        app.update(Message::DragNode(
            delay,
            project_model::Position { x, y: 30.0 },
            false,
        ));
    }
    let board = app.board(iced::Size::new(600.0, 400.0));
    let shown = board
        .nodes
        .iter()
        .find(|n| n.id == delay)
        .ok_or("not shown")?;
    assert_eq!(shown.rect.x, 90.0);
    assert_eq!(
        app.session().state().node(delay).and_then(|n| n.position),
        None
    );
    app.update(Message::Drop);
    assert_eq!(
        app.session().state().node(delay).and_then(|n| n.position),
        Some(project_model::Position { x: 90.0, y: 30.0 })
    );
    app.update(Message::DragOutput(200.0));
    app.update(Message::Drop);
    assert_eq!(app.session().state().output_y, Some(200.0));
    // Delete is ignored while typing.
    app.update(Message::NodeText(delay, "1".into()));
    app.update(Message::DeleteSelection);
    assert!(app.session().state().node(delay).is_some());
    // Delete deletes a selected node.
    app.update(Message::Select(Some(debussy_ui::Selection::Node(delay))));
    app.update(Message::DeleteSelection);
    assert!(app.session().state().node(delay).is_none());
    // Undo the delete, the output move, the node move and the add.
    for _ in 0..4 {
        app.update(Message::Undo);
    }
    assert!(app.session().state().node(delay).is_none());
    assert_eq!(app.session().state().output_y, None);
    Ok(())
}

#[test]
fn test_node_dialogs_edit_mixers_and_delays() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    let _ = app.view();
    // Channel 1 holds the vocal, so it cannot be removed; a new channel 2 can.
    assert_eq!(app.channel_range(mixer), Some(1..=128));
    set_channels(&mut app, mixer, "2");
    assert_eq!(channels(&app, mixer), Some(2));
    set_channels(&mut app, mixer, "1");
    assert_eq!(channels(&app, mixer), Some(1));
    app.update(Message::AddNode(debussy_ui::NewNode::FeedbackDelay));
    let delay = app.session().state().nodes.last().ok_or("no node")?.id;
    let _ = app.view();
    app.update(Message::NodeText(delay, "0.5".into()));
    app.update(Message::CommitNodeText);
    assert!(matches!(
        app.session().state().node(delay).map(|n| &n.kind),
        Some(NodeKind::FeedbackDelay { seconds, .. }) if *seconds == 0.5
    ));
    app.update(Message::NodeText(delay, "soon".into()));
    app.update(Message::CommitNodeText);
    assert!(app.status().is_some());
    app.update(Message::DeleteSelection);
    assert!(app.session().state().node(delay).is_none());
    assert_eq!(app.selection(), None);
    Ok(())
}

/// Types `text` into mixer `mixer`'s "Channels" field and commits it.
fn set_channels(app: &mut App, mixer: NodeId, text: &str) {
    app.update(Message::NodeText(mixer, text.into()));
    app.update(Message::CommitNodeText);
}

/// Mixer `mixer`'s channel count, if it is a mixer.
fn channels(app: &App, mixer: NodeId) -> Option<usize> {
    match app.session().state().node(mixer).map(|n| &n.kind) {
        Some(NodeKind::Mixer { channels, .. }) => Some(*channels),
        _ => None,
    }
}

#[test]
fn test_commit_node_text_clamps_mixer_channels() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    let _ = app.view();
    // Above the maximum: clamped to 128, one undo step.
    set_channels(&mut app, mixer, "500");
    assert_eq!(channels(&app, mixer), Some(128));
    app.update(Message::Undo);
    assert_eq!(channels(&app, mixer), Some(1));
    assert!(!app.session().can_undo(), "the change was one step");
    // Wire the vocal to channel 4 too; a count below 4 is then clamped to 4.
    set_channels(&mut app, mixer, "4");
    let vocal = app.session().state().tracks[0].id;
    app.update(Message::StartWire(debussy_ui::Pin {
        endpoint: project_model::Endpoint::Track(vocal),
        output: true,
        port: 0,
        side: None,
    }));
    app.update(Message::FinishWire(Some(input(mixer, 3))));
    assert_eq!(app.channel_range(mixer), Some(4..=128));
    set_channels(&mut app, mixer, "0");
    assert_eq!(channels(&app, mixer), Some(4));
    // Not a number: a notice, and nothing changes.
    set_channels(&mut app, mixer, "lots");
    assert!(
        app.status()
            .is_some_and(|s| s.contains("not a channel count"))
    );
    assert_eq!(channels(&app, mixer), Some(4));
    Ok(())
}

#[test]
fn test_tab_moves_focus_down_strips_and_arrows_adjust() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    // With no mixer dialog open, Tab does nothing.
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), None);
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Channels));
    // Up on the field adds a channel, as one step.
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    assert_eq!(channels(&app, mixer), Some(2));
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Mute(0)));
    // Space or Enter on mute toggles it.
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert_eq!(mode(&app, mixer, 0), Mode::Mute);
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert_eq!(mode(&app, mixer, 0), Mode::Play);
    app.update(Message::Dialog(DialogMessage::FocusNext));
    app.update(Message::Dialog(DialogMessage::FocusNext));
    // The gain's curve port button comes before the gain; arrows leave it alone, and Space or
    // Enter assigns its port and takes it away, each a step.
    assert_eq!(app.mixer_focus(), Some(MixerFocus::GainPort(0)));
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    assert_eq!(app.parameter_value(mixer, GAIN), 0.0);
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert_eq!(curve_ports(&app, mixer), [(GAIN.to_owned(), 1)]);
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert_eq!(curve_ports(&app, mixer), []);
    app.update(Message::Undo);
    assert_eq!(curve_ports(&app, mixer), [(GAIN.to_owned(), 1)]);
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Gain(0)));
    // Gain moves a whole dB a press, each an undo step.
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    assert_eq!(app.parameter_value(mixer, GAIN), 2.0);
    app.update(Message::Undo);
    assert_eq!(app.parameter_value(mixer, GAIN), 1.0);
    // Up on pan, after its port button, moves it left.
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::PanPort(0)));
    app.update(Message::Dialog(DialogMessage::FocusNext));
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    assert_eq!(app.parameter_value(mixer, "channel 1 pan"), -0.01);
    // Past channel 1's pan comes channel 2's mute, and back again.
    app.update(Message::Dialog(DialogMessage::FocusNext));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Mute(1)));
    app.update(Message::Dialog(DialogMessage::FocusPrevious));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Pan(0)));
    // Selecting elsewhere drops the focus.
    app.update(Message::Select(None));
    assert_eq!(app.mixer_focus(), None);
    Ok(())
}

#[test]
fn test_step_mixer_channels_stays_in_range() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    // Channel 1 is connected: down does nothing.
    app.update(Message::StepMixerChannels(mixer, -1));
    assert_eq!(channels(&app, mixer), Some(1));
    assert!(!app.session().can_undo());
    app.update(Message::StepMixerChannels(mixer, 1));
    assert_eq!(channels(&app, mixer), Some(2));
    set_channels(&mut app, mixer, "128");
    app.update(Message::StepMixerChannels(mixer, 1));
    assert_eq!(channels(&app, mixer), Some(128));
    Ok(())
}

/// Node `node`'s curve ports, by parameter name.
fn curve_ports(app: &App, node: NodeId) -> Vec<(String, u32)> {
    app.session()
        .state()
        .node(node)
        .map(|n| n.curve_ports.clone().into_iter().collect())
        .unwrap_or_default()
}

/// Mixer `mixer`'s channel `channel` mode.
fn mode(app: &App, mixer: NodeId, channel: usize) -> Mode {
    Mode::from_value(app.parameter_value(mixer, &format!("channel {} mode", channel + 1)))
}

#[test]
fn test_solo_is_exclusive_within_a_mixer() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    set_channels(&mut app, mixer, "3");
    let toggle = |channel, mode| {
        Message::Dialog(DialogMessage::ToggleMode {
            node: mixer,
            channel,
            mode,
        })
    };
    app.update(toggle(0, Mode::Solo));
    app.update(toggle(2, Mode::Mute));
    app.update(toggle(1, Mode::Solo));
    assert_eq!(mode(&app, mixer, 0), Mode::Play);
    assert_eq!(mode(&app, mixer, 1), Mode::Solo);
    assert_eq!(mode(&app, mixer, 2), Mode::Mute, "mute is left alone");
    // Moving the solo was one step.
    app.update(Message::Undo);
    assert_eq!(mode(&app, mixer, 0), Mode::Solo);
    assert_eq!(mode(&app, mixer, 1), Mode::Play);
    // Pressing solo again clears it.
    app.update(toggle(0, Mode::Solo));
    assert_eq!(mode(&app, mixer, 0), Mode::Play);
    Ok(())
}

#[test]
fn test_delete_selection_deletes_selected_node_and_undo_restores_it() -> Result<(), Box<dyn Error>>
{
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    let _ = app.view();
    // Delete or Backspace while typing in the node's field edits the text instead.
    app.update(Message::NodeText(mixer, "3".into()));
    app.update(Message::DeleteSelection);
    assert!(app.session().state().node(mixer).is_some());
    app.update(Message::Dialog(DialogMessage::SetFocus(None)));
    // Otherwise it deletes the node and closes its dialog, as one step.
    app.update(Message::DeleteSelection);
    assert!(app.session().state().node(mixer).is_none());
    assert_eq!(app.selection(), None);
    assert_eq!(app.mixer_focus(), None);
    app.update(Message::Undo);
    assert!(app.session().state().node(mixer).is_some());
    Ok(())
}

#[test]
fn test_pressing_controls_moves_focus_and_commits_the_field() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::Select(Some(debussy_ui::Selection::Node(mixer))));
    app.update(Message::NodeText(mixer, "3".into()));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Channels));
    // Pressing a slider focuses it and records what was typed.
    app.update(Message::Dialog(DialogMessage::SetFocus(Some(
        DialogFocus::Mixer(MixerFocus::Gain(1)),
    ))));
    assert_eq!(app.mixer_focus(), Some(MixerFocus::Gain(1)));
    assert_eq!(channels(&app, mixer), Some(3));
    app.update(Message::Dialog(DialogMessage::FocusAdjust(-1)));
    assert_eq!(app.parameter_value(mixer, "channel 2 gain"), -1.0);
    // A press on the background takes the focus away; arrows then do nothing.
    app.update(Message::Dialog(DialogMessage::SetFocus(None)));
    assert_eq!(app.mixer_focus(), None);
    app.update(Message::Dialog(DialogMessage::FocusAdjust(-1)));
    assert_eq!(app.parameter_value(mixer, "channel 2 gain"), -1.0);
    Ok(())
}

/// Where the playhead falls in the view, as a fraction of its width.
fn playhead_at(app: &App) -> f64 {
    (app.engine().playhead() as f64 - app.view_start() as f64) / app.view_span() as f64
}

#[test]
fn test_tick_pages_view_when_playhead_reaches_80_percent() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    for _ in 0..40 {
        app.update(Message::ZoomIn);
    }
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Tick);
    assert_eq!(app.view_start(), 0);
    // A block at a time until a tick sees the playhead at or past 80 %.
    let mut before = playhead_at(&app);
    for _ in 0..app.view_span() / 256 + 1 {
        block(&mut processor)?;
        app.update(Message::Tick);
        if app.view_start() > 0 {
            break;
        }
        assert!(playhead_at(&app) < 0.8);
        before = playhead_at(&app);
    }
    // It paged on the first tick past 80 %, not before.
    assert!(app.view_start() > 0);
    assert!(before < 0.8);
    assert!((playhead_at(&app) - 0.2).abs() < 0.01);
    Ok(())
}

#[test]
fn test_tick_does_not_follow_playhead_panned_out_of_view() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    for _ in 0..40 {
        app.update(Message::ZoomIn);
    }
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Tick);
    // Ahead of the playhead.
    app.update(Message::Pan(3.0));
    let start = app.view_start();
    for _ in 0..4 {
        block(&mut processor)?;
        app.update(Message::Tick);
    }
    assert_eq!(app.view_start(), start);
    // Behind it: the playhead is past the right edge but was not followed there.
    app.update(Message::Seek(100_000));
    block(&mut processor)?;
    app.update(Message::Tick);
    app.update(Message::Pan(-3.0));
    let start = app.view_start();
    block(&mut processor)?;
    app.update(Message::Tick);
    assert_eq!(app.view_start(), start);
    Ok(())
}

#[test]
fn test_tick_follows_playhead_that_jumps_past_the_edge() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    for _ in 0..40 {
        app.update(Message::ZoomIn);
    }
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Tick);
    // More audio than the lane shows between two ticks.
    let blocks = app.view_span() / 256 + 2;
    for _ in 0..blocks {
        block(&mut processor)?;
    }
    app.update(Message::Tick);
    assert!((playhead_at(&app) - 0.2).abs() < 0.01);
    Ok(())
}

#[test]
fn test_update_autosaves_after_rename() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let track = app.session().state().tracks[0].id;
    app.update(Message::StartRename(Renaming::Track(track)));
    app.update(Message::RenameText("Lead".into()));
    assert_eq!(calls.borrow().saves, 0);
    app.update(Message::FinishRename);
    assert_eq!(calls.borrow().saves, 1);
    Ok(())
}

#[test]
fn test_update_autosaves_a_rename_finished_by_quit() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let track = app.session().state().tracks[0].id;
    app.update(Message::StartRename(Renaming::Track(track)));
    app.update(Message::RenameText("Lead".into()));
    app.update(Message::Quit);
    assert_eq!(app.session().state().tracks[0].name, "Lead");
    assert_eq!(calls.borrow().saves, 1);
    Ok(())
}

#[test]
fn test_update_does_not_autosave_without_edit() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    app.update(Message::Tick);
    app.update(Message::Scrolled(10.0));
    app.update(Message::ZoomIn);
    app.update(Message::Undo);
    assert_eq!(calls.borrow().saves, 0);
    Ok(())
}

#[test]
fn test_update_autosaves_after_undo() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    app.update(Message::AddTrack(Layout::Mono));
    app.update(Message::Undo);
    app.update(Message::Redo);
    assert_eq!(calls.borrow().saves, 3);
    Ok(())
}

#[test]
fn test_update_reports_a_failed_autosave_once() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    calls.borrow_mut().save_fails = true;
    app.update(Message::AddTrack(Layout::Mono));
    assert_eq!(app.status(), Some("Autosave failed: disk full"));
    app.update(Message::Tick);
    assert_eq!(calls.borrow().saves, 1);
    // The next edit tries again.
    app.update(Message::AddTrack(Layout::Mono));
    assert_eq!(calls.borrow().saves, 2);
    Ok(())
}

/// The fixture with a second mono track holding a clip like the first's.
fn two_tracks() -> Result<(Fixture, TrackId, TrackId), Box<dyn Error>> {
    let (mut app, processor, calls, mixer) = app()?;
    app.update(Message::AddTrack(Layout::Mono));
    let (vocal, second) = {
        let tracks = &app.session().state().tracks;
        (tracks[0].id, tracks[1].id)
    };
    let clip = app.session().state().tracks[0].clips[0].1.clone();
    app.update(Message::LanePress {
        track: second,
        frame: 0,
        extend: false,
    });
    app.update(Message::LaneRelease);
    // Put a clip on the second track by pasting a copy of the first's.
    app.update(Message::LanePress {
        track: vocal,
        frame: clip.position,
        extend: false,
    });
    app.update(Message::LaneDrag {
        track: vocal,
        frame: clip.end(),
    });
    app.update(Message::LaneRelease);
    app.update(Message::Copy);
    app.update(Message::ClearRange);
    app.update(Message::LanePress {
        track: second,
        frame: clip.position,
        extend: false,
    });
    app.update(Message::LaneRelease);
    app.update(Message::Paste);
    Ok(((app, processor, calls, mixer), vocal, second))
}

#[test]
fn test_drag_selects_a_range_across_tracks() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), vocal, second) = two_tracks()?;
    app.update(Message::LanePress {
        track: second,
        frame: 30_000,
        extend: false,
    });
    assert!(app.is_dragging());
    // A wobble smaller than a few columns is still a click.
    app.update(Message::LaneDrag {
        track: second,
        frame: 30_001,
    });
    assert_eq!(app.selected_range(), None);
    app.update(Message::LaneDrag {
        track: vocal,
        frame: 10_000,
    });
    app.update(Message::LaneRelease);
    assert!(!app.is_dragging());
    let (tracks, range) = app.selected_range().ok_or("no selection")?;
    assert_eq!(tracks, [vocal, second]);
    assert_eq!((range.start(), range.end()), (10_000, 30_000));
    // The press seeked to where the drag began.
    assert_eq!(app.return_point(), 30_000);
    // Moving without the button held changes nothing.
    app.update(Message::LaneDrag {
        track: second,
        frame: 50_000,
    });
    assert_eq!(app.selected_range().map(|(t, _)| t.len()), Some(2));
    app.update(Message::ClearRange);
    assert_eq!(app.selected_range(), None);
    Ok(())
}

#[test]
fn test_shift_press_extends_the_selection() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), vocal, second) = two_tracks()?;
    app.update(Message::Seek(5_000));
    app.update(Message::LanePress {
        track: vocal,
        frame: 5_000,
        extend: false,
    });
    app.update(Message::LaneRelease);
    // With no selection, from the playhead on the current track.
    app.update(Message::LanePress {
        track: second,
        frame: 20_000,
        extend: true,
    });
    app.update(Message::LaneRelease);
    let (tracks, range) = app.selected_range().ok_or("no selection")?;
    assert_eq!(tracks, [vocal, second]);
    assert_eq!((range.start(), range.end()), (5_000, 20_000));
    // A shift-press does not seek; it moves the nearer edge.
    app.update(Message::LanePress {
        track: second,
        frame: 8_000,
        extend: true,
    });
    let (_, range) = app.selected_range().ok_or("no selection")?;
    assert_eq!((range.start(), range.end()), (8_000, 20_000));
    assert_eq!(app.return_point(), 5_000);
    Ok(())
}

#[test]
fn test_cut_and_paste_are_steps_onto_the_selection() -> Result<(), Box<dyn Error>> {
    let ((mut app, mut processor, _, _), vocal, second) = two_tracks()?;
    // The setup's paste put the copy on the second track.
    let pasted = app.session().state().tracks[1].clips.clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].1.position, 4096);

    app.update(Message::LanePress {
        track: vocal,
        frame: 10_000,
        extend: false,
    });
    app.update(Message::LaneDrag {
        track: second,
        frame: 20_000,
    });
    app.update(Message::LaneRelease);
    let before = app.session().state().clone();
    app.update(Message::Cut);
    assert_eq!(app.clipboard().map(|e| e.lanes().len()), Some(2));
    for track in &app.session().state().tracks {
        assert_eq!(track.clips.len(), 2, "split at both edges");
    }
    app.update(Message::Undo);
    assert_eq!(app.session().state(), &before);
    app.update(Message::Redo);

    // Paste at the playhead onto the top selected track.
    app.update(Message::Seek(100_000));
    block(&mut processor)?;
    app.update(Message::Paste);
    let tracks = &app.session().state().tracks;
    assert_eq!(tracks[0].clips.len(), 3);
    assert_eq!(tracks[0].clips[2].1.position, 100_000);
    assert_eq!(tracks[1].clips[2].1.position, 100_000);

    // Delete leaves the gap; with nothing there it is not a step.
    app.update(Message::DeleteRange);
    let after = app.session().revision();
    app.update(Message::DeleteRange);
    assert_eq!(app.session().revision(), after);
    Ok(())
}

#[test]
fn test_range_edits_wait_for_the_transport_but_copy_does_not() -> Result<(), Box<dyn Error>> {
    let ((mut app, mut processor, _, _), vocal, _) = two_tracks()?;
    app.update(Message::LanePress {
        track: vocal,
        frame: 10_000,
        extend: false,
    });
    app.update(Message::LaneDrag {
        track: vocal,
        frame: 20_000,
    });
    app.update(Message::LaneRelease);
    app.update(Message::Play);
    block(&mut processor)?;
    let state = app.session().state().clone();
    for message in [Message::Cut, Message::DeleteRange, Message::Paste] {
        app.update(message);
        assert_eq!(app.session().state(), &state);
        assert!(app.status().is_some());
    }
    app.update(Message::Copy);
    let lane = app.clipboard().map(|e| e.lanes()[0].clips().len());
    assert_eq!(lane, Some(1));
    Ok(())
}

/// The fixture's project end: its clip at 4096 for 65536 frames.
const CLIP_END: u64 = 4096 + 65_536;

/// Plays, a block and a tick at a time, until playback stops by itself or `blocks` run out.
fn play_until_stopped(
    app: &mut App,
    processor: &mut Processor,
    blocks: usize,
) -> Result<(), Box<dyn Error>> {
    app.update(Message::Play);
    for _ in 0..blocks {
        block(processor)?;
        app.update(Message::Tick);
        if !app.engine().is_playing() {
            break;
        }
    }
    Ok(())
}

#[test]
fn test_playback_stops_at_the_project_end() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::Seek(CLIP_END - 2_000));
    block(&mut processor)?;
    play_until_stopped(&mut app, &mut processor, 100)?;
    assert!(!app.engine().is_playing());
    assert_eq!(app.engine().playhead(), CLIP_END);
    // Play from the end starts again from the return point.
    app.update(Message::Play);
    block(&mut processor)?;
    let resumed = app.engine().playhead();
    assert!((CLIP_END - 2_000..CLIP_END - 1_000).contains(&resumed));
    app.update(Message::Stop);
    block(&mut processor)?;
    assert_eq!(app.engine().playhead(), CLIP_END - 2_000);
    Ok(())
}

#[test]
fn test_play_from_past_the_end_starts_from_the_top() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    // A seek past the end is kept, for importing or pasting there.
    app.update(Message::Seek(CLIP_END + 10_000));
    block(&mut processor)?;
    assert_eq!(app.engine().playhead(), CLIP_END + 10_000);
    app.update(Message::Play);
    block(&mut processor)?;
    assert!(app.engine().playhead() < CLIP_END);
    assert!(app.engine().is_playing());
    Ok(())
}

/// Zooms in until the view is shorter than the fixture's project.
fn zoom_inside_the_project(app: &mut App) {
    while app.view_span() >= CLIP_END / 2 {
        app.update(Message::ZoomIn);
    }
}

#[test]
fn test_seek_near_the_end_keeps_the_view_within_the_project() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    zoom_inside_the_project(&mut app);
    app.update(Message::Seek(CLIP_END - 100));
    block(&mut processor)?;
    // The view ends just past the project's end.
    let view_end = app.view_start() + app.view_span();
    assert_eq!(view_end, CLIP_END + 1);
    // A seek past the end still brings the playhead into view.
    app.update(Message::Seek(CLIP_END * 3));
    assert_eq!(app.view_start() + app.view_span(), CLIP_END * 3 + 1);
    Ok(())
}

#[test]
fn test_paging_stops_at_the_project_end() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    zoom_inside_the_project(&mut app);
    // Start inside the view, at 70 %, so the first pages come within a few blocks.
    app.update(Message::Seek(CLIP_END - app.view_span() * 2));
    block(&mut processor)?;
    let mut views = Vec::new();
    app.update(Message::Play);
    for _ in 0..1_000 {
        block(&mut processor)?;
        app.update(Message::Tick);
        views.push(app.view_start());
        if !app.engine().is_playing() {
            break;
        }
    }
    assert!(!app.engine().is_playing());
    assert!(views.windows(2).all(|w| w[0] <= w[1]), "never backwards");
    assert!(views.first() < views.last(), "it paged");
    let view_end = app.view_start() + app.view_span();
    assert_eq!(view_end, CLIP_END + 1);
    Ok(())
}

/// The fixture's one track.
fn vocal(app: &App) -> Result<TrackId, Box<dyn Error>> {
    Ok(app.session().state().tracks.first().ok_or("no track")?.id)
}

#[test]
fn test_record_places_the_take_on_top_as_one_step() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Arm(track));
    assert_eq!(calls.borrow().input, [true]);
    assert!(app.can_record());
    app.update(Message::Seek(10_000));
    // These recording tests start capture at once.
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    assert!(app.is_recording());
    // Arming and the other track edits wait for the transport.
    app.update(Message::Arm(track));
    assert!(app.arming(track).is_some());
    for _ in 0..4 {
        block(&mut processor)?;
    }
    app.update(Message::Stop);
    block(&mut processor)?;
    app.update(Message::Tick);
    // The pass is saved, so Record is available again.
    assert!(app.can_record());
    assert_eq!(calls.borrow().kept, ["Vocal 0.wav"]);
    // The crash marker named the pass, then where it began, and went once the take was placed.
    assert_eq!(
        calls.borrow().marked,
        [PassMarker {
            device_latency: LATENCY,
            midi_latency: MIDI_LATENCY,
            tracks: vec![(track, vec!["Vocal 0.wav".into()])],
        }]
    );
    assert_eq!(
        calls.borrow().marked_started,
        [TakeInfo {
            start_frame: 10_000,
            latency: 0
        }]
    );
    assert_eq!(calls.borrow().marker_clears, 1);
    let clips = &app.session().state().track(track).ok_or("no track")?.clips;
    assert_eq!(clips.len(), 2);
    let (_, take) = clips.last().ok_or("no take")?;
    assert_eq!(
        (take.position, take.offset, take.length),
        (10_000 - LATENCY, 0, 4 * 256)
    );
    app.update(Message::Undo);
    assert_eq!(
        app.session()
            .state()
            .track(track)
            .ok_or("no track")?
            .clips
            .len(),
        1
    );
    Ok(())
}

#[test]
fn test_can_switch_project_only_when_stopped_and_disarmed() -> Result<(), Box<dyn Error>> {
    // The ≡ menu's New project and Open entries, and ⌘N and ⌘O, follow this.
    let (mut app, mut processor, _, _) = app()?;
    let track = vocal(&app)?;
    assert!(app.can_switch_project());
    app.update(Message::Play);
    assert!(!app.can_switch_project());
    app.update(Message::Stop);
    assert!(app.can_switch_project());
    app.update(Message::Arm(track));
    assert!(!app.can_switch_project());
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    assert!(app.is_recording());
    assert!(!app.can_switch_project());
    block(&mut processor)?;
    app.update(Message::Stop);
    assert!(!app.can_switch_project(), "the take is still being saved");
    Ok(())
}

#[test]
fn test_close_discards_the_pass_disarms_and_saves() -> Result<(), Box<dyn Error>> {
    let (mut app, _, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Arm(track));
    app.update(Message::Record);
    app.update(Message::StartRename(Renaming::Track(track)));
    app.update(Message::RenameText("Lead".into()));
    let saves = calls.borrow().saves;
    app.close();
    assert!(!app.engine().is_playing());
    assert_eq!(calls.borrow().discarded, ["Vocal 0.wav"]);
    assert_eq!(calls.borrow().marker_clears, 1);
    assert!(app.arming(track).is_none());
    assert_eq!(calls.borrow().input.last(), Some(&false));
    assert!(calls.borrow().saves > saves, "the rename is saved");
    assert!(app.can_switch_project());
    Ok(())
}

#[test]
fn test_take_stopped_before_capture_is_discarded() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Arm(track));
    app.update(Message::Record);
    app.update(Message::Stop);
    block(&mut processor)?;
    app.update(Message::Tick);
    assert_eq!(calls.borrow().discarded, ["Vocal 0.wav"]);
    assert!(!app.session().can_undo());
    assert!(calls.borrow().marked_started.is_empty());
    assert_eq!(calls.borrow().marker_clears, 1);
    Ok(())
}

#[test]
fn test_recovered_take_is_placed_as_one_undoable_step() -> Result<(), Box<dyn Error>> {
    let (probe, _, _, _) = app()?;
    let track = vocal(&probe)?;
    drop(probe);
    let pass = RecoveredPass {
        tracks: vec![
            (track, vec!["Vocal 1.wav".into()]),
            // A track deleted since, and one whose layout does not match, are skipped.
            (TrackId(999), vec!["Gone.wav".into()]),
            (track, vec!["L.wav".into(), "R.wav".into()]),
        ],
        frames: 5000,
        midi: Vec::new(),
        info: TakeInfo {
            start_frame: 20_000,
            latency: 50,
        },
        device_latency: 150,
        midi_latency: 0,
    };
    let (mut app, _, calls, _) = app_with(0.0, Some(Recovered::Takes(pass)))?;
    assert_eq!(
        app.status(),
        Some("Recovered a take interrupted by a crash.")
    );
    let clips = &app.session().state().track(track).ok_or("no track")?.clips;
    assert_eq!(clips.len(), 2);
    let (_, take) = clips.last().ok_or("no take")?;
    assert_eq!(
        (take.position, take.offset, take.length),
        (20_000 - 200, 0, 5000)
    );
    {
        let calls = calls.borrow();
        assert_eq!(calls.kept, ["Vocal 1.wav"]);
        assert_eq!(calls.saves, 1, "saved before the marker went");
        assert_eq!(calls.marker_clears, 1);
    }
    app.update(Message::Undo);
    let clips = &app.session().state().track(track).ok_or("no track")?.clips;
    assert_eq!(clips.len(), 1);
    assert!(!app.session().can_undo());
    Ok(())
}

#[test]
fn test_recovered_midi_take_is_placed_once() -> Result<(), Box<dyn Error>> {
    let mut session = Session::new_project();
    let keys = session.add_midi_track("Keys")?;
    let recovered = || {
        Recovered::Takes(RecoveredPass {
            tracks: Vec::new(),
            frames: 0,
            midi: vec![RecoveredMidi {
                track: keys,
                file: "take-1.midilog".into(),
                messages: vec![(100, [0x90, 60, 100]), (600, [0x80, 60, 0])],
                frames: 601,
            }],
            info: TakeInfo {
                start_frame: 20_000,
                latency: 50,
            },
            device_latency: 150,
            midi_latency: 300,
        })
    };
    let (app, _, calls, _) = app_over(&session, Some(recovered()))?;
    assert_eq!(
        app.status(),
        Some("Recovered a take interrupted by a crash.")
    );
    let clips = &app.session().state().track(keys).ok_or("no track")?.clips;
    let [(_, take)] = clips.as_slice() else {
        return Err("not one clip".into());
    };
    assert_eq!(
        (take.position, take.offset, take.length),
        (20_000 - 350, 0, 601)
    );
    assert_eq!(calls.borrow().discarded, ["take-1.midilog"]);
    assert_eq!(calls.borrow().marker_clears, 1);
    // Saved before the crash marker went: a second recovery finds the clip and adds nothing.
    let saved = app.session().state().clone();
    let session = Session::open(saved, BTreeMap::new());
    let (app, _, calls, _) = app_over(&session, Some(recovered()))?;
    let clips = &app.session().state().track(keys).ok_or("no track")?.clips;
    assert_eq!(clips.len(), 1);
    assert_eq!(calls.borrow().discarded, ["take-1.midilog"]);
    Ok(())
}

#[test]
fn test_unrecoverable_take_is_reported() -> Result<(), Box<dyn Error>> {
    let (app, _, calls, _) = app_with(0.0, Some(Recovered::Discarded))?;
    assert_eq!(
        app.status(),
        Some("A take interrupted by a crash could not be recovered.")
    );
    assert!(!app.session().can_undo());
    assert_eq!(calls.borrow().marker_clears, 1);
    Ok(())
}

#[test]
fn test_record_needs_an_armed_track_and_inputs() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Record);
    assert_eq!(app.status(), Some("Arm a track to record."));
    calls.borrow_mut().inputs = 0;
    app.update(Message::Arm(track));
    assert_eq!(
        app.status(),
        Some("The audio device has no inputs to record from.")
    );
    assert!(!app.can_record());
    app.update(Message::Record);
    assert!(!app.is_recording());
    assert!(calls.borrow().started.is_empty());
    // Disarming the last track closes the inputs.
    app.update(Message::Arm(track));
    assert_eq!(calls.borrow().input, [true, false]);
    Ok(())
}

#[test]
fn test_monitor_and_input_follow_the_track_layout() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let track = vocal(&app)?;
    assert!(app.arming(track).is_none());
    app.update(Message::Arm(track));
    let (monitor, input) = app.arming(track).ok_or("not armed")?;
    assert!(!monitor);
    assert_eq!(input.to_string(), "In 1");
    let choices = app.input_choices(track);
    assert_eq!(choices.len(), 2);
    app.update(Message::Monitor(track));
    app.update(Message::Input(track, choices[1]));
    let (monitor, input) = app.arming(track).ok_or("not armed")?;
    assert!(monitor);
    assert_eq!(input.to_string(), "In 2");
    app.update(Message::AddTrack(Layout::Stereo));
    let keys = app.session().state().tracks.last().ok_or("no track")?.id;
    let pairs: Vec<String> = app
        .input_choices(keys)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(pairs, ["In 1–2"]);
    // Deleting an armed track disarms it.
    app.update(Message::Arm(keys));
    app.update(Message::DeleteTrack(keys));
    assert!(app.arming(keys).is_none());
    Ok(())
}

#[test]
fn test_monitoring_leaves_the_track_out_of_delay_compensation() -> Result<(), Box<dyn Error>> {
    // A mono track routed to the output through a limiter with 5 ms of lookahead.
    let mut session = Session::new_project();
    let track = session.add_track("Vocal", Layout::Mono)?;
    let limiter = session.add_node(NodeKind::Effect {
        kind: "dynamics".to_owned(),
        parameters: BTreeMap::from([("lookahead".to_owned(), 5.0)]),
    })?;
    session.connect(Endpoint::Track(track), 0, Endpoint::Node(limiter), 0)?;
    session.connect(Endpoint::Node(limiter), 0, Endpoint::Output, 0)?;
    let (mut app, mut processor, _, _) = app_over(&session, None)?;
    let settle = |app: &mut App, processor: &mut Processor| -> Result<(), Box<dyn Error>> {
        block(processor)?;
        app.update(Message::Tick);
        Ok(())
    };
    settle(&mut app, &mut processor)?;
    assert_eq!(app.bridge().latency(), 240);
    app.update(Message::Arm(track));
    app.update(Message::Monitor(track));
    settle(&mut app, &mut processor)?;
    assert_eq!(app.bridge().latency(), 0);
    app.update(Message::Monitor(track));
    settle(&mut app, &mut processor)?;
    assert_eq!(app.bridge().latency(), 240);
    Ok(())
}

#[test]
fn test_recording_runs_on_past_the_project_end() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Arm(track));
    app.update(Message::Seek(4096 + 65_536 - 256));
    // These recording tests start capture at once.
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    for _ in 0..3 {
        block(&mut processor)?;
    }
    app.update(Message::Tick);
    assert!(app.is_recording());
    assert_eq!(app.engine().real_time_state(), TransportState::Playing);
    Ok(())
}

#[test]
fn test_input_meter_follows_the_track_input_and_falls() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let track = vocal(&app)?;
    assert!(!app.wants_ticks());
    app.update(Message::Arm(track));
    // Armed: ticks drive the meter.
    assert!(app.wants_ticks());
    let choices = app.input_choices(track);
    app.update(Message::Input(track, choices[1]));
    // Input 2 at half scale (−6 dBFS); input 1 silent.
    let input: Vec<f32> = (0..256).flat_map(|_| [0.0, 0.5]).collect();
    let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
    processor.process(&input, 2, 0, &mut l, &mut r)?;
    app.update(Message::Tick);
    let level = app.input_levels(track)[0];
    assert!((level - 20.0 * 0.5_f32.log10()).abs() < 1e-4, "{level}");
    // No new input: it falls, not drops.
    app.update(Message::Tick);
    let fallen = app.input_levels(track)[0];
    assert!(fallen < level && fallen > debussy_ui::METER_FLOOR_DB);
    app.update(Message::Arm(track));
    app.update(Message::Tick);
    assert!(app.input_levels(track).is_empty());
    Ok(())
}

#[test]
fn test_opening_the_device_dropdown_rereads_the_devices() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    // A notice survives opening the dropdown.
    // These recording tests start capture at once.
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    calls.borrow_mut().plugged.push(DeviceChoice {
        id: "c".into(),
        name: "M6".into(),
        converts_to: None,
    });
    app.update(Message::RefreshDevices);
    assert_eq!(app.status(), Some("Arm a track to record."));
    let last = app.device_choices().last().map(|d| d.name.as_str());
    assert_eq!(last, Some("M6"));
    Ok(())
}

#[test]
fn test_choosing_a_device_after_the_old_one_is_lost_rebuilds_the_engine()
-> Result<(), Box<dyn Error>> {
    let (mut app, processor, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Seek(5000));
    app.update(Message::SetMono(true));
    app.update(Message::Arm(track));
    // The device is unplugged: its stream holds the processor and never runs again.
    drop(processor);
    calls.borrow_mut().lost = true;
    let built_in = app.device_choices()[0].clone();
    app.update(Message::Device(built_in));
    assert_eq!(calls.borrow().adopted, [Some("a".to_owned())]);
    assert_eq!(calls.borrow().device, None, "not switched the usual way");
    assert_eq!(app.engine().playhead(), 5000);
    assert!(app.engine().mono());
    // The new engine runs, still armed: its input reaches the meter.
    let mut processor = calls.borrow_mut().processor.take().ok_or("not adopted")?;
    let input: Vec<f32> = (0..256).flat_map(|_| [0.5, 0.0]).collect();
    let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
    processor.process(&input, 2, 0, &mut l, &mut r)?;
    app.update(Message::Tick);
    assert!(app.input_levels(track)[0] > -7.0);
    Ok(())
}

#[test]
fn test_device_lost_while_recording_falls_back_and_keeps_the_take() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    let track = vocal(&app)?;
    app.update(Message::Arm(track));
    app.update(Message::Seek(10_000));
    // These recording tests start capture at once.
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    for _ in 0..4 {
        block(&mut processor)?;
    }
    {
        let mut calls = calls.borrow_mut();
        calls.audio_error = Some("the device was unplugged".into());
        calls.lost = true;
    }
    app.update(Message::Tick);
    assert_eq!(calls.borrow().adopted, [None]);
    assert!(!app.is_recording());
    assert!(app.status().is_some_and(|s| s.starts_with("Audio stopped")));
    // Dropping the lost stream drops its processor, ending the takes.
    drop(processor);
    app.update(Message::Tick);
    let clips = &app.session().state().track(track).ok_or("no track")?.clips;
    let (_, take) = clips.last().ok_or("no take")?;
    assert_eq!((take.position, take.length), (10_000 - LATENCY, 4 * 256));
    Ok(())
}

#[test]
fn test_arming_after_an_unnoticed_unplug_recovers_first() -> Result<(), Box<dyn Error>> {
    let (mut app, processor, calls, _) = app()?;
    let track = vocal(&app)?;
    drop(processor);
    calls.borrow_mut().lost = true;
    app.update(Message::Arm(track));
    assert_eq!(calls.borrow().adopted, [None]);
    assert_eq!(calls.borrow().input, [true]);
    assert!(app.arming(track).is_some());
    Ok(())
}

#[test]
fn test_device_lost_while_playing_pauses_and_any_device_can_then_be_chosen()
-> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    app.update(Message::Seek(5000));
    app.update(Message::Play);
    for _ in 0..4 {
        block(&mut processor)?;
    }
    let held = app.engine().playhead();
    assert!(held > 5000);
    drop(processor);
    calls.borrow_mut().plugged.clear();
    {
        let mut calls = calls.borrow_mut();
        calls.audio_error = Some("Interface stopped responding".into());
        calls.lost = true;
    }
    app.update(Message::Tick);
    assert!(!app.engine().is_playing());
    assert_eq!(app.engine().playhead(), held);
    assert_eq!(
        app.status(),
        Some("Audio stopped: Interface stopped responding. Paused; now using Built-in.")
    );
    // Not refused as if still playing.
    let interface = app.device_choices()[1].clone();
    app.update(Message::Device(interface));
    assert_eq!(calls.borrow().device.as_deref(), Some("b"));
    // Stop still returns to where playback started.
    app.update(Message::Stop);
    assert_eq!(app.engine().playhead(), 5000);
    Ok(())
}

#[test]
fn test_device_can_change_while_paused() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::Device(app.device_choices()[1].clone()));
    assert_eq!(
        app.status(),
        Some("Pause or stop playback to change the audio device.")
    );
    app.update(Message::Pause);
    block(&mut processor)?;
    app.update(Message::Device(app.device_choices()[1].clone()));
    assert_eq!(calls.borrow().device.as_deref(), Some("b"));
    Ok(())
}

#[test]
fn test_typed_tempo_and_meter_are_steps_refused_while_playing() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, calls, _) = app()?;
    assert_eq!(app.session().state().tempo, project_model::Tempo::default());
    app.update(Message::TempoText("97.126".into()));
    // Not recorded until submitted or something else is done.
    assert!(!app.session().can_undo());
    app.update(Message::CommitTempo);
    assert_eq!(app.session().state().tempo.bpm, 97.13);
    app.update(Message::SetBeatsPerBar(6));
    app.update(Message::SetBeatUnit(8));
    let tempo = app.session().state().tempo;
    assert_eq!((tempo.beats_per_bar, tempo.beat_unit), (6, 8));
    assert!(calls.borrow().saves >= 1);
    // An out-of-range tempo is refused with a notice.
    app.update(Message::TempoText("400".into()));
    app.update(Message::Play);
    assert!(app.status().is_some_and(|s| s.contains("not a tempo")));
    block(&mut processor)?;
    // While playing, the meter cannot change.
    app.update(Message::SetBeatsPerBar(3));
    assert_eq!(app.session().state().tempo.beats_per_bar, 6);
    assert!(app.status().is_some_and(|s| s.contains("Stop playback")));
    app.update(Message::Stop);
    app.update(Message::Undo);
    app.update(Message::Undo);
    app.update(Message::Undo);
    assert_eq!(app.session().state().tempo, project_model::Tempo::default());
    Ok(())
}

#[test]
fn test_click_toggle_sound_and_level() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    assert!(!app.engine().click_on());
    app.update(Message::SetClick(true));
    assert!(app.engine().click_on());
    // The click is session state: nothing is saved.
    assert_eq!(calls.borrow().saves, 0);
    app.update(Message::SetClickSound(engine_bridge::ClickSound::Block));
    assert_eq!(calls.borrow().click.sound, engine_bridge::ClickSound::Block);
    for db in [-3.0, -12.0, -40.0] {
        app.update(Message::ClickLevel(db));
    }
    // Live, clamped, and remembered once on release.
    assert!((app.engine().click_gain() - 0.0631).abs() < 0.001);
    assert_eq!(calls.borrow().click_saves, 1);
    app.update(Message::ReleaseClickLevel);
    assert_eq!(calls.borrow().click_saves, 2);
    assert_eq!(calls.borrow().click.level_db, -24.0);
    assert!(app.status().is_none());
    Ok(())
}

#[test]
fn test_record_counts_in_then_places_the_take_at_the_playhead() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    let track = vocal(&app)?;
    // A bar of 4/4 at 300 BPM: 38 400 frames at 48 kHz, 150 blocks of 256.
    app.update(Message::TempoText("300".into()));
    app.update(Message::CommitTempo);
    app.update(Message::Arm(track));
    app.update(Message::Seek(10_000));
    app.update(Message::Record);
    assert!(app.is_recording());
    block(&mut processor)?;
    assert!(app.is_counting_in());
    for _ in 0..148 {
        block(&mut processor)?;
    }
    app.update(Message::Tick);
    assert!(app.is_counting_in());
    assert_eq!(app.engine().playhead(), 10_000);
    // The 150th block ends the count-in; capture starts with the next.
    block(&mut processor)?;
    assert!(!app.is_counting_in());
    for _ in 0..4 {
        block(&mut processor)?;
    }
    app.update(Message::Stop);
    block(&mut processor)?;
    app.update(Message::Tick);
    let clips = &app.session().state().track(track).ok_or("no track")?.clips;
    let (_, take) = clips.last().ok_or("no take")?;
    assert_eq!(
        (take.position, take.offset, take.length),
        (10_000 - LATENCY, 0, 4 * 256)
    );
    Ok(())
}

#[test]
fn test_grid_toggle_is_session_state() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    assert!(!app.grid());
    app.update(Message::SetGrid(true));
    assert!(app.grid());
    app.update(Message::SetGrid(false));
    assert!(!app.grid());
    assert_eq!(calls.borrow().saves, 0);
    assert!(!app.session().can_undo());
    Ok(())
}

#[test]
fn test_click_dialog_stays_open_for_its_own_controls() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::OpenMenu(Menu::Click));
    for message in [
        Message::SetClick(true),
        Message::TempoText("90".into()),
        Message::CommitTempo,
        Message::SetBeatsPerBar(3),
        Message::SetBeatUnit(8),
        Message::SetClickSound(engine_bridge::ClickSound::Stick),
        Message::ClickLevel(-6.0),
        Message::ReleaseClickLevel,
        Message::SetCountIn(2),
    ] {
        app.update(message.clone());
        assert_eq!(app.menu(), Some(Menu::Click), "{message:?}");
    }
    // The click button is lit while the click is on; switching it is the dialog's.
    assert!(app.engine().click_on());
    let tempo = app.session().state().tempo;
    assert_eq!(
        (tempo.bpm, tempo.beats_per_bar, tempo.beat_unit),
        (90.0, 3, 8)
    );
    // Anything else closes it, as does pressing the click button again.
    app.update(Message::ZoomIn);
    assert_eq!(app.menu(), None);
    app.update(Message::OpenMenu(Menu::Click));
    app.update(Message::OpenMenu(Menu::Click));
    assert_eq!(app.menu(), None);
    // Outside the dialog, the same messages still close a menu.
    app.update(Message::OpenMenu(Menu::App));
    app.update(Message::SetClick(false));
    assert_eq!(app.menu(), None);
    Ok(())
}

#[test]
fn test_a_device_the_system_converts_for_is_pointed_out() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let speakers = DeviceChoice {
        id: "speakers".into(),
        name: "Speakers".into(),
        converts_to: Some(44_100),
    };
    calls.borrow_mut().plugged.push(speakers.clone());
    app.update(Message::OpenMenu(Menu::Device));
    let _ = app.view();
    assert_eq!(app.status(), None, "it is not in use");
    app.update(Message::Device(speakers));
    assert_eq!(
        app.status(),
        Some("Speakers runs at 44.1 kHz: the system converts this project's 48 kHz for it.")
    );
    let built_in = app.device_choices()[0].clone();
    app.update(Message::Device(built_in));
    assert_eq!(app.status(), None);
    Ok(())
}

#[test]
fn test_device_menu_rereads_the_devices_when_opened() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, calls, _) = app()?;
    let before = app.device_choices().len();
    calls.borrow_mut().plugged.push(DeviceChoice {
        id: "usb".into(),
        name: "USB Interface".into(),
        converts_to: None,
    });
    app.update(Message::OpenMenu(Menu::Device));
    assert_eq!(app.menu(), Some(Menu::Device));
    assert_eq!(app.device_choices().len(), before + 1);
    Ok(())
}

/// The app's only curve, with its points.
fn only_curve(
    app: &App,
) -> Result<(project_model::CurveId, Vec<modulation::Point>), Box<dyn Error>> {
    let lane = app.session().state().curves.first().ok_or("no curve")?;
    Ok((lane.id, lane.curve.points().to_vec()))
}

/// A press on curve lane `curve`, 1000 pixels wide.
fn curve_press(
    curve: project_model::CurveId,
    frame: f64,
    value: f32,
    hit: Option<debussy_ui::Grab>,
) -> Message {
    Message::CurvePress {
        curve,
        frame,
        value,
        hit,
        width: 1000.0,
    }
}

#[test]
fn test_add_curve_adds_curve_1_and_is_refused_while_playing() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let lane = app.session().state().curves.first().ok_or("no curve")?;
    assert_eq!(lane.name, "Curve 1");
    assert_eq!(lane.curve.points(), [modulation::Point::new(0, 0.5)]);
    app.update(Message::AddCurve);
    assert_eq!(app.session().state().curves[1].name, "Curve 2");
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(Message::AddCurve);
    assert_eq!(app.session().state().curves.len(), 2);
    assert_eq!(app.status(), Some("Stop playback to add a curve."));
    Ok(())
}

#[test]
fn test_curve_rename_and_delete_are_steps() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(Message::StartRename(Renaming::Curve(curve)));
    app.update(Message::RenameText("Swell".into()));
    app.update(Message::FinishRename);
    assert_eq!(app.session().state().curves[0].name, "Swell");
    app.update(Message::Undo);
    assert_eq!(app.session().state().curves[0].name, "Curve 1");
    app.update(Message::DeleteCurve(curve));
    assert!(app.session().state().curves.is_empty());
    app.update(Message::Undo);
    assert_eq!(app.session().state().curves.len(), 1);
    Ok(())
}

#[test]
fn test_curve_press_on_an_empty_lane_adds_a_point_in_one_step() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(curve_press(curve, 1000.2, 0.52, None));
    let (_, points) = only_curve(&app)?;
    assert_eq!(points.len(), 2);
    assert_eq!((points[1].frame, points[1].value), (1000, 0.52));
    assert_eq!(app.curve_point(), Some((curve, 1)));
    app.update(Message::Undo);
    assert_eq!(only_curve(&app)?.1.len(), 1);
    // While playing, a press on a point only selects it, and adding is refused.
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(curve_press(
        curve,
        0.0,
        0.5,
        Some(debussy_ui::Grab::Anchor(0)),
    ));
    assert_eq!(app.curve_point(), Some((curve, 0)));
    assert!(!app.is_dragging());
    assert_eq!(app.status(), Some("Stop playback to edit curves."));
    app.update(curve_press(curve, 500.0, 0.5, None));
    assert_eq!(only_curve(&app)?.1.len(), 1);
    Ok(())
}

#[test]
fn test_curve_press_away_from_the_line_seeks_instead_of_adding() -> Result<(), Box<dyn Error>> {
    let (mut app, mut processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    let revision = app.session().revision();
    // The curve is flat at 0.5; on a 128-pixel lane, 8 pixels is 0.0625.
    app.update(curve_press(curve, 2000.0, 0.5 + 9.0 / 128.0, None));
    assert_eq!(app.session().revision(), revision);
    assert_eq!(app.return_point(), 2000);
    app.update(curve_press(curve, 3000.0, 0.5 - 9.0 / 128.0, None));
    assert_eq!(app.return_point(), 3000);
    // Within 8 pixels it adds a point and does not seek.
    app.update(curve_press(curve, 4000.0, 0.5 + 7.0 / 128.0, None));
    assert_eq!(only_curve(&app)?.1.len(), 2);
    assert_eq!(app.return_point(), 3000);
    // Seeking is allowed while playing.
    app.update(Message::Play);
    block(&mut processor)?;
    app.update(curve_press(curve, 1000.0, 0.95, None));
    assert_eq!(app.return_point(), 1000);
    assert_eq!(only_curve(&app)?.1.len(), 2);
    Ok(())
}

#[test]
fn test_curve_anchor_drag_is_one_step_recorded_on_release() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(curve_press(curve, 1000.0, 0.5, None));
    let revision = app.session().revision();
    app.update(curve_press(
        curve,
        1000.0,
        0.5,
        Some(debussy_ui::Grab::Anchor(1)),
    ));
    assert!(app.is_dragging());
    for (frame, value) in [(1100.0, 0.3), (1200.0, 0.75)] {
        app.update(Message::CurveMove {
            frame,
            value,
            alt: false,
        });
    }
    // Shown, not yet recorded.
    assert_eq!(app.session().revision(), revision);
    assert_eq!(only_curve(&app)?.1[1].frame, 1000);
    app.update(Message::LaneRelease);
    assert!(!app.is_dragging());
    let (_, points) = only_curve(&app)?;
    assert_eq!((points[1].frame, points[1].value), (1200, 0.75));
    app.update(Message::Undo);
    assert_eq!(only_curve(&app)?.1[1].frame, 1000);
    Ok(())
}

#[test]
fn test_curve_handle_drag_keeps_the_last_valid_shape() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(curve_press(curve, 900.0, 0.5, None));
    let before = only_curve(&app)?.1[1].in_handle;
    app.update(curve_press(
        curve,
        600.0,
        0.25,
        Some(debussy_ui::Grab::In(1)),
    ));
    // 100 frames further back: valid. Then past the anchor: refused, so it stays.
    app.update(Message::CurveMove {
        frame: 500.0,
        value: 0.25,
        alt: false,
    });
    app.update(Message::CurveMove {
        frame: 1000.0,
        value: 0.25,
        alt: false,
    });
    app.update(Message::LaneRelease);
    let after = only_curve(&app)?.1[1].in_handle;
    assert!((after.d_frame - (before.d_frame - 100.0)).abs() < 1e-9);
    Ok(())
}

#[test]
fn test_delete_removes_the_selected_curve_point() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(curve_press(curve, 1000.0, 0.5, None));
    app.update(Message::DeleteRange);
    assert_eq!(only_curve(&app)?.1, [modulation::Point::new(0, 0.5)]);
    assert_eq!(app.curve_point(), None);
    Ok(())
}

#[test]
fn test_curve_lanes_line_up_with_the_boards_curve_pins() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    let centres = app.curve_centres();
    // Below the mono track's header and lane: its own header, then half its lane.
    assert_eq!(centres, [(curve, 26.0 + 128.0 + 26.0 + 64.0)]);
    let board = app.board(iced::Size::new(400.0, 400.0));
    let pin = debussy_ui::Pin {
        endpoint: project_model::Endpoint::Curve(curve),
        output: true,
        port: 0,
        side: None,
    };
    assert_eq!(board.pins.get(&pin).map(|p| p.y), Some(centres[0].1));
    Ok(())
}

#[test]
fn test_curve_wires_only_to_a_curve_port_and_drives_the_slider() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, mixer) = app()?;
    app.update(Message::AddCurve);
    let (curve, _) = only_curve(&app)?;
    app.update(Message::StepMixerChannels(mixer, 1));
    app.update(Message::Select(Some(Selection::Node(mixer))));
    app.update(Message::Dialog(DialogMessage::TogglePort(GAIN.to_owned())));
    assert_eq!(curve_ports(&app, mixer), [(GAIN.to_owned(), 1)]);
    let from = debussy_ui::Pin {
        endpoint: project_model::Endpoint::Curve(curve),
        output: true,
        port: 0,
        side: None,
    };
    let audio = debussy_ui::Pin {
        endpoint: project_model::Endpoint::Node(mixer),
        output: false,
        port: 1,
        side: None,
    };
    let connections = app.session().state().connections.len();
    app.update(Message::StartWire(from));
    app.update(Message::FinishWire(Some(audio)));
    assert_eq!(app.session().state().connections.len(), connections);
    let port = debussy_ui::Pin {
        endpoint: project_model::Endpoint::CurvePort(mixer, 1),
        port: 0,
        ..audio
    };
    app.update(Message::StartWire(from));
    app.update(Message::FinishWire(Some(port)));
    assert_eq!(app.session().state().curve_into(mixer, 1), Some(curve));
    // The slider shows the curve's value at the playhead, mapped into the gain's range.
    let infos = audio_effects::mixer_parameter_infos(1);
    let info = infos.iter().find(|i| i.name == GAIN).ok_or("no gain")?;
    let driven = signal_graph::map_to_parameter(0.5, info);
    assert_eq!(app.parameter_value(mixer, GAIN), driven);
    // Dragging and arrows leave the model alone while it is driven.
    let revision = app.session().revision();
    app.update(Message::Dialog(DialogMessage::Slide {
        node: mixer,
        name: GAIN.to_owned(),
        value: -3.0,
    }));
    app.update(Message::Dialog(DialogMessage::Release));
    app.update(Message::Dialog(DialogMessage::SetFocus(Some(
        DialogFocus::Mixer(MixerFocus::Gain(0)),
    ))));
    app.update(Message::Dialog(DialogMessage::FocusAdjust(1)));
    assert_eq!(app.session().revision(), revision);
    assert_eq!(app.parameter_value(mixer, GAIN), driven);
    // Taking the port away unwires it, and the slider shows the model's value again.
    app.update(Message::Dialog(DialogMessage::TogglePort(GAIN.to_owned())));
    assert_eq!(app.session().state().curve_into(mixer, 1), None);
    assert_eq!(app.parameter_value(mixer, GAIN), 0.0);
    app.update(Message::Undo);
    assert_eq!(app.session().state().curve_into(mixer, 1), Some(curve));
    Ok(())
}

#[test]
fn test_wire_points_are_added_dragged_and_deleted_as_steps() -> Result<(), Box<dyn Error>> {
    use debussy_ui::{Grip, Selection};
    use project_model::{Position, WireHandle, WirePoint, WireShape};
    let (mut app, _processor, _, _) = app()?;
    let wire = app
        .session()
        .state()
        .connections
        .first()
        .ok_or("no connection")?
        .id;
    let point = |x: f32| WirePoint {
        at: Position { x, y: 200.0 },
        in_handle: WireHandle { dx: -20.0, dy: 0.0 },
        out_handle: WireHandle { dx: 20.0, dy: 0.0 },
    };
    let shape = |points| WireShape {
        points,
        ..WireShape::default()
    };
    let shape_of = |app: &App| {
        app.session()
            .state()
            .connection(wire)
            .map(|c| c.shape.clone())
    };
    // Adding is one step and selects the new point.
    app.update(Message::AddWirePoint(wire, shape(vec![point(100.0)]), 0));
    assert_eq!(shape_of(&app), Some(shape(vec![point(100.0)])));
    assert_eq!(app.selection(), Some(Selection::Grip(wire, Grip::Point(0))));
    // A drag shows live and records one step on drop.
    app.update(Message::DragShape(wire, shape(vec![point(150.0)])));
    assert_eq!(shape_of(&app), Some(shape(vec![point(100.0)])));
    app.update(Message::Drop);
    assert_eq!(shape_of(&app), Some(shape(vec![point(150.0)])));
    // Delete removes the selected point and leaves the wire selected.
    app.update(Message::DeleteSelection);
    assert_eq!(shape_of(&app), Some(WireShape::default()));
    assert_eq!(app.selection(), Some(Selection::Wire(wire)));
    app.update(Message::Undo);
    app.update(Message::Undo);
    assert_eq!(shape_of(&app), Some(shape(vec![point(100.0)])));
    Ok(())
}

/// A 256-frame block run at host time `BASE + block × PERIOD`, as a device would.
fn block_at(processor: &mut Processor, block: u64) -> Result<(), Box<dyn Error>> {
    let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
    processor.process(&[], 0, MIDI_BASE + block * MIDI_PERIOD, &mut l, &mut r)?;
    Ok(())
}

/// The first block's host time, and a 256-frame block's length, in nanoseconds.
const MIDI_BASE: u64 = 1_000_000_000;
const MIDI_PERIOD: u64 = 256 * 1_000_000_000 / 48_000;

/// The host time at which a message lands at frame `frame` of block `block`.
fn landing(block: u64, frame: u64) -> u64 {
    MIDI_BASE + block * MIDI_PERIOD - MIDI_PERIOD + frame * 20_834
}

#[test]
fn test_midi_input_held_by_another_program_is_said_on_the_status_line() -> Result<(), Box<dyn Error>>
{
    let mut session = Session::new_project();
    let keys = session.add_midi_track("Keys")?;
    let (mut app, _processor, calls, _) = app_over(&session, None)?;
    let midi = calls.borrow().midi.clone();
    midi.add_endpoint("kb", "Keyboard", MidiDirection::Input);
    app.update(Message::Arm(keys));
    assert_eq!(app.status(), None);
    midi.hold("kb");
    app.update(Message::Tick);
    let said = app.status().unwrap_or_default();
    assert!(said.contains("another program"), "{said:?}");
    Ok(())
}

#[test]
fn test_record_midi_places_one_clip_of_the_notes_played() -> Result<(), Box<dyn Error>> {
    let mut session = Session::new_project();
    session.add_track("Vocal", Layout::Mono)?;
    let keys = session.add_midi_track("Keys")?;
    let (mut app, mut processor, calls, _) = app_over(&session, None)?;
    let midi = calls.borrow().midi.clone();
    midi.add_endpoint("kb", "Keyboard", MidiDirection::Input);
    app.update(Message::Arm(keys));
    // Monitored on the first MIDI input, without opening the audio device's inputs.
    assert_eq!(app.midi_arming(keys), Some((true, Some("kb"))));
    assert!(
        app.is_armed(keys),
        "the Arm toggle shows a MIDI track armed"
    );
    assert_eq!(app.arming(keys), None, "it has no audio input choice");
    assert_eq!(calls.borrow().midi_opened, ["kb"]);
    assert!(calls.borrow().input.is_empty());
    assert!(app.can_record());
    app.update(Message::Seek(10_000));
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    assert!(app.is_recording());
    // Re-arming with the take's sink kept the input open rather than reopening it.
    assert_eq!(calls.borrow().midi_opened, ["kb"]);
    let note = |host_nanos, bytes: &[u8]| midi.inject_bytes("kb", host_nanos, bytes);
    note(landing(1, 10), &[0x90, 60, 100]);
    note(landing(3, 0), &[0x80, 60, 0]);
    note(landing(3, 5), &[0xE0, 0, 64]);
    for k in 0..4 {
        block_at(&mut processor, k)?;
    }
    app.update(Message::Tick);
    assert!(app.midi_active(keys));
    app.update(Message::Stop);
    block_at(&mut processor, 4)?;
    app.update(Message::Tick);
    assert!(app.can_record());
    assert!(calls.borrow().kept.is_empty(), "no audio files");
    // The crash marker named the take's journal, which went once the take was placed.
    assert_eq!(
        calls.borrow().marked,
        [PassMarker {
            device_latency: LATENCY,
            midi_latency: MIDI_LATENCY,
            tracks: vec![(keys, vec!["take-0.midilog".into()])],
        }]
    );
    assert_eq!(calls.borrow().discarded, ["take-0.midilog"]);
    assert_eq!(calls.borrow().marker_clears, 1);
    let clips = &app.session().state().track(keys).ok_or("no track")?.clips;
    let (_, take) = clips.last().ok_or("no take")?;
    assert_eq!(
        (take.position, take.offset, take.length),
        (10_000 - MIDI_LATENCY, 0, 4 * 256)
    );
    let Source::Midi(sequence) = &take.source else {
        return Err("not a MIDI clip".into());
    };
    let notes: Vec<(u64, u64, u8)> = sequence
        .notes()
        .iter()
        .map(|n| (n.start, n.length, n.pitch))
        .collect();
    assert_eq!(notes, [(256 + 10, 3 * 256 - 256 - 10, 60)]);
    app.update(Message::Undo);
    assert!(
        app.session()
            .state()
            .track(keys)
            .ok_or("no track")?
            .clips
            .is_empty()
    );
    assert!(!app.session().can_undo(), "added as one step");
    Ok(())
}

#[test]
fn test_record_midi_without_notes_adds_nothing() -> Result<(), Box<dyn Error>> {
    let mut session = Session::new_project();
    let keys = session.add_midi_track("Keys")?;
    let (mut app, mut processor, calls, _) = app_over(&session, None)?;
    app.update(Message::Arm(keys));
    assert_eq!(app.status(), Some("No MIDI input is connected."));
    assert_eq!(app.midi_arming(keys), Some((true, None)));
    app.update(Message::SetCountIn(0));
    app.update(Message::Record);
    for k in 0..2 {
        block_at(&mut processor, k)?;
    }
    app.update(Message::Stop);
    block_at(&mut processor, 2)?;
    app.update(Message::Tick);
    assert!(!app.session().can_undo());
    assert_eq!(calls.borrow().marker_clears, 1);
    // Disarming forgets the track.
    app.update(Message::Arm(keys));
    assert_eq!(app.midi_arming(keys), None);
    Ok(())
}

/// The fixture's project plus a MIDI track holding one clip at frame 0, 24 000 frames long,
/// with notes at 1 000, 7 000 and 13 000 (pitches 60, 62 and 64); and the MIDI track's id. At
/// 120 BPM and 48 kHz a sixteenth note is 6 000 frames.
fn app_with_midi() -> Result<(Fixture, TrackId), Box<dyn Error>> {
    let mut session = Session::new_project();
    session.add_track("Vocal", Layout::Mono)?;
    let track = session.add_midi_track("Keys")?;
    let note = |start, pitch| project_model::Note {
        start,
        length: 500,
        channel: 0,
        pitch,
        velocity: 100,
    };
    let notes = vec![note(1_000, 60), note(7_000, 62), note(13_000, 64)];
    let sequence = project_model::Sequence::new(24_000, notes, Vec::new())?;
    let clip = Clip::new(Source::Midi(Arc::new(sequence)), 0, 24_000, 0);
    session.add_clip(track, clip)?;
    Ok((app_over(&session, None)?, track))
}

/// The note starts of the first clip on `track`.
fn note_starts(app: &App, track: TrackId) -> Vec<u64> {
    match app
        .session()
        .state()
        .track(track)
        .map(|t| &t.clips[0].1.source)
    {
        Some(Source::Midi(sequence)) => sequence.notes().iter().map(|n| n.start).collect(),
        _ => Vec::new(),
    }
}

/// Selects frames `from..to` on `track` by dragging across its lane.
fn select(app: &mut App, track: TrackId, from: u64, to: u64) {
    app.update(Message::LanePress {
        track,
        frame: from,
        extend: false,
    });
    app.update(Message::LaneDrag { track, frame: to });
    app.update(Message::LaneRelease);
}

#[test]
fn test_midi_lane_draws_note_bars_at_their_columns() -> Result<(), Box<dyn Error>> {
    let ((app, _processor, _, _), track) = app_with_midi()?;
    let lanes = app
        .lanes()
        .iter()
        .find(|(id, _)| *id == track)
        .map(|(_, lanes)| lanes)
        .ok_or("no MIDI lanes")?;
    assert_eq!(lanes.len(), 1);
    let notes = lanes[0].midi.as_ref().ok_or("not a MIDI lane")?;
    let (start, spc) = (app.view_start(), app.samples_per_column() as f32);
    let columns: Vec<f32> = notes.notes.iter().map(|n| n.x0).collect();
    let want: Vec<f32> = [1_000u64, 7_000, 13_000]
        .iter()
        .map(|&f| (f - start) as f32 / spc)
        .collect();
    assert_eq!(columns, want);
    assert_eq!(
        notes.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [60, 62, 64]
    );
    // The audio track's lane has none.
    assert!(
        app.lanes()
            .iter()
            .all(|(id, l)| *id == track || l[0].midi.is_none())
    );
    Ok(())
}

#[test]
fn test_quantize_dialog_moves_notes_as_one_step() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), track) = app_with_midi()?;
    // Nothing selected: Q does nothing.
    app.update(Message::OpenQuantize);
    assert_eq!(app.menu(), None);
    select(&mut app, track, 0, 24_000);
    app.update(Message::OpenQuantize);
    assert_eq!(app.menu(), Some(Menu::Quantize));
    // The dialog's choices leave it open.
    app.update(Message::QuantizeGrid(project_model::Grid::Sixteenth));
    app.update(Message::QuantizeStrength(100.0));
    assert_eq!(app.menu(), Some(Menu::Quantize));
    let before = app.session().state().clone();
    app.update(Message::Quantize);
    assert_eq!(app.menu(), None);
    assert_eq!(note_starts(&app, track), [0, 6_000, 12_000]);
    assert_eq!(app.status(), Some("Quantized 3 notes."));
    app.update(Message::Undo);
    assert_eq!(app.session().state(), &before);
    assert_eq!(note_starts(&app, track), [1_000, 7_000, 13_000]);
    Ok(())
}

#[test]
fn test_quantize_strength_snaps_to_steps_and_is_remembered() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), track) = app_with_midi()?;
    select(&mut app, track, 0, 24_000);
    app.update(Message::OpenQuantize);
    app.update(Message::QuantizeStrength(48.0));
    app.update(Message::QuantizeGrid(project_model::Grid::Beat));
    let settings = app.quantize_settings();
    assert_eq!(settings.strength, 50.0);
    assert_eq!(settings.grid, project_model::Grid::Beat);
    app.update(Message::Quantize);
    // Beat lines are 24 000 apart: 1 000 → 500, 7 000 → 3 500, 13 000 → 18 500.
    assert_eq!(note_starts(&app, track), [500, 3_500, 18_500]);
    app.update(Message::OpenQuantize);
    assert_eq!(app.quantize_settings(), settings);
    Ok(())
}

#[test]
fn test_quantize_outside_the_notes_says_so() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), track) = app_with_midi()?;
    select(&mut app, track, 16_000, 23_000);
    let revision = app.session().revision();
    app.update(Message::Quantize);
    assert_eq!(app.status(), Some("No notes in the selection."));
    assert_eq!(app.session().revision(), revision);
    Ok(())
}

#[test]
fn test_instrument_menu_wires_the_synth_and_undo_removes_it() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, mixer), track) = app_with_midi()?;
    app.update(Message::SetInstrument(track, "synth"));
    assert_eq!(app.status(), None);
    let state = app.session().state();
    let synth = state
        .connections_of(Endpoint::Track(track))
        .find_map(|c| c.to.node())
        .ok_or("the track feeds nothing")?;
    assert!(matches!(
        state.node(synth).map(|n| &n.kind),
        Some(NodeKind::Instrument { kind, .. }) if kind == "synth"
    ));
    assert!(
        state
            .connections
            .iter()
            .any(|c| c.from == Endpoint::Node(synth) && c.to == Endpoint::Node(mixer))
    );
    app.update(Message::Undo);
    assert!(app.session().state().node(synth).is_none());
    assert_eq!(
        app.session()
            .state()
            .connections_of(Endpoint::Track(track))
            .count(),
        0
    );
    Ok(())
}

/// The zones of sampler `node`.
fn zones_of(app: &App, node: NodeId) -> Vec<project_model::SampleZone> {
    match app.session().state().node(node).map(|n| &n.kind) {
        Some(NodeKind::Instrument { zones, .. }) => zones.clone(),
        _ => Vec::new(),
    }
}

/// The fixture with a sampler on its MIDI track, and the sampler's id.
fn app_with_sampler() -> Result<(Fixture, NodeId), Box<dyn Error>> {
    let ((mut app, processor, calls, mixer), track) = app_with_midi()?;
    app.update(Message::SetInstrument(track, project_model::SAMPLER_KIND));
    let sampler = app
        .session()
        .state()
        .connections_of(Endpoint::Track(track))
        .find_map(|c| c.to.node())
        .ok_or("the track feeds nothing")?;
    Ok(((app, processor, calls, mixer), sampler))
}

#[test]
fn test_add_sample_and_kit_import_and_add_zones_in_one_step() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, calls, _), sampler) = app_with_sampler()?;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: false,
    }));
    let zones = zones_of(&app, sampler);
    assert_eq!(zones.len(), 1);
    assert_eq!((zones[0].low, zones[0].root), (48, 48));
    assert_eq!(zones[0].mode, project_model::ZoneMode::Gated);
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: true,
    }));
    // Drums by name on their General MIDI keys, the hats choking each other, the unknown file
    // above the drum map.
    let keys: Vec<(u8, Option<u8>)> = zones_of(&app, sampler)
        .iter()
        .map(|z| (z.low, z.choke))
        .collect();
    assert_eq!(
        keys,
        [
            (48, None),
            (36, None),
            (38, None),
            (42, Some(1)),
            (46, Some(1)),
            (82, None)
        ]
    );
    assert_eq!(app.status(), Some("Added 5 samples."));
    let alert = app.alert().ok_or("no alert for the skipped file")?;
    assert!(
        alert
            .text()
            .ends_with("• long: a sample can be at most 60 seconds long"),
        "{}",
        alert.text()
    );
    // Selecting the text to copy it leaves the alert and the status line as they are.
    app.update(Message::AlertAction(
        iced::widget::text_editor::Action::SelectAll,
    ));
    assert_eq!(app.status(), Some("Added 5 samples."));
    let alert = app.alert().ok_or("the alert closed")?;
    assert_eq!(alert.title, "Some files were skipped");
    assert_eq!(
        alert.items,
        ["long: a sample can be at most 60 seconds long"]
    );
    app.update(Message::DismissAlert);
    assert!(app.alert().is_none());
    assert_eq!(calls.borrow().sample_imports, [false, true]);
    // The kit was one undo step.
    app.update(Message::Undo);
    assert_eq!(zones_of(&app, sampler).len(), 1);
    Ok(())
}

#[test]
fn test_zone_edits_and_removal_are_undo_steps() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), sampler) = app_with_sampler()?;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: true,
    }));
    // The fake kit skips a file; close the alert, which takes the shortcuts while open.
    app.update(Message::DismissAlert);
    let mut hat = zones_of(&app, sampler)[2].clone();
    hat.choke = Some(2);
    hat.high = 45;
    app.update(Message::Dialog(DialogMessage::SetZone {
        node: sampler,
        index: 2,
        zone: hat.clone(),
    }));
    assert_eq!(zones_of(&app, sampler)[2], hat);
    app.update(Message::Dialog(DialogMessage::RemoveZone {
        node: sampler,
        index: 0,
    }));
    let names: Vec<String> = zones_of(&app, sampler)
        .iter()
        .flat_map(|z| z.file.files().map(|f| f.name.clone()).collect::<Vec<_>>())
        .collect();
    assert_eq!(
        names,
        ["snare.wav", "Hats-closed.wav", "Hats-open.wav", "vox.wav"]
    );
    app.update(Message::Undo);
    assert_eq!(zones_of(&app, sampler).len(), 5);
    app.update(Message::Undo);
    assert_eq!(zones_of(&app, sampler)[2].choke, Some(1));
    // A bad zone is refused and leaves the project as it was.
    let revision = app.session().revision();
    let backwards = project_model::SampleZone {
        low: 40,
        high: 30,
        ..hat
    };
    app.update(Message::Dialog(DialogMessage::SetZone {
        node: sampler,
        index: 0,
        zone: backwards,
    }));
    assert_eq!(app.session().revision(), revision);
    assert!(app.status().is_some());
    Ok(())
}

#[test]
fn test_choosing_another_instrument_removes_the_zones() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), track) = app_with_midi()?;
    app.update(Message::SetInstrument(track, project_model::SAMPLER_KIND));
    let sampler = app
        .session()
        .state()
        .connections_of(Endpoint::Track(track))
        .find_map(|c| c.to.node())
        .ok_or("no sampler")?;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: false,
    }));
    app.update(Message::SetInstrument(track, "synth"));
    assert!(app.session().state().node(sampler).is_none());
    assert!(
        app.session()
            .referenced_files()
            .iter()
            .all(|f| *f != "piano.wav")
    );
    Ok(())
}

#[test]
fn test_a_refused_kit_folder_pops_up_its_reason() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, calls, _), sampler) = app_with_sampler()?;
    let reason =
        "The folder and its subfolders hold 300 audio files, but a sampler holds at most 128.";
    calls.borrow_mut().sample_result = Some(Err(reason.into()));
    let revision = app.session().revision();
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: true,
    }));
    let alert = app.alert().ok_or("no alert")?;
    assert_eq!(alert.title, "Kit not added");
    assert_eq!(alert.message, reason);
    assert_eq!(app.session().revision(), revision);
    // Escape dismisses it, and nothing else happens.
    app.update(Message::ClearRange);
    assert!(app.alert().is_none());
    Ok(())
}

#[test]
fn test_a_kit_that_would_pass_the_zone_limit_is_refused_with_a_reason() -> Result<(), Box<dyn Error>>
{
    let ((mut app, _processor, calls, _), sampler) = app_with_sampler()?;
    // 126 zones, then a kit of five: over the 128 a sampler holds.
    for _ in 0..126 {
        app.update(Message::Dialog(DialogMessage::AddSamples {
            node: sampler,
            kit: false,
        }));
    }
    assert_eq!(zones_of(&app, sampler).len(), 126);
    calls.borrow_mut().sample_result = None;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: true,
    }));
    assert_eq!(zones_of(&app, sampler).len(), 126);
    let alert = app.alert().ok_or("no alert")?;
    assert_eq!(alert.title, "Kit not added");
    assert!(alert.message.contains("has 126 zones"), "{}", alert.message);
    assert!(alert.message.contains("at most 128"), "{}", alert.message);
    // Enter dismisses it.
    app.update(Message::Dialog(DialogMessage::FocusPress));
    assert!(app.alert().is_none());
    Ok(())
}

#[test]
fn test_a_sample_that_cannot_be_added_says_why() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, calls, _), sampler) = app_with_sampler()?;
    calls.borrow_mut().sample_result = Some(Ok(SampleImport {
        imported: Vec::new(),
        skipped: vec!["huge: a sample can be at most 60 seconds long".into()],
    }));
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: false,
    }));
    let alert = app.alert().ok_or("no alert")?;
    assert_eq!(alert.title, "Sample not added");
    assert_eq!(alert.message, "The file could not be added.");
    assert_eq!(alert.items.len(), 1);
    assert!(zones_of(&app, sampler).is_empty());
    Ok(())
}

#[test]
fn test_an_open_alert_keeps_undo_and_delete_from_the_project() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), sampler) = app_with_sampler()?;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: true,
    }));
    assert!(app.alert().is_some());
    let revision = app.session().revision();
    app.update(Message::Undo);
    app.update(Message::DeleteRange);
    assert_eq!(app.session().revision(), revision);
    assert!(app.alert().is_some());
    Ok(())
}

#[test]
fn test_zone_tune_is_an_undo_step() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, _, _), sampler) = app_with_sampler()?;
    app.update(Message::Dialog(DialogMessage::AddSamples {
        node: sampler,
        kit: false,
    }));
    let tuned = project_model::SampleZone {
        tune: -5,
        ..zones_of(&app, sampler)[0].clone()
    };
    app.update(Message::Dialog(DialogMessage::SetZone {
        node: sampler,
        index: 0,
        zone: tuned,
    }));
    assert_eq!(zones_of(&app, sampler)[0].tune, -5);
    app.update(Message::Undo);
    assert_eq!(zones_of(&app, sampler)[0].tune, 0);
    Ok(())
}

/// Drags node `node` on the board canvas with real mouse events so its corner lands at `to`,
/// holding ⌥ if `alt`, feeding every message the canvas publishes to `app` as the window would.
fn drag_node_on_board(
    app: &mut App,
    node: NodeId,
    to: iced::Point,
    alt: bool,
) -> Result<(), Box<dyn Error>> {
    use iced::keyboard::{self, Modifiers};
    use iced::widget::canvas::{self, Program};
    use iced::{Rectangle, mouse};
    let size = iced::Size::new(800.0, 600.0);
    let bounds = Rectangle::new(iced::Point::ORIGIN, size);
    let rect = node_rect(app, node)?;
    let grab = iced::Vector::new(rect.width / 2.0, rect.height / 2.0);
    let (from, to) = (rect.position() + grab, to + grab);
    let nudged = from + iced::Vector::new(1.0, 1.0);
    let modifiers = if alt {
        Modifiers::ALT
    } else {
        Modifiers::empty()
    };
    let events = [
        (
            from,
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
        ),
        (
            from,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        ),
        (
            nudged,
            canvas::Event::Mouse(mouse::Event::CursorMoved { position: nudged }),
        ),
        (
            to,
            canvas::Event::Mouse(mouse::Event::CursorMoved { position: to }),
        ),
        (
            to,
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ),
    ];
    let mut state = debussy_ui::BoardState::default();
    for (point, event) in events {
        let view = app.board_view(size);
        let action = view.update(&mut state, &event, bounds, mouse::Cursor::Available(point));
        if let Some(message) = action.and_then(|a| a.into_inner().0) {
            app.update(message);
        }
    }
    Ok(())
}

/// Node `node`'s box on the board.
fn node_rect(app: &App, node: NodeId) -> Result<iced::Rectangle, Box<dyn Error>> {
    Ok(app
        .board(iced::Size::new(800.0, 600.0))
        .nodes
        .iter()
        .find(|n| n.id == node)
        .ok_or("node not on the board")?
        .rect)
}

/// The connections from `from` to `to`, by their ports and sides.
fn joined(app: &App, from: NodeId, to: NodeId) -> Vec<project_model::Connection> {
    app.session()
        .state()
        .connections
        .iter()
        .filter(|c| {
            c.from == project_model::Endpoint::Node(from)
                && c.to == project_model::Endpoint::Node(to)
        })
        .cloned()
        .collect()
}

/// Two effects, A placed at (300, 300) and B dragged against its right edge, a little off.
fn butted_pair(app: &mut App) -> Result<(NodeId, NodeId), Box<dyn Error>> {
    let a = add_effect(app, "parametric-eq")?;
    let b = add_effect(app, "parametric-eq")?;
    app.update(Message::Select(None));
    drag_node_on_board(app, a, iced::Point::new(300.0, 300.0), false)?;
    let near = iced::Point::new(300.0 + debussy_ui::NODE_WIDTH + 4.0, 303.0);
    drag_node_on_board(app, b, near, false)?;
    Ok((a, b))
}

#[test]
fn test_dragging_an_effect_against_another_snaps_and_joins_them() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let a = add_effect(&mut app, "parametric-eq")?;
    let b = add_effect(&mut app, "parametric-eq")?;
    app.update(Message::Select(None));
    let a_at = node_rect(&app, a)?.position();
    let near = a_at + iced::Vector::new(debussy_ui::NODE_WIDTH + 5.0, -4.0);
    drag_node_on_board(&mut app, b, near, false)?;
    assert_eq!(app.status(), None);
    // B sits flush against A, and A, placed automatically, is kept where it was.
    let position = |app: &App, n| app.session().state().node(n).and_then(|n| n.position);
    assert_eq!(
        position(&app, b),
        Some(project_model::Position {
            x: a_at.x + debussy_ui::NODE_WIDTH,
            y: a_at.y,
        })
    );
    assert_eq!(
        position(&app, a),
        Some(project_model::Position {
            x: a_at.x,
            y: a_at.y
        })
    );
    let wires = joined(&app, a, b);
    assert_eq!(wires.len(), 1);
    assert_eq!((wires[0].from_side, wires[0].to_side), (None, None));
    // Drawn as joints, with no wire between them.
    let board = app.board(iced::Size::new(800.0, 600.0));
    assert_eq!(board.joins.len(), 2);
    // One step undoes it all.
    app.update(Message::Undo);
    assert!(joined(&app, a, b).is_empty());
    assert_eq!((position(&app, a), position(&app, b)), (None, None));
    Ok(())
}

#[test]
fn test_a_plain_drag_out_of_a_chain_leaves_its_wires() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let (a, b) = butted_pair(&mut app)?;
    assert_eq!(joined(&app, a, b).len(), 1);
    let a_at = node_rect(&app, a)?.position();
    drag_node_on_board(&mut app, b, iced::Point::new(600.0, 100.0), false)?;
    assert_eq!(node_rect(&app, a)?.position(), a_at);
    assert_eq!(
        node_rect(&app, b)?.position(),
        iced::Point::new(600.0, 100.0)
    );
    assert_eq!(joined(&app, a, b).len(), 1);
    let board = app.board(iced::Size::new(800.0, 600.0));
    assert!(board.joins.is_empty());
    Ok(())
}

#[test]
fn test_an_option_drag_moves_the_whole_chain() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let (a, b) = butted_pair(&mut app)?;
    let (a_at, b_at) = (
        node_rect(&app, a)?.position(),
        node_rect(&app, b)?.position(),
    );
    drag_node_on_board(&mut app, b, b_at + iced::Vector::new(40.0, 150.0), true)?;
    assert_eq!(app.status(), None);
    assert_eq!(
        node_rect(&app, a)?.position(),
        a_at + iced::Vector::new(40.0, 150.0)
    );
    assert_eq!(
        node_rect(&app, b)?.position(),
        b_at + iced::Vector::new(40.0, 150.0)
    );
    assert_eq!(joined(&app, a, b).len(), 1);
    // One step moved both.
    app.update(Message::Undo);
    assert_eq!(node_rect(&app, a)?.position(), a_at);
    Ok(())
}

#[test]
fn test_a_join_making_a_cycle_is_refused_and_the_node_stays() -> Result<(), Box<dyn Error>> {
    let (mut app, _processor, _, _) = app()?;
    let (a, b) = butted_pair(&mut app)?;
    let b_at = node_rect(&app, b)?.position();
    // A, moved against B's right edge, would join B's output back into A.
    let near = b_at + iced::Vector::new(debussy_ui::NODE_WIDTH + 3.0, 2.0);
    let before = app.session().state().clone();
    drag_node_on_board(&mut app, a, near, false)?;
    assert!(app.status().is_some(), "the cycle is reported");
    assert_eq!(app.session().state(), &before);
    Ok(())
}

#[test]
fn test_midi_out_menu_routes_the_track_and_undo_unroutes_it() -> Result<(), Box<dyn Error>> {
    let ((mut app, _processor, calls, _), track) = app_with_midi()?;
    calls
        .borrow()
        .midi
        .add_endpoint("out", "Synth", MidiDirection::Output);
    app.update(Message::OpenMenu(Menu::Track(track)));
    app.update(Message::SetMidiOut(
        track,
        MidiOutputChoice {
            id: "out".to_owned(),
            name: "Synth".to_owned(),
        },
    ));
    assert_eq!(app.status(), None);
    let state = app.session().state();
    let node = state
        .connections_of(Endpoint::Track(track))
        .find_map(|c| c.to.node())
        .ok_or("the track feeds nothing")?;
    assert!(matches!(
        state.node(node).map(|n| &n.kind),
        Some(NodeKind::MidiOut { port, name }) if port == "out" && name == "Synth"
    ));
    let routed = calls
        .borrow()
        .midi_out_syncs
        .last()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        routed
            .iter()
            .map(|r| (r.node, r.port.as_str()))
            .collect::<Vec<_>>(),
        [(node, "out")]
    );
    // The latency goes to the app settings, not the project.
    let revision = app.session().revision();
    app.update(Message::Select(Some(Selection::Node(node))));
    app.update(Message::NodeText(node, "4.5".to_owned()));
    app.update(Message::CommitNodeText);
    assert_eq!(calls.borrow().midi_out_latency.get("out"), Some(&4.5));
    assert_eq!(app.session().revision(), revision);
    app.update(Message::NodeText(node, "-3".to_owned()));
    app.update(Message::CommitNodeText);
    assert_eq!(calls.borrow().midi_out_latency.get("out"), Some(&4.5));
    app.update(Message::Undo);
    assert_eq!(calls.borrow().midi_out_syncs.last().map(Vec::len), Some(0));
    Ok(())
}
