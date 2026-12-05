//! The crate's only `unsafe` code: safe wrappers over the Windows APIs ADR-0191 lists. Everything
//! outside this module denies `unsafe_code`.
//!
//! - `failure`: [`Failure`], the error of a Windows call.
//! - `alarm`: [`Alarm`], a wait until a time or until woken, for timed MIDI (ADR-0211).
//! - `console`: the console of the process that started this one (ADR-0215).
//! - `library`: a library of Windows' own, loaded when first used.
//! - `counter`: the performance counter, the clock of audio and MIDI.
//! - `device_properties`: which hardware an audio endpoint is part of (ADR-0206).
//! - `thread_priority`: [`ProAudio`], an audio thread's priority (ADR-0203).
//! - `media_foundation`: Media Foundation, loaded when first used, set to use only approved
//!   components, and the attributes, buffers and samples that reading and writing share (ADR-0198).
//! - `file_stream`: an open file as the COM stream Media Foundation reads and writes.
//! - `source_reader`: [`SourceReader`], which decodes one compressed stream.
//! - `sink_writer`: [`SinkWriter`], which encodes one.

#![allow(unsafe_code)]

mod alarm;
mod console;
mod counter;
mod device_properties;
mod failure;
mod file_stream;
mod library;
mod media_foundation;
mod sink_writer;
mod source_reader;
mod thread_priority;

pub(crate) use alarm::Alarm;
pub(crate) use console::{attach_parent_console, has_error_stream, leave_console};
pub(crate) use counter::performance_counter;
pub(crate) use device_properties::container_id;
pub(crate) use failure::Failure;
pub(crate) use file_stream::FileStream;
pub(crate) use media_foundation::available;
pub(crate) use sink_writer::{SinkWriter, Target};
pub(crate) use source_reader::{PcmFormat, SourceReader};
pub(crate) use thread_priority::ProAudio;
