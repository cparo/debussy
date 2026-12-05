//! The user interface, in `iced` (`docs/architecture/user-interface.md`, ADR-0003, ADR-0056): a
//! top bar, the tracks as waveform or spectrogram lanes beside the right pane, and a bottom bar
//! with the transport.
//!
//! [`App`] holds the project's [`Session`](project_model::Session), the
//! [`Bridge`](engine_bridge::Bridge) running its routing and the engine's control side; I/O
//! reaches it only through [`Services`], which `debussy` implements. [`run`] opens the window,
//! which opens and creates projects through [`Launcher`], also implemented by `debussy`.
//!
//! # Modules
//!
//! - `app`: [`App`] and [`Message`]: state and update logic, tested without a window.
//! - `view`: drawing the window.
//! - `node_dialog`: [`DialogMessage`] and [`DialogFocus`]: the mixer and effect dialogs' shared
//!   keyboard focus and slider drag, returning the edits `App` applies.
//! - `effect_panel`: a built-in effect's controls, from its parameters' metadata.
//! - `node_parameters`: a mixer's or effect's parameters as its dialog shows them, the one view
//!   its controls, display, presets and keys read.
//! - `effect_display`: [`Pixels`] and [`DisplayContext`], the picture above an effect's controls
//!   of the curve its parameter values ask for.
//! - `strip_grid`: rows of strips aligned in columns, each row as tall as its tallest strip.
//! - `reveal`: scrolling the node dialog's focused control into view.
//! - `response_display`: the equalisers' display, their frequency response.
//! - `impulse_display`: the delay's and reverb's display, their impulse response.
//! - `gain_display`: the chorus's and flanger's display, their gain over pink noise.
//! - `note_display`: the synthesizer's display, one note's waveform and spectrogram.
//! - `plot`: the effect displays' plot toolkit: frame, axes, grid, labels and curve.
//! - `stroke`: anti-aliased strokes drawn as coverage into a mask.
//! - `typeface`: the `Typeface` seam and the in-house stroke font behind it.
//! - `click`: the click, the tempo and the meter.
//! - `grid`: the bars and beats grid's lines over the lanes.
//! - `device`: rebuilding the engine when its audio device is lost.
//! - `range_selection`: the range selected in the lanes.
//! - `midi_edit`: the quantize dialog and each MIDI track's instrument.
//! - `recording`: arming, monitoring and recording passes, and [`InputChoice`].
//! - `shortcuts`: keyboard shortcuts.
//! - `waveform`: track lanes from the stored files, and their canvas.
//! - `curve_lane`: an automation curve lane's canvas, and [`Grab`].
//! - `curve_edit`: point edits on a curve that refuse a shape that is not a valid curve.
//! - `raster`: lanes painted into memory at the display scale and blurred.
//! - `transport`: zoom steps and the position bar.
//! - `menu`: [`Menu`] and dropdowns.
//! - `patch_board`: the routing laid out as nodes and wires, the port gutter and the divider.
//! - `theme`: the palette and the light and dark themes.
//! - `services`: [`Services`].
//! - `launcher`: [`Launcher`], opening and creating projects.
//! - `open_requests`: [`OpenRequests`], projects asked for from outside the window.
//! - `shell`: the window's state: the open project, the start screen and switching projects.

#![forbid(unsafe_code)]

mod alert;
mod amplifier_display;
mod app;
mod click;
mod curve_edit;
mod curve_editing;
mod curve_editor;
mod curve_lane;
mod device;
mod effect_display;
mod effect_panel;
mod export_dialog;
mod focus_target;
mod gain_display;
mod grid;
mod icon;
mod impulse_display;
mod instrument_curve_edit;
mod joins;
mod kit_map;
mod launcher;
mod menu;
mod midi_edit;
mod midi_out;
mod mixer_strip;
mod node_dialog;
mod node_parameters;
mod note_display;
mod open_requests;
mod patch_board;
mod plot;
mod range_selection;
mod raster;
mod recording;
mod response_display;
mod reveal;
mod sampler_zones;
mod services;
mod shell;
mod shortcuts;
mod strip_grid;
mod stroke;
mod theme;
mod transfer_display;
mod transport;
mod typeface;
mod view;
mod waveform;
mod wire_edit;

use std::path::PathBuf;
use std::sync::Mutex;

use iced::Task;
use shell::Shell;

pub use alert::Alert;
pub use app::{App, Message, NewNode, Renaming};
pub use curve_lane::Grab;
pub use effect_display::{DisplayContext, Pixels};
pub use export_dialog::{ExportDepth, ExportKind, ExportOffer, ExportSettings, MP3_BITRATES};
pub use joins::{Join, SNAP_REACH};
pub use launcher::{Browse, Launcher, OnWindow, ProjectEntry, Start};
pub use menu::Menu;
pub use midi_edit::QuantizeSettings;
pub use mixer_strip::MixerFocus;
pub use node_dialog::{DialogFocus, DialogMessage};
pub use open_requests::OpenRequests;
pub use patch_board::{
    Board, BoardState, BoardView, Hit, NODE_WIDTH, NodeBox, PORT_SPACING, Pin, Selection, Wire,
};
pub use recording::{InputChoice, METER_FLOOR_DB};
pub use services::{
    ClickPreferences, DeviceChoice, ImportedTrack, MAX_CLICK_LEVEL_DB, MIN_CLICK_LEVEL_DB,
    MidiInputChoice, MidiOutRoute, MidiOutputChoice, MidiTakeFile, PassMarker, Recovered,
    RecoveredMidi, RecoveredPass, SampleImport, Services, TakeFiles, TakeStatus, Takes,
};
pub use theme::Tone;
pub use transport::MAX_SAMPLES_PER_COLUMN;
pub use waveform::{
    Display, LANE_COLUMNS, Lane, MIN_SAMPLES_PER_COLUMN, NoteBar, NoteLane, SPECTRUM_BANDS,
    SPECTRUM_COLUMNS, Spectrum, spectrum_bands,
};
pub use wire_edit::Grip;

/// Opens the main window over `app`, the project open at its path, or the start screen without
/// one, and runs until it closes; projects are opened and created through `launcher`, and those
/// sent through `requests` are opened as if chosen in the Open browser. The chrome opens dark,
/// whatever the system's appearance, until the user toggles it.
///
/// # Errors
///
/// Whatever stops `iced` from opening the window.
pub fn run(
    mut launcher: Box<dyn Launcher>,
    app: Option<(App, PathBuf)>,
    requests: OpenRequests,
) -> iced::Result {
    let on_window = Mutex::new(launcher.on_window());
    // iced may ask for the initial state more than once; only the first gets the app and the
    // launcher.
    let initial = Mutex::new(Some((launcher, app)));
    let inbox = requests.into_inbox();
    iced::application(
        move || {
            let (launcher, app) = initial
                .lock()
                .ok()
                .and_then(|mut a| a.take())
                .map_or((None, None), |(l, a)| (Some(l), a));
            let (app, path) = app.map_or((None, None), |(a, p)| (Some(a), Some(p)));
            (
                Shell::new(launcher, app, path, inbox.clone()),
                Task::batch([
                    iced::window::latest()
                        .and_then(iced::window::scale_factor)
                        .map(Message::Rescaled),
                    tell_of_window(on_window.lock().ok().and_then(|mut f| f.take())),
                ]),
            )
        },
        Shell::update,
        Shell::view,
    )
    .title("Debussy")
    .theme(Shell::theme)
    .subscription(Shell::subscription)
    .run()
}

/// Calls `on_window`, if given, with the window just opened.
fn tell_of_window(on_window: Option<OnWindow>) -> Task<Message> {
    let Some(on_window) = on_window else {
        return Task::none();
    };
    let mut on_window = Some(on_window);
    iced::window::latest().then(move |id| match (id, on_window.take()) {
        (Some(id), Some(on_window)) => iced::window::run(id, on_window).discard(),
        _ => Task::none(),
    })
}
