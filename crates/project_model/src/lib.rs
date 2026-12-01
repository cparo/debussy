//! The project in memory: tracks, clips, edits as undoable commands, and named versions
//! (`docs/architecture/project.md` "Editing model", "Undo history" and "Named versions").
//! Saving and loading belong to `project_storage`.
//!
//! A [`State`] holds [`Track`]s in display order; each track has a fixed [`TrackKind`] (audio of
//! one channel layout, or MIDI) and its [`Clip`]s from the bottom layer up. A clip plays a stretch
//! of a [`Source`] (one mono file, a left and right pair for a stereo track, or a shared MIDI
//! [`Sequence`]) at a timeline position; an audio clip also has a gain and fades. All times are
//! frames at the project rate.
//!
//! The state also holds the routing (`docs/architecture/project.md` "Routing"): each track is a
//! source [`Endpoint`], the project has one stereo output, and [`Node`]s (effects named by a
//! stable id with parameter values by name, buses, feedback delays, MIDI outputs) are joined by
//! [`Connection`]s.
//!
//! Every change is an [`Edit`] that, when applied, returns the edit reversing it exactly. A
//! [`Session`] keeps the undo and redo histories, one step per gesture, and the named versions;
//! restoring a version is itself an undoable step.
//!
//! The state also holds the project's one [`Tempo`] and meter (`docs/architecture/project.md`
//! "Musical time"), whose grid of bars and beats the click and the lanes follow.
//!
//! The state also holds automation [`CurveLane`]s (`docs/architecture/automation.md` "Curves in
//! the project"): curves drive parameters through numbered curve ports on nodes
//! ([`Endpoint::Curve`] to [`Endpoint::CurvePort`]).
//!
//! Range edits (`docs/architecture/project.md` "Range edits") cut, copy or delete a [`Range`] of
//! frames across tracks, splitting clips at its edges, and paste the [`Excerpt`] a cut or copy
//! returns.
//!
//! # Modules
//!
//! - `types`: [`TrackId`], [`ClipId`], [`CurveId`], [`AudioFile`], [`Source`], [`TrackKind`].
//! - `midi`: [`Sequence`], [`Note`], [`Control`].
//! - `notation`: a MIDI track's [`Key`] and pitch names ([`Notation`]), and pitch naming.
//! - `state`: [`State`], [`Track`], [`Clip`], [`CurveLane`].
//! - `routing`: [`Node`], [`NodeKind`], [`Connection`], [`Endpoint`] and their ids.
//! - `edit`: [`Edit`].
//! - `range`: [`Range`], [`Excerpt`], [`Lane`].
//! - `tempo`: [`Tempo`], [`Beat`], [`Grid`] and the grid math.
//! - `zones`: [`SampleZone`] and [`ZoneMode`], a sampler's key map.
//! - `session`: [`Session`].
//! - `error`: [`Error`].

#![forbid(unsafe_code)]

mod edit;
mod error;
mod midi;
pub mod notation;
mod range;
mod routing;
mod session;
mod state;
pub mod tempo;
mod types;
mod zones;

pub use edit::Edit;
pub use error::Error;
pub use midi::{Control, Note, Sequence};
pub use notation::{Accidental, Key, Letter, Mode, Notation};
pub use range::{Excerpt, Lane, Range};
pub use routing::{
    Connection, ConnectionId, Endpoint, InstrumentCurve, JoinSpec, MAX_BOARD_COORDINATE,
    MAX_PORT_BYTES, MAX_WIRE_POINTS, Node, NodeId, NodeKind, Position, Side, WireHandle, WirePoint,
    WireShape, check_curves,
};
pub use session::{Destination, Session};
pub use state::{Clip, CurveLane, State, Track};
pub use tempo::{Beat, Grid, Tempo};
pub use types::{AudioFile, ClipId, CurveId, Source, TrackId, TrackKind};
pub use zones::{
    MAX_CHOKE_GROUP, MAX_KEY, MAX_ZONE_SECONDS, MAX_ZONE_TUNE, MAX_ZONES, SAMPLER_KIND, SampleZone,
    ZoneMode, check_zones,
};
