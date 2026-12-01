//! The built-in instrument nodes: nodes that turn events on an event input into audio
//! (`docs/architecture/signal-graph.md` "Instruments", ADR-0147). Each implements
//! [`signal_graph::Node`] with event input 0 and stereo audio output 0.
//!
//! # Modules
//!
//! - `registry`: [`instrument`], [`display_name`], [`parameter_infos`], [`note_curve`],
//!   [`curve_specs`], [`check_curves`], [`bake_curves`] and [`INSTRUMENTS`], the built-in
//!   instruments by kind id.
//! - `curves`: [`InstrumentCurve`] and [`CurveSpec`], the envelopes and keyboard curves an
//!   instrument draws, and [`BakedCurves`], those baked as a node's data (ADR-0182).
//! - `fm`: [`Fm`], the polyphonic six-operator FM synthesizer
//!   (`docs/architecture/instruments.md` "FM Synth").
//! - `note_curve`: [`NoteCurve`], one note an instrument's parameters play, for its display
//!   (ADR-0172).
//! - `sampler`: [`Sampler`], which plays the project's own audio files by key-range [`Zone`]s
//!   (`docs/architecture/instruments.md` "Sampler").
//! - `silence`: [`Silence`], the stand-in for an instrument kind this build does not know.
//! - `synth`: [`Synth`], the polyphonic subtractive synthesizer
//!   (`docs/architecture/instruments.md` "Subtractive Synth").
//! - `voices`: the voice pool the instruments share, and the sampler's amplitude-envelope
//!   parameters.
//! - `error`: [`Error`].

#![forbid(unsafe_code)]

mod curves;
mod error;
mod fm;
mod note_curve;
mod registry;
mod sampler;
mod silence;
mod synth;
mod voices;

pub use curves::{BakedCurves, CurveRole, CurveSpec, InstrumentCurve, MAX_CURVES};
pub use error::Error;
pub use fm::Fm;
pub use note_curve::{NOTE, NOTE_MAX_RATE, NOTE_MAX_SPAN, Note, NoteCurve};
pub use registry::{
    CurveCheckError, INSTRUMENTS, InstrumentKind, NoteCurveFn, bake_curves, check_curves,
    curve_specs, display_name, instrument, note_curve, parameter_infos, sampler,
};
pub use sampler::{Playback, SAMPLER_VOICES, Sampler, Zone};
pub use silence::Silence;
pub use synth::{MAX_VOICES, Synth};
