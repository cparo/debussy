//! The saved format of `project.json` and of each file in `versions/`
//! (`docs/architecture/project.md` "Saved format", ADR-0049).
//!
//! These types are the format; `project_model`'s types are not serialized directly, so a change
//! to the model never silently changes the file. Every field is required and unknown fields are
//! refused. Conversions to the model are in `validate`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The format version this build writes. Older versions are migrated on load (`migrate`).
pub const FORMAT_VERSION: u32 = 14;

/// A whole project file: `project.json`, or a named version with `name` and `saved_at` set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedProject {
    pub format_version: u32,
    /// For a named version: its name. Absent in `project.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// For a named version: when it was first saved, as an ISO 8601 basic UTC stamp; also its
    /// file name. Absent in `project.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<String>,
    /// The project sample rate, in hertz.
    pub sample_rate: u32,
    /// Tracks, top of the arrangement first.
    pub tracks: Vec<SavedTrack>,
    pub nodes: Vec<SavedNode>,
    pub connections: Vec<SavedConnection>,
    /// Since version 3: the height of the project output's L on the patch board; absent for
    /// the automatic layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_y: Option<f32>,
    /// Since version 4: the project's tempo and meter.
    pub tempo: SavedTempo,
    /// Since version 5: the automation curves, in lane order.
    pub curves: Vec<SavedCurve>,
    /// Since version 7: the MIDI sequences clips refer to by index, each saved once however many
    /// clips share it (ADR-0144).
    pub sequences: Vec<SavedSequence>,
}

/// Since version 7: a MIDI sequence (`docs/architecture/project.md` "Editing model").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedSequence {
    /// Its length, in frames at the project rate.
    pub frames: u64,
    /// Notes as `[start, length, channel, pitch, velocity]`, times in frames from the sequence's
    /// start, sorted by (start, channel, pitch).
    pub notes: Vec<[u64; 5]>,
    /// Control changes as `[frame, channel, controller, value]`, sorted by frame.
    pub controls: Vec<[u64; 4]>,
}

/// An automation curve lane (`docs/architecture/automation.md` "Curves in the project").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedCurve {
    pub id: u64,
    pub name: String,
    /// Anchor points in frame order.
    pub points: Vec<SavedPoint>,
}

/// An anchor point of a curve, with its handles as offsets from it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedPoint {
    /// The timeline frame, at the project rate.
    pub frame: i64,
    /// The normalised value, 0 to 1.
    pub value: f32,
    pub in_handle: SavedHandle,
    pub out_handle: SavedHandle,
}

/// A handle's offset from its anchor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedHandle {
    pub d_frame: f64,
    pub d_value: f32,
}

/// The tempo and meter (`docs/architecture/project.md` "Musical time").
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedTempo {
    pub bpm: f64,
    pub beats_per_bar: u8,
    pub beat_unit: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedLayout {
    Mono,
    Stereo,
}

/// Since version 7: what a track holds; before, every track was audio with a `layout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedTrackKind {
    Audio {
        layout: SavedLayout,
    },
    Midi {
        /// Since version 9: the track's key.
        key: SavedKey,
        /// Since version 9: pitch names, in strictly ascending pitch order.
        names: Vec<SavedName>,
    },
}

/// Since version 9: a MIDI track's key (`docs/architecture/track-pane.md` "Key and pitch
/// names"); since version 10 always as `{"mode": "major", "letter": "d", "accidental": "flat"}` or
/// `{"mode": "indefinite"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedKey {
    /// A major key on this tonic.
    Major {
        letter: SavedLetter,
        accidental: SavedAccidental,
    },
    /// A minor key on this tonic.
    Minor {
        letter: SavedLetter,
        accidental: SavedAccidental,
    },
    /// A struct variant, not a unit one, so that unknown fields are refused.
    Indefinite {},
}

/// Since version 9: a key's tonic letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedLetter {
    C,
    D,
    E,
    F,
    G,
    A,
    B,
}

/// Since version 9: a key's tonic accidental.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedAccidental {
    Natural,
    Sharp,
    Flat,
}

/// Since version 9: the name of one pitch of a MIDI track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedName {
    /// The MIDI pitch, 0 to 127.
    pub pitch: u8,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedTrack {
    pub id: u64,
    pub name: String,
    /// Since version 7, in place of `layout`.
    pub kind: SavedTrackKind,
    /// Clips from the bottom layer up.
    pub clips: Vec<SavedClip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedFile {
    /// The file's name within `audio/`.
    pub name: String,
    pub frames: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedSource {
    Mono {
        file: SavedFile,
    },
    Stereo {
        left: SavedFile,
        right: SavedFile,
    },
    /// Since version 7: the sequence at this index in the project's `sequences`.
    Midi {
        sequence: u32,
    },
}

/// Since version 11: the audio a sampler zone plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedSample {
    Mono { file: SavedFile },
    Stereo { left: SavedFile, right: SavedFile },
}

/// Since version 11: how a sampler zone plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedZoneMode {
    OneShot,
    Gated,
}

/// Since version 11: one sampler zone (`docs/architecture/instruments.md` "Sampler").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedZone {
    pub file: SavedSample,
    pub low: u8,
    pub high: u8,
    pub root: u8,
    pub mode: SavedZoneMode,
    /// The choke group, 1–16; absent for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choke: Option<u8>,
    /// Since version 12: semitones up or down, −24 to 24; absent for 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tune: i8,
}

/// Since version 14: an instrument's drawn curve (`docs/architecture/instruments.md` "Curve
/// envelopes").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedInstrumentCurve {
    /// Anchors in x order.
    pub anchors: Vec<SavedAnchor>,
    /// An envelope's sustain anchor, by index; absent for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustain: Option<usize>,
}

/// Since version 14: an anchor of an instrument curve, with its handles as offsets from it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedAnchor {
    /// Seconds on an envelope, a note number on a keyboard curve.
    pub x: f64,
    /// In the curve's unit.
    pub value: f32,
    pub in_handle: SavedAnchorHandle,
    pub out_handle: SavedAnchorHandle,
}

/// Since version 14: an instrument curve handle's offset from its anchor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedAnchorHandle {
    pub dx: f64,
    pub dy: f32,
}

/// Whether a zone's tune is 0, which is left out of the file.
fn is_zero(tune: &i8) -> bool {
    *tune == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedClip {
    pub id: u64,
    pub source: SavedSource,
    /// All times are frames at the project rate.
    pub offset: u64,
    pub length: u64,
    pub position: u64,
    pub gain_db: f32,
    pub fade_in: u64,
    pub fade_out: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedNode {
    pub id: u64,
    pub kind: SavedNodeKind,
    /// Since version 3: where the node sits on the patch board; absent for the automatic
    /// layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<SavedPosition>,
    /// Since version 5: the curve port number, from 1, of each assigned parameter, by name.
    pub curve_ports: BTreeMap<String, u32>,
}

/// A point on the patch board, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedPosition {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedNodeKind {
    /// A built-in effect by stable id, with parameter values by name.
    Effect {
        effect: String,
        parameters: BTreeMap<String, f32>,
    },
    /// Since version 8: a built-in instrument by stable id, with parameter values by name.
    Instrument {
        instrument: String,
        parameters: BTreeMap<String, f32>,
        /// Since version 11: a sampler's zones, first match first; absent when there are none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        zones: Vec<SavedZone>,
        /// Since version 14: the drawn envelopes and keyboard curves by name; absent when every
        /// curve is its default.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        curves: BTreeMap<String, SavedInstrumentCurve>,
    },
    Mixer {
        channels: usize,
        parameters: BTreeMap<String, f32>,
    },
    Bus {
        layout: SavedLayout,
    },
    FeedbackDelay {
        layout: SavedLayout,
        seconds: f64,
    },
    /// Since version 13: a MIDI output, by platform endpoint id and the name shown while it is
    /// missing.
    MidiOut {
        port: String,
        name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SavedEndpoint {
    Track {
        id: u64,
    },
    Output,
    Node {
        id: u64,
    },
    /// Since version 5: an automation curve.
    Curve {
        id: u64,
    },
    /// Since version 5: curve port `port` of node `node`.
    CurvePort {
        node: u64,
        port: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedSide {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedConnection {
    pub id: u64,
    pub from: SavedEndpoint,
    pub output: usize,
    pub to: SavedEndpoint,
    pub input: usize,
    pub pan: f32,
    /// Since version 2: the side of a stereo output taken; absent for the whole port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<SavedSide>,
    /// Since version 2: the side of a stereo input fed; absent for the whole port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<SavedSide>,
    /// Since version 6: the wire's bezier handle at its output end; absent for the automatic
    /// curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_handle: Option<SavedWireHandle>,
    /// Since version 6: the wire's bezier handle at its input end; absent for the automatic
    /// curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_handle: Option<SavedWireHandle>,
    /// Since version 6: the points the wire passes through between its ends, from the output
    /// end; absent for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<SavedWirePoint>,
}

/// A point a wire passes through, in patch-board pixels, with its handles as offsets from it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedWirePoint {
    pub x: f32,
    pub y: f32,
    pub in_handle: SavedWireHandle,
    pub out_handle: SavedWireHandle,
}

/// A wire handle's offset from the pin at its end of the wire, in patch-board pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedWireHandle {
    pub dx: f32,
    pub dy: f32,
}
