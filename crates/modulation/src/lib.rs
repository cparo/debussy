//! Modulation sources for the real-time core, as plain DSP primitives a node can wrap
//! (`docs/architecture/modulation.md` "LFO", ADR-0118), and automation curves
//! (`docs/architecture/automation.md` "Curves"). Everything here is real-time safe once
//! made: it allocates nothing, takes no locks and does no I/O (`docs/architecture/engine.md`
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
//! - `error`: [`CurveError`], why points do not make a valid curve.
//! - `sync`: tempo-sync arithmetic shared by tempo-synced parameters: [`sync::whole_note`],
//!   [`sync::synced_frames`] and [`sync::period_frames`].

#![forbid(unsafe_code)]

mod curve;
mod envelope;
mod error;
mod lfo;
mod rate_level;
mod shape;
pub mod sync;

pub use curve::{Cursor, Curve, EMPTY_VALUE, Handle, Point};
pub use envelope::{Adsr, Stage as EnvelopeStage};
pub use error::CurveError;
pub use lfo::Lfo;
pub use rate_level::{RateLevel, Stage as RateLevelStage};
pub use shape::Shape;
