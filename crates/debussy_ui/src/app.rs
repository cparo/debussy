//! [`App`]: the interface's state and how each [`Message`] changes it (`docs/architecture/
//! user-interface.md`, ADR-0056). Drawing is in `view`; nothing here needs a window, so it is
//! tested directly.
//!
//! Gestures follow ADR-0037 and ADR-0043: while a slider is dragged its value goes straight to
//! the running graph's parameter; releasing it records one undo step.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use audio_buffers::Layout;
use audio_engine::Engine;
use engine_bridge::Bridge;
use project_model::{
    ConnectionId, CurveId, Edit, Endpoint, Excerpt, MAX_ZONES, NodeId, NodeKind, Position, Range,
    Session, Track, TrackId, WireShape,
};

use crate::alert::Alert;
use crate::click::Click;
use crate::curve_edit::{self, Side};
use crate::curve_lane::Grab;
use crate::export_dialog::{ExportDialog, ExportSettings, Key};
use crate::launcher::Browse;
use crate::menu::Menu;
use crate::mixer_strip::MixerFocus;
use crate::node_dialog::{Command, Context, DialogFocus, DialogMessage, NodeDialog};
use crate::node_parameters::{NodeParameters, ParameterCatalog};
use crate::patch_board::{Pin, Selection, can_connect, reconnect_target};
use crate::range_selection::RangeSelection;
use crate::recording::{Activity, Arming, InputChoice, OpenMidi, Pass};
use crate::services::Services;
use crate::theme::Tone;
use crate::transport::{
    DEFAULT_ZOOM, MAX_SAMPLES_PER_COLUMN, MAX_ZOOM, level_below, samples_per_column, zoomed_start,
};
use crate::waveform::{Display, LANE_COLUMNS, Lane, MIN_SAMPLES_PER_COLUMN, channels, lanes};
use crate::wire_edit::Grip;

/// The track pane's share of the window's width at launch.
const DEFAULT_SPLIT: f32 = 0.6;
/// The narrowest the divider leaves the track pane.
const MIN_SPLIT: f32 = 0.2;
/// The widest the divider leaves the track pane.
const MAX_SPLIT: f32 = 0.85;
/// How far above or below the curve, in logical pixels, a press on a curve lane may land and
/// still add a point; further away it seeks.
const CURVE_REACH: f32 = 8.0;
/// How far a drag must go, in lane columns, before it selects a range rather than clicks.
const DRAG_COLUMNS: u64 = 4;

/// A kind of node the board's "+" adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewNode {
    /// A two-channel mixer.
    Mixer,
    /// A stereo feedback delay of a quarter second.
    FeedbackDelay,
    /// A built-in effect of this kind id (`audio_effects::EFFECTS`), at its defaults.
    Effect(&'static str),
    /// A built-in instrument of this kind id (`instruments::INSTRUMENTS`), at its defaults.
    Instrument(&'static str),
    /// A MIDI output on the first endpoint present, or on none.
    MidiOut,
}

impl NewNode {
    fn kind(self) -> NodeKind {
        match self {
            NewNode::Mixer => NodeKind::Mixer {
                channels: 2,
                parameters: std::collections::BTreeMap::new(),
            },
            NewNode::FeedbackDelay => NodeKind::FeedbackDelay {
                layout: Layout::Stereo,
                seconds: 0.25,
            },
            NewNode::Effect(kind) => NodeKind::Effect {
                kind: kind.to_owned(),
                parameters: std::collections::BTreeMap::new(),
            },
            NewNode::Instrument(kind) => NodeKind::Instrument {
                kind: kind.to_owned(),
                parameters: std::collections::BTreeMap::new(),
                zones: Vec::new(),
                curves: Default::default(),
            },
            NewNode::MidiOut => NodeKind::MidiOut {
                port: String::new(),
                name: String::new(),
            },
        }
    }
}

/// A move on the board not yet recorded.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Moving {
    /// Nodes moving together: `dragged`, held with its top-left corner at `to`, and each
    /// member (`dragged` among them) by where its top-left corner was when the drag began.
    Nodes {
        /// The node under the pointer.
        dragged: NodeId,
        /// The moving nodes' corners at the start.
        start: BTreeMap<NodeId, iced::Point>,
        /// Where `dragged`'s corner is now.
        to: Position,
    },
    /// The L/R outputs, L now at this height.
    Output(f32),
    /// A connection's wires, now shaped like this.
    Shape(ConnectionId, WireShape),
}

/// What is being renamed in the track pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renaming {
    /// A track.
    Track(TrackId),
    /// An automation curve lane.
    Curve(CurveId),
}

/// A drag of a curve point or handle not yet recorded.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CurveDrag {
    /// The curve.
    pub curve: CurveId,
    /// What was grabbed.
    pub grab: Grab,
    /// Where the press was: a timeline frame and a value.
    pub press: (f64, f32),
    /// The lane's pixels per frame and per unit of value, for linked handles.
    pub scale: (f64, f64),
    /// The curve's points when the drag began.
    pub origin: Vec<modulation::Point>,
    /// The points as last dragged to a valid shape: shown, not yet recorded.
    pub live: Vec<modulation::Point>,
}

/// A row of the track pane, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PaneRow {
    /// A track: its header's top and each lane's centre.
    Track {
        /// The track.
        id: TrackId,
        /// The header's top, from the top of the pane's contents.
        header: f32,
        /// Each channel's lane centre.
        lanes: Vec<f32>,
    },
    /// An automation curve: its header's top and its lane's centre.
    Curve {
        /// The curve.
        id: CurveId,
        /// The header's top.
        header: f32,
        /// The lane's centre.
        lane: f32,
    },
}

/// Something the user did, or a frame tick.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Start playing from the playhead.
    Play,
    /// Start recording the armed tracks from the playhead, with the others playing.
    Record,
    /// Arm this track for recording, or disarm it.
    Arm(TrackId),
    /// Turn this armed track's input monitoring on or off.
    Monitor(TrackId),
    /// Record this armed track from this input.
    Input(TrackId, InputChoice),
    /// Record this armed MIDI track from this MIDI input.
    MidiInput(TrackId, crate::services::MidiInputChoice),
    /// Pause, holding the playhead.
    Pause,
    /// Stop, returning to the return point.
    Stop,
    /// Move the playhead to this timeline frame, playing on from there if playing; it becomes
    /// the return point.
    Seek(u64),
    /// A press in a lane of `track` at timeline frame `frame`: seeks and starts a drag, or with
    /// `extend` (Shift held) moves the range selection's nearer edge there.
    LanePress {
        /// The track whose lane was pressed.
        track: TrackId,
        /// The timeline frame pressed.
        frame: u64,
        /// Whether Shift was held.
        extend: bool,
    },
    /// The pointer, dragging from a lane press, is over a lane of `track` at `frame`.
    LaneDrag {
        /// The track under the pointer.
        track: TrackId,
        /// The timeline frame under the pointer.
        frame: u64,
    },
    /// The mouse button was released, ending a drag from a lane.
    LaneRelease,
    /// Clear the range selection.
    ClearRange,
    /// Cut the selected range to the clipboard, as one step.
    Cut,
    /// Copy the selected range to the clipboard.
    Copy,
    /// Paste the clipboard at the playhead, onto the top selected track or the current track,
    /// as one step.
    Paste,
    /// Delete the selected range, as one step.
    DeleteRange,
    /// Open the quantize dialog, if quantize is available.
    OpenQuantize,
    /// Quantize to this grid.
    QuantizeGrid(project_model::Grid),
    /// Quantize this far, in percent.
    QuantizeStrength(f32),
    /// Quantize the notes in the selected range with the dialog's choices, as one step.
    Quantize,
    /// Give this MIDI track a new instrument of this kind, wired to the project mixer, as one
    /// step.
    SetInstrument(TrackId, &'static str),
    /// Send this MIDI track's notes to a new MIDI output node on this endpoint, as one step.
    SetMidiOut(TrackId, crate::services::MidiOutputChoice),
    /// Point this MIDI output node at this endpoint, as one step.
    SetMidiPort(NodeId, crate::services::MidiOutputChoice),
    /// Set this MIDI track's key, as one step.
    SetKey(TrackId, project_model::Key),
    /// The name being typed in the key dialog for this pitch of this MIDI track.
    KeyNameText(TrackId, u8, String),
    /// Record the pitch name being typed, as one step.
    CommitKeyName,
    /// Name this MIDI track's pitches as the General MIDI drums, as one step.
    ResetDrumNames(TrackId),
    /// The MIDI note under the pointer changed, while stopped: this one, or none.
    HoverNote(Option<crate::waveform::NoteHover>),
    /// Turn mono listening on (`true`) or off.
    SetMono(bool),
    /// Turn the click on (`true`) or off.
    SetClick(bool),
    /// The tempo being typed, in beats per minute.
    TempoText(String),
    /// Record the typed tempo as one step.
    CommitTempo,
    /// Set the meter's beats per bar, as one step.
    SetBeatsPerBar(u8),
    /// Set the meter's beat unit, as one step.
    SetBeatUnit(u8),
    /// Use this click sound, remembered on this machine.
    SetClickSound(engine_bridge::ClickSound),
    /// The click level slider moved, in decibels: applied live, remembered on
    /// [`Message::ReleaseClickLevel`].
    ClickLevel(f32),
    /// The click level slider was released: remember the level.
    ReleaseClickLevel,
    /// Count in this many bars (0, 1 or 2) before recording.
    SetCountIn(u32),
    /// A display frame while playing: refresh the playhead and finish pending work.
    Tick,
    /// Show less time: one √2 step.
    ZoomIn,
    /// Show more time: one √2 step.
    ZoomOut,
    /// Pan by this fraction of the visible time (negative is earlier).
    Pan(f32),
    /// Show waveforms or spectrograms.
    SetDisplay(Display),
    /// Show the bars and beats grid over the lanes (`true`) or hide it.
    SetGrid(bool),
    /// Switch between light and dark chrome.
    ToggleTone,
    /// The window's scale factor, at launch or when it changes: physical pixels per logical
    /// pixel.
    Rescaled(f32),
    /// Open this menu, or close it if it is open.
    OpenMenu(Menu),
    /// Close the open menu.
    CloseMenu,
    /// The tracks, gutter and board scrolled to this offset from the top, in logical pixels.
    Scrolled(f32),
    /// The divider moved: the track pane's share of the window's width.
    Split(f32),
    /// Quit the application; the window's shell handles it.
    Quit,
    /// Show the new project panel; the window's shell handles it.
    NewProject,
    /// Create the new project at this sample rate, in hertz; the window's shell handles it.
    NewProjectRate(u32),
    /// Choose where to create the new project, and switch to it; the window's shell handles it.
    CreateProject,
    /// Close the new project panel; the window's shell handles it.
    CancelNewProject,
    /// Show the Open browser, listing the projects folder; the window's shell handles it.
    OpenProject,
    /// Open this project from the Open browser's list; the window's shell handles it.
    OpenListed(PathBuf),
    /// Open this project, asked for from outside the window, such as by the Finder; the
    /// window's shell handles it.
    OpenDocument(PathBuf),
    /// Choose a project anywhere through a dialog for this, and switch to it; the window's shell
    /// handles it.
    BrowseProjects(Browse),
    /// Close the Open browser; the window's shell handles it.
    CancelOpen,
    /// Undo the latest step.
    Undo,
    /// Redo the latest undone step.
    Redo,
    /// Import files as new tracks, through a file dialog.
    Import,
    /// Import files into this track, through a file dialog: each a clip from the playhead on.
    ImportInto(TrackId),
    /// Add an empty track of this layout after the others.
    AddTrack(Layout),
    /// Add an empty MIDI track after the others.
    AddMidiTrack,
    /// Delete a track, its clips and its connections.
    DeleteTrack(TrackId),
    /// Add an automation curve lane, "Curve N", holding one point, below the others.
    AddCurve,
    /// Delete an automation curve lane and its connections.
    DeleteCurve(CurveId),
    /// A press on curve lane `curve` at timeline frame `frame` and value `value`: grabs what it
    /// `hit`, or adds a point.
    CurvePress {
        /// The curve.
        curve: CurveId,
        /// The timeline frame pressed.
        frame: f64,
        /// The value pressed, from 0 at the lane's bottom to 1 at its top.
        value: f32,
        /// The point or handle under the press, if any.
        hit: Option<Grab>,
        /// The lane's width in logical pixels.
        width: f32,
    },
    /// The pointer, dragging from a curve press, is at timeline frame `frame` and value `value`;
    /// `alt` (⌥ held) breaks a handle's link to its opposite.
    CurveMove {
        /// The timeline frame under the pointer.
        frame: f64,
        /// The value under the pointer, unclamped.
        value: f32,
        /// Whether ⌥ is held.
        alt: bool,
    },
    /// Start renaming a track or curve lane.
    StartRename(Renaming),
    /// The new name being typed.
    RenameText(String),
    /// Finish renaming: record the typed name as one step.
    FinishRename,
    /// A wire is being dragged from this output.
    StartWire(Pin),
    /// The far end of this connection's wire from this output was picked up off its input;
    /// `true` if the connection is drawn as a pair of wires.
    PickUpWire(ConnectionId, Pin, bool),
    /// The wire being dragged was dropped on this input, or elsewhere.
    FinishWire(Option<Pin>),
    /// Select a node (opening its dialog) or a wire; `None` clears the selection and closes
    /// the dialog.
    Select(Option<Selection>),
    /// A node is being dragged here, with its butted chain if `true`: shown, not yet recorded.
    DragNode(NodeId, Position, bool),
    /// The L/R outputs are being dragged: L's height, shown, not yet recorded.
    DragOutput(f32),
    /// A wire's handle or point is being dragged, giving it this shape: shown, not yet
    /// recorded.
    DragShape(ConnectionId, WireShape),
    /// A point was added to a wire, giving it this shape: record it as one step and select
    /// point `usize`.
    AddWirePoint(ConnectionId, WireShape, usize),
    /// The node, outputs, handle or point being dragged were dropped: record the move as one
    /// step.
    Drop,
    /// Delete the selected node and its connections, wire or wire point, or return the selected
    /// end handle to the automatic curve, as one step (Delete or Backspace).
    DeleteSelection,
    /// Add a node to the board.
    AddNode(NewNode),
    /// The text being typed in a node dialog's field: a feedback delay's time in seconds, or a
    /// mixer's channel count.
    NodeText(NodeId, String),
    /// Record the typed field as one step.
    CommitNodeText,
    /// Ask where through a save dialog, save, and write the project there as one archive file.
    Archive,
    /// Open the Export dialog, to choose the format and its settings.
    Export,
    /// Change the Export dialog's settings to these.
    ExportSettings(ExportSettings),
    /// Close the Export dialog, ask where through a save dialog, and export there.
    ConfirmExport,
    /// Close the Export dialog without exporting.
    CancelExport,
    /// Close the alert saying what was refused.
    DismissAlert,
    /// A selection or copy in the open alert's text.
    AlertAction(iced::widget::text_editor::Action),
    /// Use this audio device for input and output.
    Device(crate::services::DeviceChoice),
    /// Re-read the devices present, so one plugged in since shows.
    RefreshDevices,
    /// Change a mixer's channel count by `1` or `-1`, within [`App::channel_range`], as one
    /// step (the channel field's up and down buttons).
    StepMixerChannels(NodeId, i32),
    /// Something done in a mixer's or effect's dialog.
    Dialog(DialogMessage),
}

/// The interface's state.
pub struct App {
    pub(crate) session: Session,
    pub(crate) bridge: Bridge,
    pub(crate) engine: Engine,
    pub(crate) services: Box<dyn Services>,
    sample_rate: u32,
    /// The project's name, for the top bar.
    pub(crate) project_name: String,
    /// The first timeline frame shown.
    pub(crate) start: u64,
    /// The zoom: a step on the grid or a fit to the project.
    zoom: Zoom,
    /// Whether the view pages along with the playhead: set once a playing playhead is seen in
    /// view, cleared when playback stops or the view is panned or zoomed.
    following: bool,
    /// Where stop returns to: the last place seeked to.
    return_point: u64,
    /// Each track's lanes, one per channel, in track order.
    pub(crate) lanes: Vec<(TrackId, Vec<Lane>)>,
    /// Changes whenever the lanes' contents or the tone change.
    pub(crate) generation: u64,
    /// Whether the lanes were left out of date while a node dialog covered them, to be
    /// recomputed when it closes.
    lanes_stale: bool,
    pub(crate) display: Display,
    /// Whether the bars and beats grid is drawn over the lanes; not saved.
    pub(crate) grid: bool,
    pub(crate) tone: Tone,
    /// The window's physical pixels per logical pixel, which the lanes are drawn at.
    pub(crate) scale_factor: f32,
    pub(crate) menu: Option<Menu>,
    /// The track or curve being renamed, and the name typed so far.
    pub(crate) renaming: Option<(Renaming, String)>,
    /// The selected curve point: its curve and index.
    pub(crate) curve_point: Option<(CurveId, usize)>,
    /// A curve point or handle being dragged.
    pub(crate) curve_drag: Option<CurveDrag>,
    /// A dragged instrument curve's shape not yet handed to its node: the node and its curves.
    live_curves: Option<(
        NodeId,
        std::collections::BTreeMap<String, project_model::InstrumentCurve>,
    )>,
    /// How far the tracks, gutter and board are scrolled down, in logical pixels.
    pub(crate) scrolled: f32,
    /// The track pane's share of the window's width.
    pub(crate) split: f32,
    /// The selected node or wire.
    pub(crate) selection: Option<Selection>,
    /// The range selected in the lanes.
    range: Option<RangeSelection>,
    /// Where a drag from a lane began, while the button is held.
    drag: Option<(TrackId, u64)>,
    /// The track last pressed: where a paste goes without a range selection.
    current_track: Option<TrackId>,
    /// The excerpt last cut or copied.
    clipboard: Option<Excerpt>,
    /// The output a wire is being dragged from.
    pub(crate) wiring: Option<Pin>,
    /// The connection whose far end is being moved, and whether it is drawn as a pair.
    pub(crate) rewiring: Option<(ConnectionId, bool)>,
    /// A node or the outputs being dragged.
    pub(crate) moving: Option<Moving>,
    /// A node dialog's field being typed: a feedback delay's time, or a mixer's channel count.
    pub(crate) node_text: Option<(NodeId, String)>,
    /// The tracks the engine's feeds were made from.
    pub(crate) loaded: Option<Vec<Track>>,
    /// The open node dialog's keyboard focus and slider drag.
    pub(crate) dialog: NodeDialog,
    /// The audio devices present, and the one in use.
    pub(crate) devices: (Vec<crate::services::DeviceChoice>, Option<String>),
    /// The last error or notice, for the status line.
    pub(crate) status: Option<String>,
    /// The session revision last saved, or last tried; autosave writes when it moves on.
    saved_revision: u64,
    /// The armed tracks' settings; not saved.
    pub(crate) arming: BTreeMap<TrackId, Arming>,
    /// Whether the device's inputs have been asked for.
    pub(crate) input_open: bool,
    /// The input channels open on the device.
    pub(crate) inputs: usize,
    /// A recording pass whose files are still being written.
    pub(crate) pass: Option<Pass>,
    /// Each armed track's input meter, one level per channel in dBFS.
    pub(crate) meters: BTreeMap<TrackId, Vec<f32>>,
    /// The MIDI inputs present when last read.
    pub(crate) midi_inputs: Vec<crate::services::MidiInputChoice>,
    /// The MIDI outputs present when last read.
    pub(crate) midi_outputs: Vec<crate::services::MidiOutputChoice>,
    /// The MIDI output routes the engine and services were last given.
    pub(crate) midi_out_routes: Vec<crate::services::MidiOutRoute>,
    /// MIDI output nodes whose endpoint was lost or missing when last asked.
    pub(crate) midi_out_lost: BTreeSet<NodeId>,
    /// Each routed MIDI output endpoint's latency in milliseconds, as last read or set.
    pub(crate) midi_out_latency: BTreeMap<String, f32>,
    /// The MIDI input the engine has for each armed MIDI track.
    pub(crate) midi_open: BTreeMap<TrackId, OpenMidi>,
    /// Each armed MIDI track's activity light.
    pub(crate) midi_activity: BTreeMap<TrackId, Activity>,
    /// The click, and the tempo being typed.
    pub(crate) click: Click,
    /// The quantize dialog's choices.
    pub(crate) quantize: crate::midi_edit::QuantizeSettings,
    /// The pitch name being typed in the key dialog: the track, the pitch and the text.
    pub(crate) key_name: Option<(TrackId, u8, String)>,
    /// The MIDI note under the pointer, while stopped, for its tooltip.
    pub(crate) note_hover: Option<crate::waveform::NoteHover>,
    /// Every mixer's and built-in effect's parameters, read once at launch.
    catalog: ParameterCatalog,
    /// The open Export dialog.
    pub(crate) export_dialog: Option<ExportDialog>,
    /// The open alert saying what was refused, such as an import.
    pub(crate) alert: Option<Alert>,
    /// The settings the Export dialog opens on: the last chosen.
    export_settings: ExportSettings,
}

/// How far the view is zoomed (`docs/architecture/user-interface.md` "Transport and seeking").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zoom {
    /// A step on the √2 grid; see [`samples_per_column`].
    Level(u32),
    /// Frame 0 to the project's end, the farthest zoom out.
    Fit,
}

impl App {
    /// The interface over a project at `sample_rate`: its `session`, the `bridge` running its
    /// routing, the engine's control side, and the application's `services`.
    pub fn new(
        session: Session,
        sample_rate: u32,
        bridge: Bridge,
        engine: Engine,
        mut services: Box<dyn Services>,
    ) -> App {
        let preferences = services.click_preferences();
        let export_settings = services.export_settings();
        engine.set_click_level(preferences.level_db);
        let mut app = App {
            session,
            bridge,
            engine,
            services,
            sample_rate: sample_rate.max(1),
            project_name: String::new(),
            start: 0,
            zoom: Zoom::Level(DEFAULT_ZOOM),
            following: false,
            return_point: 0,
            lanes: Vec::new(),
            lanes_stale: false,
            generation: 0,
            display: Display::default(),
            grid: false,
            // Dark at launch, whatever the system's appearance.
            tone: Tone::Dark,
            scale_factor: 1.0,
            menu: None,
            renaming: None,
            curve_point: None,
            curve_drag: None,
            live_curves: None,
            scrolled: 0.0,
            split: DEFAULT_SPLIT,
            selection: None,
            range: None,
            drag: None,
            current_track: None,
            clipboard: None,
            wiring: None,
            rewiring: None,
            moving: None,
            node_text: None,
            loaded: None,
            dialog: NodeDialog::default(),
            devices: (Vec::new(), None),
            status: None,
            saved_revision: 0,
            arming: BTreeMap::new(),
            input_open: false,
            inputs: 0,
            pass: None,
            meters: BTreeMap::new(),
            midi_inputs: Vec::new(),
            midi_outputs: Vec::new(),
            midi_out_routes: Vec::new(),
            midi_out_lost: BTreeSet::new(),
            midi_out_latency: BTreeMap::new(),
            midi_open: BTreeMap::new(),
            midi_activity: BTreeMap::new(),
            click: Click::new(preferences),
            quantize: crate::midi_edit::QuantizeSettings::default(),
            key_name: None,
            note_hover: None,
            catalog: ParameterCatalog::new(),
            export_dialog: None,
            alert: None,
            export_settings,
        };
        app.saved_revision = app.session.revision();
        app.refresh_devices();
        app.refresh_lanes();
        app.sync_click();
        app.recover_takes();
        if app.status.is_none() {
            app.status = app.conversion_notice();
        }
        app
    }

    /// The project's session.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The project sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The engine's control side.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The bridge to the running graph.
    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }

    /// Names the project in the top bar.
    pub fn set_project_name(&mut self, name: String) {
        self.project_name = name;
    }

    /// Shows `message` on the status line.
    pub fn set_status(&mut self, message: String) {
        self.status = Some(message);
    }

    /// The open alert saying what was refused, if any.
    pub fn alert(&self) -> Option<&Alert> {
        self.alert.as_ref()
    }

    /// The status line's text, if any.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Frames per lane column at the current zoom.
    pub fn samples_per_column(&self) -> u64 {
        match self.zoom {
            Zoom::Level(level) => samples_per_column(level),
            Zoom::Fit => match self.project_end() {
                0 => samples_per_column(DEFAULT_ZOOM),
                end => end
                    .div_ceil(LANE_COLUMNS as u64)
                    .clamp(MIN_SAMPLES_PER_COLUMN, MAX_SAMPLES_PER_COLUMN),
            },
        }
    }

    /// Whether zooming out would show more: the view is on the grid, not yet as long as the
    /// project, and not at the coarsest level.
    pub(crate) fn can_zoom_out(&self) -> bool {
        match self.zoom {
            Zoom::Level(level) => level < MAX_ZOOM && self.view_span() < self.project_end(),
            Zoom::Fit => false,
        }
    }

    /// The first timeline frame shown.
    pub fn view_start(&self) -> u64 {
        self.start
    }

    /// The frames shown across a lane.
    pub fn view_span(&self) -> u64 {
        self.samples_per_column()
            .saturating_mul(LANE_COLUMNS as u64)
    }

    /// Where stop returns to.
    pub fn return_point(&self) -> u64 {
        self.return_point
    }

    /// Light or dark chrome.
    pub fn tone(&self) -> Tone {
        self.tone
    }

    /// The window's physical pixels per logical pixel, which the lanes are drawn at.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Whether the bars and beats grid is shown over the lanes.
    pub fn grid(&self) -> bool {
        self.grid
    }

    /// Waveforms or spectrograms.
    pub fn display(&self) -> Display {
        self.display
    }

    /// The track pane's share of the window's width.
    pub fn split(&self) -> f32 {
        self.split
    }

    /// Each track's lanes for the visible stretch, top to bottom.
    pub fn lanes(&self) -> &[(TrackId, Vec<Lane>)] {
        &self.lanes
    }

    /// The track pane's rows, top to bottom: each track, then each curve lane; and the height
    /// of them all. Every position in the pane comes from here.
    pub(crate) fn pane_rows(&self) -> (Vec<PaneRow>, f32) {
        use crate::view::{HEADER_HEIGHT, LANE_HEIGHT};
        let mut top = 0.0;
        let mut rows = Vec::new();
        for (id, lanes) in &self.lanes {
            let first = top + HEADER_HEIGHT;
            let centres = (0..lanes.len())
                .map(|k| first + LANE_HEIGHT * (k as f32 + 0.5))
                .collect();
            rows.push(PaneRow::Track {
                id: *id,
                header: top,
                lanes: centres,
            });
            top = first + LANE_HEIGHT * lanes.len() as f32;
        }
        for lane in &self.session.state().curves {
            rows.push(PaneRow::Curve {
                id: lane.id,
                header: top,
                lane: top + HEADER_HEIGHT + LANE_HEIGHT / 2.0,
            });
            top += HEADER_HEIGHT + LANE_HEIGHT;
        }
        (rows, top)
    }

    /// Each track's lane centres, top to bottom, from the top of the track pane's contents.
    pub fn lane_centres(&self) -> Vec<(TrackId, Vec<f32>)> {
        self.pane_rows()
            .0
            .into_iter()
            .filter_map(|row| match row {
                PaneRow::Track { id, lanes, .. } => Some((id, lanes)),
                PaneRow::Curve { .. } => None,
            })
            .collect()
    }

    /// Each curve lane's centre, top to bottom, from the top of the track pane's contents.
    pub fn curve_centres(&self) -> Vec<(CurveId, f32)> {
        self.pane_rows()
            .0
            .into_iter()
            .filter_map(|row| match row {
                PaneRow::Curve { id, lane, .. } => Some((id, lane)),
                PaneRow::Track { .. } => None,
            })
            .collect()
    }

    /// The board canvas as the window draws it, laid out at least `min` in size.
    pub fn board_view(&self, min: iced::Size) -> crate::patch_board::BoardView {
        crate::patch_board::BoardView {
            board: self.board(min),
            selection: self.selection,
            wiring: self.wiring,
            rewiring: self.rewiring.map(|(id, _)| id),
            missing: self.missing_midi_outs(),
        }
    }

    /// The patch board laid out at least `min` in size.
    pub fn board(&self, min: iced::Size) -> crate::patch_board::Board {
        let state = self.session.state();
        let (lanes, curves) = (self.lane_centres(), self.curve_centres());
        let Some(moving) = &self.moving else {
            return crate::patch_board::layout(state, &lanes, &curves, min);
        };
        // Show the move under way without recording it.
        let mut shown = state.clone();
        match moving {
            Moving::Nodes { dragged, start, to } => {
                shown = self.placed(*dragged, start, *to).0;
            }
            Moving::Output(y) => shown.output_y = Some(*y),
            Moving::Shape(id, shape) => {
                if let Some(c) = shown.connections.iter_mut().find(|c| c.id == *id) {
                    c.shape = shape.clone();
                }
            }
        }
        crate::patch_board::layout(&shown, &lanes, &curves, min)
    }

    /// The state with nodes `start` moved together so `dragged`'s corner is at `to`, kept on the
    /// board, then snapped to a butted place if one is near; and the snap, if any.
    fn placed(
        &self,
        dragged: NodeId,
        start: &BTreeMap<NodeId, iced::Point>,
        to: Position,
    ) -> (project_model::State, Option<crate::joins::Snap>) {
        let state = self.session.state();
        let mut shown = state.clone();
        let Some(origin) = start.get(&dragged) else {
            return (shown, None);
        };
        // No member leaves the board's top or left edge.
        let left = start.values().map(|p| p.x).fold(f32::MAX, f32::min);
        let top = start.values().map(|p| p.y).fold(f32::MAX, f32::min);
        let delta = iced::Vector::new((to.x - origin.x).max(-left), (to.y - origin.y).max(-top));
        let set = |shown: &mut project_model::State, id: NodeId, at: iced::Point| {
            if let Some(node) = shown.nodes.iter_mut().find(|n| n.id == id) {
                node.position = Some(Position {
                    x: at.x.max(0.0),
                    y: at.y.max(0.0),
                });
            }
        };
        for (id, corner) in start {
            set(&mut shown, *id, *corner + delta);
        }
        let (lanes, curves) = (self.lane_centres(), self.curve_centres());
        let board = crate::patch_board::layout(&shown, &lanes, &curves, iced::Size::ZERO);
        let moving = start.keys().copied().collect();
        let snap = crate::joins::snap(&board, &shown, &moving);
        if let Some(snap) = &snap {
            for n in board.nodes.iter().filter(|n| moving.contains(&n.id)) {
                set(&mut shown, n.id, n.rect.position() + snap.offset);
            }
            for (id, at) in &snap.pin {
                set(&mut shown, *id, iced::Point::new(at.x, at.y));
            }
        }
        (shown, snap)
    }

    /// The selected node or wire.
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    /// The selected range: its tracks, top first, and frames.
    pub fn selected_range(&self) -> Option<(Vec<TrackId>, Range)> {
        self.range?.resolve(self.session.state())
    }

    /// Whether a drag from a lane, audio or curve, is under way.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.curve_drag.is_some()
    }

    /// Whether a drag from an audio lane, selecting a range, is under way.
    pub(crate) fn is_selecting(&self) -> bool {
        self.drag.is_some()
    }

    /// The selected curve point, if its curve still has it: the curve and the point's index.
    pub fn curve_point(&self) -> Option<(CurveId, usize)> {
        self.curve_point.filter(|&(curve, i)| {
            self.session
                .state()
                .curve(curve)
                .is_some_and(|lane| i < lane.curve.points().len())
        })
    }

    /// The excerpt last cut or copied.
    pub fn clipboard(&self) -> Option<&Excerpt> {
        self.clipboard.as_ref()
    }

    /// The track a paste goes onto: the top selected track, or the current track.
    pub fn paste_target(&self) -> Option<TrackId> {
        let selected = self.selected_range().and_then(|(t, _)| t.first().copied());
        selected.or(self
            .current_track
            .filter(|&id| self.session.state().track(id).is_some()))
    }

    /// The channel counts mixer `node` may be given: from one past its highest connected input
    /// (at least 1) to [`audio_effects::MAX_CHANNELS`]; `None` if it is not a mixer.
    pub fn channel_range(&self, node: NodeId) -> Option<RangeInclusive<usize>> {
        let state = self.session.state();
        let NodeKind::Mixer { .. } = state.node(node)?.kind else {
            return None;
        };
        let min = state
            .connections
            .iter()
            .filter(|c| c.to == Endpoint::Node(node))
            .map(|c| c.input + 1)
            .max()
            .unwrap_or(1)
            .max(1);
        Some(min..=audio_effects::MAX_CHANNELS)
    }

    /// The open menu, if any.
    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }

    /// Whether the interface needs a tick every display frame: while playing or starting.
    pub fn wants_ticks(&self) -> bool {
        // While armed, ticks drive the input meters.
        // While a dragged curve waits to be handed over, ticks hand it over.
        self.engine.is_playing()
            || self.recording_pending()
            || !self.arming.is_empty()
            || self.live_curves.is_some()
    }

    /// Handles `message`, then saves the project if it changed
    /// (`docs/architecture/project.md` "Saving").
    pub fn update(&mut self, message: Message) {
        self.handle(message);
        if self.lanes_stale && !self.node_dialog_open() {
            self.refresh_lanes();
        }
        // Any change of tempo, by an edit, undo or a restored version, reaches the click.
        self.sync_click();
        // Any MIDI output node added, removed or re-pointed reaches its sender.
        self.sync_midi_outs();
        self.report_midi_refusal();
        self.autosave();
    }

    /// Saves the project if the session changed since the last save or attempt. A failure goes
    /// to the status line and is not retried until the next change.
    pub(crate) fn autosave(&mut self) {
        let revision = self.session.revision();
        if revision == self.saved_revision {
            return;
        }
        self.saved_revision = revision;
        if let Err(message) = self.services.save(&self.session) {
            self.status = Some(format!("Autosave failed: {message}"));
        }
    }

    /// Renders the project to `path` with `settings`, and reports the result on the status
    /// line.
    fn export(&mut self, path: &Path, settings: &ExportSettings) {
        self.status = Some(
            match self.services.export(self.session.state(), path, settings) {
                Ok(name) => format!("Exported {name}"),
                Err(message) => message,
            },
        );
    }

    /// Handles `message`, without saving.
    fn handle(&mut self, message: Message) {
        // An open alert, then the Export dialog, takes the keyboard.
        let message = match self.alert.as_ref().map(|_| Alert::key(&message)) {
            Some(Key::Taken) => return,
            Some(Key::Press(pressed)) => pressed,
            Some(Key::Ignored) | None => message,
        };
        let message = match self.export_dialog.as_mut().map(|d| d.key(&message)) {
            Some(Key::Taken) => return,
            Some(Key::Press(pressed)) => pressed,
            Some(Key::Ignored) | None => message,
        };
        // A frame tick, a scroll or typing leaves the status line and the open menu alone;
        // anything else replaces the status and closes the menu, except the click dialog's own
        // controls, which leave it open.
        let in_click_dialog = (self.menu == Some(Menu::Click)
            && matches!(
                message,
                Message::SetClick(_)
                    | Message::CommitTempo
                    | Message::SetBeatsPerBar(_)
                    | Message::SetBeatUnit(_)
                    | Message::SetClickSound(_)
                    | Message::SetCountIn(_)
            ))
            || (self.menu == Some(Menu::Quantize)
                && matches!(
                    message,
                    Message::QuantizeGrid(_) | Message::QuantizeStrength(_)
                ))
            || (matches!(self.menu, Some(Menu::Key(_)))
                && matches!(
                    message,
                    Message::SetKey(..) | Message::CommitKeyName | Message::ResetDrumNames(_)
                ));
        let quiet = matches!(&message, Message::Dialog(m) if m.is_focus_key());
        if !quiet
            && !matches!(
                message,
                Message::Tick
                    | Message::AlertAction(_)
                    | Message::Scrolled(_)
                    | Message::Rescaled(_)
                    | Message::RenameText(_)
                    | Message::OpenMenu(_)
                    | Message::RefreshDevices
                    | Message::DragNode(..)
                    | Message::DragOutput(_)
                    | Message::DragShape(..)
                    | Message::NodeText(..)
                    | Message::LaneDrag { .. }
                    | Message::CurveMove { .. }
                    | Message::LaneRelease
                    | Message::TempoText(_)
                    | Message::ClickLevel(_)
                    | Message::ReleaseClickLevel
                    | Message::KeyNameText(..)
                    | Message::HoverNote(_)
            )
        {
            self.status = None;
            if !in_click_dialog {
                self.menu = None;
            }
        }
        // Doing anything else while typing a tempo records it.
        if !matches!(
            message,
            Message::Tick
                | Message::Scrolled(_)
                | Message::Rescaled(_)
                | Message::TempoText(_)
                | Message::HoverNote(_)
        ) {
            self.finish_tempo();
        }
        // Doing anything else while typing a pitch name records it.
        if !matches!(
            message,
            Message::Tick
                | Message::Scrolled(_)
                | Message::Rescaled(_)
                | Message::KeyNameText(..)
                | Message::HoverNote(_)
        ) {
            self.commit_key_name();
        }
        // Doing anything else while renaming a track finishes the rename.
        if !matches!(
            message,
            Message::Tick
                | Message::Scrolled(_)
                | Message::Rescaled(_)
                | Message::RenameText(_)
                | Message::FinishRename
                | Message::HoverNote(_)
        ) {
            self.finish_rename();
        }
        match message {
            // No tooltip while playing or recording.
            Message::Play => {
                self.note_hover = None;
                self.play();
            }
            Message::Record => {
                self.note_hover = None;
                self.record();
            }
            Message::Arm(track) => self.toggle_arm(track),
            Message::Monitor(track) => self.toggle_monitor(track),
            Message::Input(track, choice) => self.set_input(track, choice.input),
            Message::MidiInput(track, choice) => self.set_midi_input(track, choice),
            Message::Pause => {
                let result = self.engine.pause();
                self.report(result.map_err(|e| e.to_string()));
            }
            Message::Stop => {
                let result = self.engine.stop().and_then(|()| {
                    self.engine
                        .locate(self.return_point, self.services.streams())
                });
                self.report(result.map_err(|e| e.to_string()));
            }
            Message::Seek(frame) => self.seek(frame),
            Message::LanePress {
                track,
                frame,
                extend,
            } => {
                self.note_hover = None;
                self.lane_press(track, frame, extend);
            }
            Message::LaneDrag { track, frame } => self.lane_drag(track, frame),
            Message::LaneRelease => {
                self.drag = None;
                self.finish_curve_drag();
            }
            Message::ClearRange => self.range = None,
            Message::Cut => self.cut(),
            Message::Copy => {
                if let Some((tracks, range)) = self.selected_range() {
                    let copied = self.session.copy_range(&tracks, range);
                    match copied {
                        Ok(excerpt) => self.clipboard = Some(excerpt),
                        Err(error) => self.status = Some(error.to_string()),
                    }
                }
            }
            Message::Paste => self.paste(),
            Message::DeleteRange => self.delete_range(),
            Message::OpenQuantize => {
                if self.can_quantize() {
                    self.menu = Some(Menu::Quantize);
                }
            }
            Message::QuantizeGrid(grid) => self.quantize.grid = grid,
            Message::QuantizeStrength(percent) => {
                self.quantize.strength = (percent / 5.0).round().clamp(0.0, 20.0) * 5.0;
            }
            Message::Quantize => self.quantize(),
            Message::SetInstrument(track, kind) => self.set_instrument(track, kind),
            Message::SetMidiOut(track, choice) => self.set_midi_out(track, &choice),
            Message::SetMidiPort(node, choice) => self.set_midi_port(node, &choice),
            Message::SetKey(track, key) => self.set_key(track, key),
            Message::KeyNameText(track, pitch, typed) => {
                // Typing for another pitch records the one before.
                if self
                    .key_name
                    .as_ref()
                    .is_some_and(|(t, p, _)| (*t, *p) != (track, pitch))
                {
                    self.commit_key_name();
                }
                self.key_name = Some((track, pitch, typed));
            }
            // Recorded above, as anything but typing records it.
            Message::CommitKeyName => {}
            Message::ResetDrumNames(track) => self.reset_drum_names(track),
            Message::HoverNote(hover) => {
                self.note_hover = hover.filter(|_| !self.engine.is_playing());
            }
            Message::SetMono(mono) => self.engine.set_mono(mono),
            Message::SetClick(on) => self.engine.set_click_on(on),
            Message::TempoText(text) => self.click.tempo_text = Some(text),
            // Recorded by `finish_tempo` above.
            Message::CommitTempo => {}
            Message::SetBeatsPerBar(beats) => self.set_meter(Some(beats), None),
            Message::SetBeatUnit(unit) => self.set_meter(None, Some(unit)),
            Message::SetClickSound(sound) => self.set_click_sound(sound),
            Message::ClickLevel(db) => self.set_click_level(db),
            Message::ReleaseClickLevel => self.save_click_preferences(),
            Message::SetCountIn(bars) => self.set_count_in(bars),
            Message::Tick => {
                self.engine.collect();
                self.poll_recording();
                self.update_meters();
                self.refresh_midi_inputs();
                self.stop_at_end();
                self.follow_playhead();
                let result = self.bridge.commit();
                self.report(result.map_err(|e| e.to_string()));
                self.draw_live_curves();
                if let Some(error) = self.services.audio_error() {
                    // Pause, holding the playhead; a take being recorded ends here.
                    let _ = self.engine.pause();
                    let mut notice = format!("Audio stopped: {error}. Paused");
                    let mut converted = None;
                    if self.services.audio_lost() {
                        // Its device is gone: carry on with the remembered or default device.
                        self.recover_audio(None);
                        if let Some(device) = self.current_device() {
                            notice.push_str(&format!("; now using {}", device.name));
                        }
                        converted = self.conversion_notice();
                    }
                    notice.push('.');
                    if let Some(converted) = converted {
                        notice.push_str(&format!(" {converted}"));
                    }
                    self.status = Some(self.status.take().unwrap_or(notice));
                }
            }
            Message::ZoomIn => {
                let level = match self.zoom {
                    Zoom::Level(level) => level.saturating_sub(1),
                    Zoom::Fit => level_below(self.samples_per_column()).unwrap_or(0),
                };
                self.zoom(Zoom::Level(level));
            }
            Message::ZoomOut => {
                if let Zoom::Level(level) = self.zoom
                    && self.can_zoom_out()
                {
                    let next = level + 1;
                    let spans = samples_per_column(next).saturating_mul(LANE_COLUMNS as u64);
                    if spans < self.project_end() {
                        self.zoom(Zoom::Level(next));
                    } else {
                        self.following = false;
                        self.zoom = Zoom::Fit;
                        self.start = 0;
                        self.refresh_lanes();
                    }
                }
            }
            Message::Pan(fraction) => {
                // The next tick follows again if the playhead is still in view.
                self.following = false;
                let before = self.start;
                let by = (f64::from(fraction.abs()) * self.view_span() as f64) as u64;
                self.start = if fraction < 0.0 {
                    self.start.saturating_sub(by)
                } else {
                    self.start.saturating_add(by)
                };
                // Forward panning stops at the end, but never pulls back a view already past it.
                self.start = self.start.min(self.max_start().max(before));
                self.refresh_lanes();
            }
            Message::SetDisplay(display) => {
                self.display = display;
                self.refresh_lanes();
            }
            Message::SetGrid(grid) => self.grid = grid,
            Message::ToggleTone => self.set_tone(self.tone.toggled()),
            Message::Rescaled(scale) => self.set_scale_factor(scale),
            Message::OpenMenu(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
                // The device menu lists the devices present now, so one plugged in since shows.
                if self.menu == Some(Menu::Device) {
                    self.refresh_devices();
                }
                // So do a MIDI track's menu and the add-node menu, for MIDI outputs.
                if matches!(self.menu, Some(Menu::Track(_) | Menu::AddNode)) {
                    self.midi_outputs = self.services.midi_outputs();
                }
            }
            // The shell handles these.
            Message::CloseMenu
            | Message::Quit
            | Message::NewProject
            | Message::NewProjectRate(_)
            | Message::CreateProject
            | Message::CancelNewProject
            | Message::OpenProject
            | Message::OpenListed(_)
            | Message::OpenDocument(_)
            | Message::BrowseProjects(_)
            | Message::CancelOpen => {}
            Message::Scrolled(offset) => self.scrolled = offset,
            Message::Split(share) => self.split = share.clamp(MIN_SPLIT, MAX_SPLIT),
            Message::Undo | Message::Redo => self.history(message == Message::Undo),
            Message::Import => self.import(None),
            Message::ImportInto(track) => self.import(Some(track)),
            Message::AddTrack(layout) => {
                if self.refuse_while_playing("add a track") {
                    return;
                }
                let name = format!("Track {}", self.session.state().tracks.len() + 1);
                let result = self
                    .bridge
                    .edit(&mut self.session, |s| s.add_track(&name, layout));
                self.report(result.map(|_| ()).map_err(|e| e.to_string()));
                self.refresh_lanes();
            }
            Message::AddMidiTrack => {
                if self.refuse_while_playing("add a track") {
                    return;
                }
                let name = format!("Track {}", self.session.state().tracks.len() + 1);
                let result = self
                    .bridge
                    .edit(&mut self.session, |s| s.add_midi_track(&name));
                self.report(result.map(|_| ()).map_err(|e| e.to_string()));
                self.refresh_lanes();
            }
            Message::DeleteTrack(track) => {
                if self.refuse_while_playing("delete a track") {
                    return;
                }
                let result = self
                    .bridge
                    .edit(&mut self.session, |s| s.remove_track(track));
                self.report(result.map_err(|e| e.to_string()));
                if self.arming.contains_key(&track) {
                    self.sync_arming();
                }
                self.refresh_lanes();
            }
            Message::AddCurve => self.add_curve(),
            Message::DeleteCurve(curve) => {
                if self.refuse_while_playing("delete a curve") {
                    return;
                }
                let result = self
                    .bridge
                    .edit(&mut self.session, |s| s.remove_curve(curve));
                self.report(result.map_err(|e| e.to_string()));
            }
            Message::CurvePress {
                curve,
                frame,
                value,
                hit,
                width,
            } => self.curve_press(curve, (frame, value), hit, width),
            Message::CurveMove { frame, value, alt } => self.curve_move(frame, value, alt),
            Message::StartRename(what) => {
                let state = self.session.state();
                let name = match what {
                    Renaming::Track(track) => state.track(track).map(|t| t.name.clone()),
                    Renaming::Curve(curve) => state.curve(curve).map(|c| c.name.clone()),
                };
                self.renaming = name.map(|name| (what, name));
            }
            Message::RenameText(name) => {
                if let Some((_, typed)) = &mut self.renaming {
                    *typed = name;
                }
            }
            Message::FinishRename => self.finish_rename(),
            Message::StartWire(pin) => self.wiring = Some(pin),
            Message::PickUpWire(connection, from, pair) => {
                self.wiring = Some(from);
                self.rewiring = Some((connection, pair));
            }
            Message::FinishWire(to) if self.rewiring.is_some() => {
                self.wiring = None;
                // Dropped anywhere but a fitting input, the wire stays where it was.
                if let (Some((id, pair)), Some(to)) = (self.rewiring.take(), to)
                    && let Some((endpoint, input, side)) =
                        reconnect_target(self.session.state(), id, to, pair)
                {
                    let result = self.bridge.edit(&mut self.session, |s| {
                        s.reconnect(id, endpoint, input, side)
                    });
                    self.report(result.map_err(|e| e.to_string()));
                }
            }
            Message::FinishWire(to) => {
                if let (Some(from), Some(to)) = (self.wiring.take(), to)
                    && can_connect(self.session.state(), from, to)
                {
                    let result = self.bridge.edit(&mut self.session, |s| {
                        s.connect_sides(
                            from.endpoint,
                            from.port,
                            from.side,
                            to.endpoint,
                            to.port,
                            to.side,
                        )
                    });
                    self.report(result.map(|_| ()).map_err(|e| e.to_string()));
                }
                self.wiring = None;
            }
            Message::Select(selection) => {
                // A click on the board leaves any field being typed.
                self.node_text = None;
                self.dialog.close();
                self.selection = selection;
            }
            Message::DragNode(node, to, chain) => {
                // The members and their corners are taken when the drag begins.
                let start = match self.moving.take() {
                    Some(Moving::Nodes { dragged, start, .. }) if dragged == node => start,
                    _ => {
                        let board = self.board(iced::Size::ZERO);
                        let members = if chain {
                            crate::joins::chain(&board, node)
                        } else {
                            [node].into()
                        };
                        board
                            .nodes
                            .iter()
                            .filter(|n| members.contains(&n.id))
                            .map(|n| (n.id, n.rect.position()))
                            .collect()
                    }
                };
                self.moving = Some(Moving::Nodes {
                    dragged: node,
                    start,
                    to,
                });
            }
            Message::DragOutput(y) => self.moving = Some(Moving::Output(y)),
            Message::DragShape(connection, shape) => {
                self.moving = Some(Moving::Shape(connection, shape));
            }
            Message::AddWirePoint(connection, shape, index) => {
                self.selection = Some(Selection::Grip(connection, Grip::Point(index)));
                let result = self
                    .bridge
                    .edit(&mut self.session, |s| s.shape_wire(connection, shape));
                self.report(result.map_err(|e| e.to_string()));
            }
            Message::Drop => {
                let result = match self.moving.take() {
                    Some(Moving::Nodes { dragged, start, to }) => {
                        let (shown, snap) = self.placed(dragged, &start, to);
                        let mut moves: Vec<(NodeId, Position)> = shown
                            .nodes
                            .iter()
                            .filter(|n| start.contains_key(&n.id))
                            .filter_map(|n| Some((n.id, n.position?)))
                            .collect();
                        let (joins, unshape) = match snap {
                            Some(snap) => {
                                moves.extend(snap.pin);
                                (snap.joins, snap.unshape)
                            }
                            None => (Vec::new(), Vec::new()),
                        };
                        self.bridge
                            .edit(&mut self.session, |s| s.place_nodes(moves, joins, unshape))
                    }
                    Some(Moving::Output(y)) => self
                        .bridge
                        .edit(&mut self.session, |s| s.move_output(Some(y))),
                    Some(Moving::Shape(id, shape)) => self
                        .bridge
                        .edit(&mut self.session, |s| s.shape_wire(id, shape)),
                    None => Ok(()),
                };
                self.report(result.map_err(|e| e.to_string()));
            }
            Message::DeleteSelection => {
                // Delete and Backspace edit the text being typed instead.
                if self.renaming.is_some() || self.node_text.is_some() {
                    return;
                }
                // With the curve editor open, they remove its selected anchor instead; the patch
                // board beneath the dialog still hears them.
                if self.curve_editing().is_some() {
                    self.dialog_message(DialogMessage::RemoveCurveAnchor);
                    return;
                }
                match self.selection {
                    Some(Selection::Wire(id)) => {
                        self.selection = None;
                        let result = self.bridge.edit(&mut self.session, |s| s.disconnect(id));
                        self.report(result.map_err(|e| e.to_string()));
                    }
                    Some(Selection::Grip(id, grip)) => {
                        self.selection = Some(Selection::Wire(id));
                        let shape = self
                            .session
                            .state()
                            .connection(id)
                            .and_then(|c| crate::wire_edit::remove(&c.shape, grip));
                        if let Some(shape) = shape {
                            let result = self
                                .bridge
                                .edit(&mut self.session, |s| s.shape_wire(id, shape));
                            self.report(result.map_err(|e| e.to_string()));
                        }
                    }
                    Some(Selection::Node(node)) => self.delete_node(node),
                    None => {}
                }
            }
            Message::AddNode(choice) => {
                let kind = match choice {
                    NewNode::MidiOut => self.first_midi_out(),
                    _ => choice.kind(),
                };
                let result = self.bridge.edit(&mut self.session, |s| s.add_node(kind));
                match result {
                    Ok(node) => {
                        self.dialog.close();
                        self.selection = Some(Selection::Node(node));
                    }
                    Err(error) => self.status = Some(error.to_string()),
                }
            }
            Message::NodeText(node, text) => {
                if self.dialog_mixer().is_some_and(|(mixer, _)| mixer == node) {
                    self.dialog.focus_channels();
                }
                self.node_text = Some((node, text));
            }
            Message::StepMixerChannels(node, delta) => self.step_channels(node, delta),
            Message::Dialog(message) => self.dialog_message(message),
            Message::CommitNodeText => {
                if let Some((node, text)) = self.node_text.take() {
                    self.commit_node_text(node, &text);
                }
            }
            Message::Archive => {
                self.status = match self.services.archive(&self.session) {
                    Ok(Some(name)) => Some(format!("Archived {name}")),
                    Ok(None) => None,
                    Err(message) => Some(message),
                };
            }
            Message::Export => {
                let offer = self.services.export_offer();
                self.export_dialog = Some(ExportDialog::new(self.export_settings, offer));
            }
            Message::ExportSettings(settings) => {
                if let Some(dialog) = &mut self.export_dialog {
                    dialog.set(settings);
                }
            }
            Message::ConfirmExport => {
                if let Some(dialog) = self.export_dialog.take() {
                    self.export_settings = dialog.settings;
                    if let Some(path) = self.services.pick_export_path(&dialog.settings) {
                        self.export(&path, &dialog.settings);
                    }
                }
            }
            Message::CancelExport => self.export_dialog = None,
            Message::DismissAlert => self.alert = None,
            Message::AlertAction(action) => {
                if let Some(alert) = &mut self.alert {
                    alert.act(action);
                }
            }
            Message::RefreshDevices => self.refresh_devices(),
            Message::Device(choice) => {
                if self.engine.is_playing() {
                    self.status =
                        Some("Pause or stop playback to change the audio device.".to_owned());
                } else if self.services.audio_lost() {
                    self.recover_audio(Some(&choice.id));
                } else {
                    let result = self.services.set_device(&choice.id);
                    self.report(result);
                    self.refresh_devices();
                    self.inputs = self.services.input_channels();
                }
                if self.status.is_none() {
                    self.status = self.conversion_notice();
                }
            }
        }
    }

    /// The selected node and its channel count, if it is a mixer: the mixer whose dialog is open.
    pub(crate) fn dialog_mixer(&self) -> Option<(NodeId, usize)> {
        let Some(Selection::Node(id)) = self.selection else {
            return None;
        };
        self.channel_count(id).map(|channels| (id, channels))
    }

    /// Mixer `node`'s channel count; `None` if it is not a mixer.
    fn channel_count(&self, node: NodeId) -> Option<usize> {
        match self.session.state().node(node)?.kind {
            NodeKind::Mixer { channels, .. } => Some(channels),
            _ => None,
        }
    }

    /// Node `node`'s parameters as its dialog shows them; `None` unless it is a mixer or a
    /// built-in effect this build knows.
    pub(crate) fn parameters(&self, node: NodeId) -> Option<NodeParameters<'_>> {
        self.catalog.view(
            self.session.state(),
            node,
            self.dialog.live(),
            self.engine.is_playing(),
            self.engine.playhead(),
        )
    }

    /// The open dialog's control with the keyboard focus, if any.
    pub fn focus(&self) -> Option<DialogFocus> {
        self.dialog.focus()
    }

    /// The mixer dialog control with the keyboard focus, if any.
    pub fn mixer_focus(&self) -> Option<MixerFocus> {
        self.dialog.mixer_focus()
    }

    /// The effect dialog control with the keyboard focus, if any, by index into its kind's
    /// parameters.
    pub fn effect_focus(&self) -> Option<usize> {
        self.dialog.effect_focus()
    }

    /// The selected node, whose dialog is open, if any.
    fn open_node(&self) -> Option<NodeId> {
        match self.selection {
            Some(Selection::Node(node)) => Some(node),
            _ => None,
        }
    }

    /// Hands `message` to the node dialog and carries out what it asks.
    fn dialog_message(&mut self, message: DialogMessage) {
        let cx = Context {
            catalog: &self.catalog,
            state: self.session.state(),
            playing: self.engine.is_playing(),
            open: self.open_node(),
            playhead: self.engine.playhead(),
        };
        let commands = self.dialog.update(message, &cx);
        self.run(commands);
    }

    /// Hands the dragged curves waiting in `live_curves` to their node, once the last plan has
    /// reached the audio thread: a drag moves faster than plans are taken, so only the latest
    /// shape is sent and the ones between are dropped.
    fn draw_live_curves(&mut self) {
        if self.bridge.is_pending() {
            let result = self.bridge.commit();
            self.report(result.map_err(|e| e.to_string()));
            if self.bridge.is_pending() {
                return;
            }
        }
        if let Some((node, curves)) = self.live_curves.take() {
            let result = self.bridge.draw_live(node, &curves);
            self.report(result.map_err(|e| e.to_string()));
        }
    }

    /// The node dialog's curve editor, if it is open.
    pub(crate) fn curve_editing(&self) -> Option<&crate::curve_editing::CurveEditing> {
        self.dialog.curve_editing(self.open_node())
    }

    /// Carries out what the node dialog asked for, in order.
    fn run(&mut self, commands: Vec<Command>) {
        for command in commands {
            match command {
                Command::Edit(edit) => {
                    // A recorded edit supersedes a drag's shape still waiting to be handed over.
                    self.live_curves = None;
                    let result = self.bridge.edit(&mut self.session, |s| s.apply(edit));
                    self.report(result.map_err(|e| e.to_string()));
                }
                Command::SetLive { node, name, value } => {
                    if let Some(parameter) = self.bridge.parameter(node, &name) {
                        parameter.set(value);
                    }
                }
                Command::DrawLive { node, curves } => {
                    self.live_curves = Some((node, curves));
                    self.draw_live_curves();
                }
                Command::Status(message) => self.status = Some(message),
                Command::StepChannels(node, delta) => self.step_channels(node, delta),
                Command::CommitNodeText => {
                    if let Some((node, text)) = self.node_text.take() {
                        self.commit_node_text(node, &text);
                    }
                }
                Command::TogglePort { node, name } => self.toggle_port(node, &name),
                Command::ImportSamples { node, kit } => self.import_samples(node, kit),
            }
        }
    }

    /// Asks for sample files, imports them and adds their zones to sampler `node` as one step
    /// (`docs/architecture/node-dialogs.md` "Sampler zones"); a zone whose file the engine could
    /// not load is reported on the status line.
    fn import_samples(&mut self, node: NodeId, kit: bool) {
        if self.refuse_while_playing("add samples") {
            return;
        }
        let title = if kit {
            "Kit not added"
        } else {
            "Sample not added"
        };
        let import = match self.services.import_samples(kit) {
            Ok(import) => import,
            Err(message) => {
                self.alert = Some(Alert::new(title, message));
                return;
            }
        };
        let Some(NodeKind::Instrument { zones, .. }) =
            self.session.state().node(node).map(|n| &n.kind)
        else {
            return;
        };
        let mut zones = zones.clone();
        let before = zones.len();
        let mut skipped = import.skipped;
        if kit {
            let (added, left_out) = crate::kit_map::kit_zones(import.imported);
            zones.extend(added);
            skipped.extend(
                left_out
                    .into_iter()
                    .map(|name| format!("{name}: no free key left (keys 82 to 127 are taken)")),
            );
        } else {
            zones.extend(
                import
                    .imported
                    .into_iter()
                    .map(crate::sampler_zones::sample_zone),
            );
        }
        let added = zones.len() - before;
        if zones.len() > MAX_ZONES {
            self.alert = Some(Alert::new(
                title,
                format!(
                    "The sampler has {before} zones and this would add {added}, but a sampler \
                     holds at most {MAX_ZONES}. Remove some zones, or choose a folder with fewer \
                     files."
                ),
            ));
            return;
        }
        if added > 0 {
            let result = self
                .bridge
                .edit(&mut self.session, |s| s.set_zones(node, zones));
            if let Err(error) = result {
                self.alert = Some(Alert::new(title, error.to_string()));
                return;
            }
        }
        self.status = (kit && added > 0).then(|| format!("Added {added} samples."));
        if !skipped.is_empty() {
            let (title, message) = match (added, kit) {
                (0, true) => (
                    title,
                    "None of the folder's files could be added.".to_owned(),
                ),
                (0, false) => (title, "The file could not be added.".to_owned()),
                _ => (
                    "Some files were skipped",
                    format!(
                        "Added {added} samples; {} files could not be added.",
                        skipped.len()
                    ),
                ),
            };
            self.alert = Some(Alert::with_items(title, message, skipped));
        }
        self.report_bridge_warnings();
    }

    /// Shows the engine bridge's latest warning, if any, on the status line.
    fn report_bridge_warnings(&mut self) {
        if let Some(warning) = self.bridge.take_warnings().pop() {
            self.status = Some(warning);
        }
    }

    /// Deletes node `node` and its connections as one step, closing its dialog if open.
    fn delete_node(&mut self, node: NodeId) {
        let result = self.bridge.edit(&mut self.session, |s| s.remove_node(node));
        self.report(result.map_err(|e| e.to_string()));
        if self.selection == Some(Selection::Node(node)) {
            self.selection = None;
            self.dialog.close();
        }
    }

    /// Changes mixer `node`'s channel count by `delta`, within [`App::channel_range`], as one
    /// step; what was typed in its field is dropped.
    fn step_channels(&mut self, node: NodeId, delta: i32) {
        let (Some(channels), Some(range)) = (self.channel_count(node), self.channel_range(node))
        else {
            return;
        };
        if self.node_text.as_ref().is_some_and(|(n, _)| *n == node) {
            self.node_text = None;
        }
        let wanted = channels
            .saturating_add_signed(delta as isize)
            .clamp(*range.start(), *range.end());
        if wanted != channels {
            let result = self.bridge.edit(&mut self.session, |s| {
                s.apply(Edit::SetMixerChannels {
                    node,
                    channels: wanted,
                })
            });
            self.report(result.map_err(|e| e.to_string()));
        }
    }

    /// Records `text`, typed in node `node`'s dialog field, as one step: a feedback delay's time,
    /// or a mixer's channel count clamped into [`App::channel_range`]. A MIDI output's latency
    /// goes to the app settings instead, not the project.
    fn commit_node_text(&mut self, node: NodeId, text: &str) {
        let kind = self.session.state().node(node).map(|n| &n.kind);
        if let Some(NodeKind::MidiOut { port, .. }) = kind {
            let port = port.clone();
            self.set_midi_out_latency(&port, text);
            return;
        }
        let edit = match kind {
            Some(NodeKind::FeedbackDelay { .. }) => match text.trim().parse::<f64>() {
                Ok(seconds) => Edit::SetDelay { node, seconds },
                Err(_) => {
                    self.status = Some(format!("{text:?} is not a time in seconds"));
                    return;
                }
            },
            Some(&NodeKind::Mixer { channels, .. }) => {
                let Ok(typed) = text.trim().parse::<usize>() else {
                    self.status = Some(format!("{text:?} is not a channel count"));
                    return;
                };
                let Some(range) = self.channel_range(node) else {
                    return;
                };
                let wanted = typed.clamp(*range.start(), *range.end());
                if wanted == channels {
                    return;
                }
                Edit::SetMixerChannels {
                    node,
                    channels: wanted,
                }
            }
            _ => return,
        };
        let result = self.bridge.edit(&mut self.session, |s| s.apply(edit));
        self.report(result.map_err(|e| e.to_string()));
    }

    /// A mixer or effect parameter's value as shown ([`NodeParameters::value`]); 0 for a node
    /// with no parameters.
    pub fn parameter_value(&self, node: NodeId, name: &str) -> f32 {
        self.parameters(node).map_or(0.0, |p| p.value(name))
    }

    fn play(&mut self) {
        // From the end there is nothing to play: start from the return point, or from the top
        // if that is at the end too.
        let end = self.project_end();
        if !self.engine.is_playing() && self.engine.playhead() >= end {
            let from = if self.return_point < end {
                self.return_point
            } else {
                0
            };
            let result = self.engine.locate(from, self.services.streams());
            self.report(result.map_err(|e| e.to_string()));
        }
        if !self.engine.is_playing() && !self.load_feeds() {
            return;
        }
        let result = self.engine.play(self.services.streams());
        self.report(result.map_err(|e| e.to_string()));
    }

    /// Gives the engine feeds and MIDI players for the tracks if they changed since it last took
    /// them. Returns
    /// `false`, with the reason on the status line, if that failed. Only while stopped.
    pub(crate) fn load_feeds(&mut self) -> bool {
        if self.loaded.as_ref() == Some(&self.session.state().tracks) {
            return true;
        }
        let sources = self.bridge.sources();
        match self.services.track_feeds(self.session.state(), &sources) {
            Ok(feeds) => {
                if let Err(error) = self.engine.set_tracks(feeds) {
                    self.status = Some(error.to_string());
                    return false;
                }
                let midi =
                    engine_bridge::midi_tracks(self.session.state(), &self.bridge.event_sources());
                if let Err(error) = self.engine.set_midi_tracks(midi) {
                    self.status = Some(error.to_string());
                    return false;
                }
                self.loaded = Some(self.session.state().tracks.clone());
                true
            }
            Err(message) => {
                self.status = Some(message);
                false
            }
        }
    }

    /// Imports through the file dialog: each file as a new track, or with `into`, as a clip on
    /// that track from the playhead on, end to end. Each file is one step.
    fn import(&mut self, into: Option<TrackId>) {
        if self.refuse_while_playing("import") {
            return;
        }
        let imported = match self.services.import() {
            Ok(imported) => imported,
            Err(message) => {
                self.alert = Some(Alert::new("Import failed", message));
                return;
            }
        };
        let mut position = self.engine.playhead();
        for track in imported {
            let clip = project_model::Clip::new(track.source, 0, track.frames, 0);
            let result = match into {
                None => self
                    .bridge
                    .edit(&mut self.session, |s| {
                        s.add_track_with_clip(&track.name, track.layout, clip)
                    })
                    .map(|_| ()),
                Some(id) => {
                    let clip = project_model::Clip { position, ..clip };
                    let end = clip.end();
                    let added = self
                        .bridge
                        .edit(&mut self.session, |s| s.add_clip(id, clip));
                    if added.is_ok() {
                        position = end;
                    }
                    added.map(|_| ())
                }
            };
            if let Err(error) = result {
                self.status = Some(format!("{}: {error}", track.name));
            }
        }
        self.refresh_lanes();
    }

    /// A press in a lane: with `extend`, moves the selection's nearer edge (or selects from the
    /// playhead on the current track); otherwise seeks, clears the selection and starts a drag.
    fn lane_press(&mut self, track: TrackId, frame: u64, extend: bool) {
        if extend {
            let state = self.session.state();
            let selection = match self.range.and_then(|r| r.extended(state, (track, frame))) {
                Some(selection) => selection,
                None => RangeSelection {
                    anchor: (self.paste_target().unwrap_or(track), self.engine.playhead()),
                    head: (track, frame),
                },
            };
            self.range = Some(selection);
            self.drag = Some(selection.anchor);
            return;
        }
        self.seek(frame);
        self.current_track = Some(track);
        self.range = None;
        self.curve_point = None;
        self.drag = Some((track, frame));
    }

    /// The pointer, dragging, is over `track` at `frame`: the selection runs from the drag's
    /// start to there, once it has gone further than a click's wobble.
    fn lane_drag(&mut self, track: TrackId, frame: u64) {
        let Some(anchor) = self.drag else {
            return;
        };
        let wobble = self.samples_per_column().saturating_mul(DRAG_COLUMNS);
        if self.range.is_none() && track == anchor.0 && frame.abs_diff(anchor.1) < wobble {
            return;
        }
        self.range = Some(RangeSelection {
            anchor,
            head: (track, frame),
        });
    }

    fn cut(&mut self) {
        let Some((tracks, range)) = self.selected_range() else {
            return;
        };
        if self.refuse_while_playing("cut") {
            return;
        }
        let result = self
            .bridge
            .edit(&mut self.session, |s| s.cut_range(&tracks, range));
        match result {
            Ok(excerpt) => self.clipboard = Some(excerpt),
            Err(error) => self.status = Some(error.to_string()),
        }
        self.refresh_lanes();
    }

    fn delete_range(&mut self) {
        // Delete and Backspace edit the text being typed instead.
        if self.renaming.is_some() || self.node_text.is_some() {
            return;
        }
        // With the node dialog's curve editor open, its selected anchor goes, as one step.
        if self.curve_editing().is_some() {
            self.dialog_message(DialogMessage::RemoveCurveAnchor);
            return;
        }
        // A selected curve point goes first, as one step.
        if let Some((curve, i)) = self.curve_point()
            && !self.node_dialog_open()
        {
            if self.refuse_while_playing("edit curves") {
                return;
            }
            let points = self.curve_points(curve);
            if let Some(next) = curve_edit::remove(&points, i) {
                self.set_curve(curve, next);
            }
            self.curve_point = None;
            return;
        }
        let Some((tracks, range)) = self.selected_range() else {
            return;
        };
        if self.refuse_while_playing("delete") {
            return;
        }
        let result = self
            .bridge
            .edit(&mut self.session, |s| s.delete_range(&tracks, range));
        self.report(result.map_err(|e| e.to_string()));
        self.refresh_lanes();
    }

    fn paste(&mut self) {
        let (Some(excerpt), Some(track)) = (self.clipboard.clone(), self.paste_target()) else {
            return;
        };
        if self.refuse_while_playing("paste") {
            return;
        }
        let position = self.engine.playhead();
        let result = self
            .bridge
            .edit(&mut self.session, |s| s.paste(&excerpt, track, position));
        self.report(result.map(|_| ()).map_err(|e| e.to_string()));
        self.refresh_lanes();
    }

    /// Moves the playhead to `frame` and makes it the return point, bringing it into view.
    fn seek(&mut self, frame: u64) {
        let result = self.engine.locate(frame, self.services.streams());
        self.report(result.map_err(|e| e.to_string()));
        self.return_point = frame;
        let span = self.view_span();
        if frame < self.start || frame >= self.start.saturating_add(span) {
            // Centred, within the scroll bound; the engine may not report the new playhead
            // yet, so the bound takes in `frame` itself.
            let bound = self.scroll_bound().max(frame);
            self.start = frame.saturating_sub(span / 2).min(last_start(bound, span));
            self.refresh_lanes();
        }
    }

    /// Readies the project to be closed for another (`docs/architecture/user-interface.md`
    /// "Application startup"): finishes any typing, stops the transport, discards a pass still
    /// being recorded, disarms, and saves any change.
    pub fn close(&mut self) {
        self.finish_rename();
        self.finish_tempo();
        let _ = self.engine.stop();
        self.discard_pass();
        self.autosave();
    }

    /// Whether another project can be opened or created: stopped, nothing armed, and no take
    /// still being saved.
    pub fn can_switch_project(&self) -> bool {
        !self.engine.is_playing() && self.arming.is_empty() && !self.recording_pending()
    }

    /// Sets the window's scale factor: physical pixels per logical pixel. Ignores one that is
    /// not finite and positive.
    pub fn set_scale_factor(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.scale_factor = scale;
        }
    }

    /// Uses the light or dark chrome.
    pub fn set_tone(&mut self, tone: Tone) {
        self.tone = tone;
        self.generation = self.generation.wrapping_add(1);
    }

    fn finish_rename(&mut self) {
        let Some((what, name)) = self.renaming.take() else {
            return;
        };
        let name = name.trim().to_owned();
        let state = self.session.state();
        let unchanged = match what {
            Renaming::Track(track) => state.track(track).is_none_or(|t| t.name == name),
            Renaming::Curve(curve) => state.curve(curve).is_none_or(|c| c.name == name),
        };
        if name.is_empty() || unchanged {
            return;
        }
        let result = self.bridge.edit(&mut self.session, |s| match what {
            Renaming::Track(track) => s.apply(Edit::RenameTrack { track, name }),
            Renaming::Curve(curve) => s.rename_curve(curve, &name),
        });
        self.report(result.map_err(|e| e.to_string()));
    }

    /// Adds "Curve N", for the lowest N no curve is named, holding one point at frame 0 halfway
    /// up, as one step. Refused while playing.
    fn add_curve(&mut self) {
        if self.refuse_while_playing("add a curve") {
            return;
        }
        let state = self.session.state();
        let name = (1..)
            .map(|n| format!("Curve {n}"))
            .find(|name| state.curves.iter().all(|c| c.name != *name))
            .unwrap_or_default();
        let result = modulation::Curve::new(vec![modulation::Point::new(0, 0.5)])
            .map_err(|e| e.to_string())
            .and_then(|curve| {
                self.bridge
                    .edit(&mut self.session, |s| s.add_curve(&name, curve))
                    .map_err(|e| e.to_string())
            });
        self.report(result.map(|_| ()));
    }

    /// Curve `curve`'s points; empty if there is no such curve.
    fn curve_points(&self, curve: CurveId) -> Vec<modulation::Point> {
        self.session
            .state()
            .curve(curve)
            .map(|lane| lane.curve.points().to_vec())
            .unwrap_or_default()
    }

    /// Replaces curve `curve`'s points as one step.
    fn set_curve(&mut self, curve: CurveId, points: Vec<modulation::Point>) {
        let result = self
            .bridge
            .edit(&mut self.session, |s| s.set_curve(curve, points));
        self.report(result.map_err(|e| e.to_string()));
    }

    /// A press on curve lane `curve` at `at` (a frame and a value), `width` pixels wide: selects
    /// and starts dragging the point or handle it `hit`; or, within [`CURVE_REACH`] of the curve,
    /// adds a point there as one step and selects it; or, further away, seeks there. While
    /// playing a press only selects or seeks; adding and dragging are refused.
    fn curve_press(&mut self, curve: CurveId, at: (f64, f32), hit: Option<Grab>, width: f32) {
        let points = self.curve_points(curve);
        // Delete then removes the curve point, not a wire selected earlier.
        if matches!(
            self.selection,
            Some(Selection::Wire(_) | Selection::Grip(..))
        ) {
            self.selection = None;
        }
        if let Some(grab) = hit {
            let (Grab::Anchor(i) | Grab::In(i) | Grab::Out(i)) = grab;
            self.curve_point = Some((curve, i));
            if self.refuse_while_playing("edit curves") {
                return;
            }
            let span = self.view_span().max(1) as f64;
            self.curve_drag = Some(CurveDrag {
                curve,
                grab,
                press: at,
                scale: (f64::from(width) / span, f64::from(crate::view::LANE_HEIGHT)),
                origin: points.clone(),
                live: points,
            });
            return;
        }
        let frame = at.0.round().max(0.0) as i64;
        let on_curve = modulation::Curve::new(points.clone())
            .map_or(modulation::EMPTY_VALUE, |c| c.value_at(frame));
        if (on_curve - at.1).abs() * crate::view::LANE_HEIGHT > CURVE_REACH {
            self.seek(frame as u64);
            return;
        }
        if self.refuse_while_playing("edit curves") {
            return;
        }
        if let Some((next, i)) = curve_edit::add(&points, frame, at.1) {
            self.set_curve(curve, next);
            self.curve_point = Some((curve, i));
        }
    }

    /// The pointer, dragging from a curve press, is at `frame` and `value`: the grabbed point or
    /// handle moves by as much as the pointer has from the press. A shape that is not a valid
    /// curve is ignored, so the drag stays at its last valid place.
    fn curve_move(&mut self, frame: f64, value: f32, alt: bool) {
        let Some(drag) = &mut self.curve_drag else {
            return;
        };
        let (d_frame, d_value) = (frame - drag.press.0, value - drag.press.1);
        let origin = &drag.origin;
        let moved = match drag.grab {
            Grab::Anchor(i) => origin.get(i).and_then(|p| {
                curve_edit::move_anchor(origin, i, p.frame as f64 + d_frame, p.value + d_value)
            }),
            Grab::In(i) | Grab::Out(i) => origin.get(i).and_then(|p| {
                let (side, handle) = match drag.grab {
                    Grab::In(_) => (Side::In, p.in_handle),
                    _ => (Side::Out, p.out_handle),
                };
                curve_edit::move_handle(
                    origin,
                    i,
                    side,
                    handle.d_frame + d_frame,
                    handle.d_value + d_value,
                    !alt,
                    drag.scale,
                )
            }),
        };
        if let Some(points) = moved {
            drag.live = points;
        }
    }

    /// Ends a curve drag, recording its shape as one step if it changed.
    fn finish_curve_drag(&mut self) {
        if let Some(drag) = self.curve_drag.take()
            && drag.live != drag.origin
        {
            self.set_curve(drag.curve, drag.live);
        }
    }

    /// Gives node `node`'s parameter `name` the lowest free curve port, or takes its port away,
    /// as one step.
    fn toggle_port(&mut self, node: NodeId, name: &str) {
        let assigned = self
            .session
            .state()
            .node(node)
            .is_some_and(|n| n.curve_ports.contains_key(name));
        let result = self.bridge.edit(&mut self.session, |s| {
            if assigned {
                s.unassign_curve_port(node, name)
            } else {
                s.assign_curve_port(node, name).map(|_| ())
            }
        });
        self.report(result.map_err(|e| e.to_string()));
    }

    /// Reports and returns `true` while playing: `what` waits for the transport to stop.
    pub(crate) fn refuse_while_playing(&mut self, what: &str) -> bool {
        let playing = self.engine.is_playing();
        if playing {
            self.status = Some(format!("Stop playback to {what}."));
        }
        playing
    }

    /// The device in use, if any.
    pub(crate) fn current_device(&self) -> Option<&crate::services::DeviceChoice> {
        let (choices, current) = &self.devices;
        choices.iter().find(|c| Some(&c.id) == current.as_ref())
    }

    /// The audio devices present when last read, for the device dropdown.
    pub fn device_choices(&self) -> &[crate::services::DeviceChoice] {
        &self.devices.0
    }

    /// Re-reads the device list and the device in use.
    pub(crate) fn refresh_devices(&mut self) {
        self.devices = self.services.devices();
    }

    fn history(&mut self, undo: bool) {
        if self.refuse_while_playing("undo or redo") {
            return;
        }
        let result = if undo {
            self.bridge.undo(&mut self.session)
        } else {
            self.bridge.redo(&mut self.session)
        };
        self.report(result.map(|_| ()).map_err(|e| e.to_string()));
        if !self.arming.is_empty() {
            // Undo or redo may have removed an armed track.
            self.sync_arming();
        }
        self.refresh_lanes();
    }

    /// Zooms to `zoom`, keeping the playhead in place if it is in view, else the view's centre.
    fn zoom(&mut self, zoom: Zoom) {
        self.following = false;
        let old = self.samples_per_column();
        let anchor = match self.playhead_fraction() {
            Some(_) => self.engine.playhead(),
            None => self.start.saturating_add(self.view_span() / 2),
        };
        let within =
            self.start.saturating_add(self.view_span()) <= self.scroll_bound().saturating_add(1);
        self.zoom = zoom;
        self.start = zoomed_start(self.start, old, self.samples_per_column(), anchor);
        if within {
            self.start = self.start.min(self.max_start());
        }
        self.refresh_lanes();
    }

    /// Stops playback that has reached the project's end, leaving the playhead there; the
    /// return point is kept for Stop and the next Play. Recording runs on past the end.
    fn stop_at_end(&mut self) {
        let end = self.project_end();
        if !self.engine.is_playing() || self.engine.is_recording() || self.engine.playhead() < end {
            return;
        }
        let result = self
            .engine
            .stop()
            .and_then(|()| self.engine.locate(end, self.services.streams()));
        self.report(result.map_err(|e| e.to_string()));
    }

    /// Pages the view along with a playing playhead (`docs/architecture/user-interface.md`
    /// "Transport and seeking"): once it has been seen in view, reaching 80 % of the lane's
    /// width moves the view to put it at 20 %, or as far as the scroll bound allows. A playhead
    /// out of view that was not followed there is left alone.
    fn follow_playhead(&mut self) {
        if !self.engine.is_playing() {
            self.following = false;
            return;
        }
        let playhead = self.engine.playhead();
        let span = self.view_span();
        if playhead >= self.start && playhead < self.start.saturating_add(span) {
            self.following = true;
        }
        if self.following && playhead >= self.start.saturating_add(span * 4 / 5) {
            // Within the scroll bound, which takes in the playhead, and never backwards.
            let target = playhead.saturating_sub(span / 5).min(self.max_start());
            if target > self.start {
                self.start = target;
                self.refresh_lanes();
            }
        }
    }

    /// Recomputes every track's lanes for the visible stretch. While a node dialog covers them
    /// and the tracks and their channels are unchanged, it only marks them out of date, to be
    /// recomputed when the dialog closes (`docs/architecture/user-interface.md` "Layout").
    pub(crate) fn refresh_lanes(&mut self) {
        if self.node_dialog_open() && self.lanes_fit_tracks() {
            self.lanes_stale = true;
            return;
        }
        self.lanes_stale = false;
        // The hovered note's index may now be another note's.
        self.note_hover = None;
        let (start, spc, display) = (self.start, self.samples_per_column(), self.display);
        let services = self.services.as_mut();
        self.lanes = self
            .session
            .state()
            .tracks
            .iter()
            .map(|track| (track.id, lanes(track, start, spc, display, services)))
            .collect();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Whether a node's dialog is open over the track pane.
    pub(crate) fn node_dialog_open(&self) -> bool {
        matches!(self.selection, Some(Selection::Node(id)) if self.session.state().node(id).is_some())
    }

    /// Whether the lanes are one per channel of each track, in track order, as the patch
    /// board's ports need.
    fn lanes_fit_tracks(&self) -> bool {
        let tracks = &self.session.state().tracks;
        tracks.len() == self.lanes.len()
            && tracks
                .iter()
                .zip(&self.lanes)
                .all(|(track, (id, lanes))| track.id == *id && lanes.len() == channels(track))
    }

    /// Where the playhead falls in the visible stretch, as a fraction of its width.
    pub(crate) fn playhead_fraction(&self) -> Option<f32> {
        let span = self.view_span();
        let at = self.engine.playhead().checked_sub(self.start)?;
        (at < span).then(|| at as f32 / span as f32)
    }

    /// The playhead's time for the bottom bar, as [`clock`](crate::transport::clock) formats it
    /// for this project's length.
    pub fn playhead_time(&self) -> String {
        let playhead = self.engine.playhead();
        let longest = self.project_end().max(playhead);
        crate::transport::clock(playhead, self.sample_rate, longest)
    }

    /// The timeline's length for the position bar: the end of the last clip, or further to
    /// take in the visible window and the playhead.
    pub(crate) fn timeline_length(&self) -> u64 {
        self.project_end()
            .max(self.start.saturating_add(self.view_span()))
            .max(self.engine.playhead())
            .max(1)
    }

    /// How far panning and zooming out may scroll (`docs/architecture/user-interface.md`
    /// "Transport and seeking"): the later of the project's end and the playhead.
    fn scroll_bound(&self) -> u64 {
        self.project_end().max(self.engine.playhead())
    }

    /// The furthest view start that panning, zooming out, paging and seeking reach: the scroll
    /// bound at the lane's last column, so a playhead there is drawn, or 0 when it fits.
    fn max_start(&self) -> u64 {
        last_start(self.scroll_bound(), self.view_span())
    }

    /// The project's end: the end of its last clip, or 0 if it has none.
    fn project_end(&self) -> u64 {
        self.session
            .state()
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|(_, c)| c.end()))
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn report(&mut self, result: Result<(), String>) {
        if let Err(message) = result {
            self.status = Some(message);
        }
    }
}

/// The view start of `span` frames that puts frame `bound` last in the view, or 0.
fn last_start(bound: u64, span: u64) -> u64 {
    bound.saturating_add(1).saturating_sub(span)
}
