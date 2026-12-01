//! Modulation sources for the real-time core, as plain DSP primitives a node can wrap
//! (`docs/architecture/modulation.md` "LFO", ADR-0118), and automation curves
//! (`docs/architecture/automation.md` "Curves"). Everything here is real-time safe once
//! made, curves once baked: it allocates nothing, takes no locks and does no I/O (`docs/architecture/engine.md`
//! "Real-time thread").
//!
//! # Modules
//!
//! - `shape`: [`Shape`], the LFO waveforms, each a value from −1 to 1 at a phase.
//! - `lfo`: [`Lfo`], a phase-accumulator low-frequency oscillator with offset reads for stereo
//!   spread and voices.
//! - `envelope`: [`Adsr`], an attack, decay, sustain and release envelope of exponential
//!   segments, retriggered from its current level, and its [`EnvelopeStage`].
//! - `rate_level`: [`RateLevel`], a four-segment envelope of times and levels whose segments
//!   are straight lines that take their set times, and its [`RateLevelStage`].
//! - `curve`: [`Curve`], an automation curve of cubic Bézier segments that is a function of
//!   time, read through a [`Cursor`].
//! - `bezier`: cubic Bézier segments kept functions of x, shared by both kinds of curve.
//! - `instrument_curve`: [`EnvelopeCurve`], an envelope drawn as Bézier segments over time with
//!   an optional sustain anchor, and [`KeyCurve`], a curve over note number
//!   (`docs/architecture/modulation.md` "Instrument curves").
//! - `baked`: [`BakedEnvelope`] and [`KeyTable`], those curves flattened off the audio thread
//!   into tables the audio thread only interpolates.
//! - `curve_player`: [`CurvePlayer`], which plays a baked envelope for one voice with sustain
//!   and glide, and its [`CurveStage`].
//! - `error`: [`CurveError`] and [`InstrumentCurveError`], why points do not make a valid
//!   curve.
//! - `sync`: tempo-sync arithmetic shared by tempo-synced parameters: [`sync::whole_note`],
//!   [`sync::synced_frames`] and [`sync::period_frames`].

#![forbid(unsafe_code)]

mod baked;
mod bezier;
mod curve;
mod curve_player;
mod envelope;
mod error;
mod instrument_curve;
mod lfo;
mod rate_level;
mod shape;
pub mod sync;

pub use baked::{
    BAKE_TOLERANCE, BakedEnvelope, KEY_NOTES, KeyTable, MAX_BAKED_POINTS, MIN_GLIDE_SECONDS,
};
pub use curve::{Cursor, Curve, EMPTY_VALUE, Handle, Point};
pub use curve_player::{CurvePlayer, Stage as CurveStage};
pub use envelope::{Adsr, Stage as EnvelopeStage};
pub use error::{CurveError, InstrumentCurveError};
pub use instrument_curve::{
    Anchor, AnchorHandle, EnvelopeCurve, KeyCurve, MAX_ANCHORS, MAX_ENVELOPE_SECONDS, MAX_NOTE,
    ValueRange, check_anchors,
};
pub use lfo::Lfo;
pub use rate_level::{RateLevel, Stage as RateLevelStage};
pub use shape::Shape;
