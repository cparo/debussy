//! The crate's error type.

use crate::routing::{ConnectionId, Endpoint, NodeId};
use crate::types::{ClipId, CurveId, TrackId};

/// Why an edit was refused. A refused edit leaves the project unchanged.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    /// No track has this id.
    #[error("no {0}")]
    UnknownTrack(TrackId),
    /// No clip has this id.
    #[error("no {0}")]
    UnknownClip(ClipId),
    /// A track with this id already exists.
    #[error("{0} already exists")]
    TrackExists(TrackId),
    /// A clip with this id already exists.
    #[error("{0} already exists")]
    ClipExists(ClipId),
    /// A track or layer index out of range.
    #[error("index {index} is not below {limit}")]
    IndexOutOfRange {
        /// The index asked for.
        index: usize,
        /// The index must be below this.
        limit: usize,
    },
    /// A clip's source does not fit its track: mono on a stereo track or the reverse, or audio
    /// on a MIDI track or the reverse.
    #[error("the clip does not match the track's kind")]
    KindMismatch,
    /// A MIDI clip with a gain other than 0 dB or with fades.
    #[error("a MIDI clip has no gain or fades")]
    MidiClipGainOrFade,
    /// MIDI notes or control changes that do not make a valid sequence.
    #[error("not a valid MIDI sequence: {0}")]
    InvalidSequence(String),
    /// A range of no frames: its start is not below its end.
    #[error("a range must be at least one frame long")]
    EmptyRange,
    /// A paste whose lanes run past the last track.
    #[error("the paste needs {needed} tracks from there but {available} remain")]
    NotEnoughTracks {
        /// The lanes in the excerpt.
        needed: usize,
        /// The tracks from the target track down, inclusive.
        available: usize,
    },
    /// A clip of no frames.
    #[error("a clip must be at least one frame long")]
    EmptyClip,
    /// A clip reaching past the end of its source.
    #[error("the clip reaches frame {end} of a source of {frames}")]
    ClipOutsideSource {
        /// Where the clip ends in its source.
        end: u64,
        /// The source's length.
        frames: u64,
    },
    /// A clip ending past the last representable frame of the timeline.
    #[error("the clip ends past the end of the timeline")]
    ClipOutsideTimeline,
    /// Fades that together are longer than the clip.
    #[error("fades of {fades} frames are longer than the clip ({length})")]
    FadesTooLong {
        /// The fade-in and fade-out lengths together.
        fades: u64,
        /// The clip's length.
        length: u64,
    },
    /// A clip gain that is not a finite number of decibels.
    #[error("clip gain must be a finite number of decibels")]
    InvalidGain,
    /// No named version has this name.
    #[error("no version named {0:?}")]
    UnknownVersion(String),
    /// A named version with this name already exists.
    #[error("a version named {0:?} already exists")]
    VersionExists(String),
    /// No routing node has this id.
    #[error("no {0}")]
    UnknownNode(NodeId),
    /// No connection has this id.
    #[error("no {0}")]
    UnknownConnection(ConnectionId),
    /// A routing node with this id already exists.
    #[error("{0} already exists")]
    NodeExists(NodeId),
    /// A connection with this id already exists.
    #[error("{0} already exists")]
    ConnectionExists(ConnectionId),
    /// A connection names a side of a port that is mono.
    #[error("{0:?} has no left or right side there: the port is mono")]
    SideOfMonoPort(Endpoint),
    /// The same ports are already connected.
    #[error("those ports are already connected")]
    AlreadyConnected,
    /// A connection out of the project output, into a track, or to a port a track, bus, delay or
    /// the output does not have.
    #[error("no such port on {0:?}")]
    NoSuchPort(Endpoint),
    /// A track or node that still has connections cannot be removed.
    #[error("{0:?} still has connections")]
    StillConnected(Endpoint),
    /// The node is not of the kind the edit needs.
    #[error("{0} is not of that kind")]
    WrongNodeKind(NodeId),
    /// A parameter value, pan or delay time that is not finite or is out of range.
    #[error("the value is not finite or is out of range")]
    InvalidValue,
    /// A sampler zone outside its limits, or zones on an instrument other than the sampler
    /// (`docs/architecture/instruments.md` "Sampler").
    #[error("not a valid sampler zone: {0}")]
    InvalidZone(&'static str),
    /// An instrument curve the instrument does not draw, or one outside its rules
    /// (`docs/architecture/instruments.md` "Curve envelopes").
    #[error("not a valid instrument curve: {0}")]
    InvalidInstrumentCurve(instruments::CurveCheckError),
    /// A tempo or meter outside the limits (`project_model::tempo`).
    #[error("the tempo or meter is out of range")]
    InvalidTempo,
    /// No automation curve has this id.
    #[error("no {0}")]
    UnknownCurve(CurveId),
    /// An automation curve with this id already exists.
    #[error("{0} already exists")]
    CurveExists(CurveId),
    /// Points that do not make a valid curve, such as a segment turning back in time.
    #[error("not a valid curve: {0}")]
    InvalidCurve(#[from] modulation::CurveError),
    /// The parameter cannot take a curve port: it does not exist, is stopped-only or stepped, or
    /// belongs to an effect this build does not know.
    #[error("parameter {1:?} of {0} cannot be automated")]
    NotAutomatable(NodeId, String),
    /// The parameter already has a curve port.
    #[error("parameter {1:?} of {0} already has a curve port")]
    AlreadyAssigned(NodeId, String),
    /// The parameter has no curve port.
    #[error("parameter {1:?} of {0} has no curve port")]
    NotAssigned(NodeId, String),
    /// A curve port number of 0, or one another parameter of the node already takes.
    #[error("curve port {1} of {0} is not free")]
    CurvePortTaken(NodeId, u32),
    /// Fewer mixer channels would remove a parameter that has a curve port.
    #[error("parameter {1:?} of {0} has a curve port")]
    StillAssigned(NodeId, String),
    /// A connection joining ports of different types: a curve connects only to a curve port,
    /// and an event output only to an event input.
    #[error("those ports carry different kinds of signal")]
    WrongPortType,
    /// A curve port that already has a connection.
    #[error("{0:?} already has a connection")]
    PortTaken(Endpoint),
    /// A key or pitch names outside the limits (`project_model::notation`).
    #[error("not a valid key or pitch name: {0}")]
    InvalidNotation(String),
}
