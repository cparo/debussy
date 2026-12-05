//! The crate's only `unsafe` code: safe wrappers over the Windows APIs ADR-0191 lists. Everything
//! outside this module denies `unsafe_code`.
//!
//! - `media_foundation`: Media Foundation, loaded when first used, set to use only approved
//!   components, and the attributes, buffers and samples that reading and writing share (ADR-0198).
//! - `file_stream`: an open file as the COM stream Media Foundation reads and writes.
//! - `source_reader`: [`SourceReader`], which decodes one compressed stream.
//! - `sink_writer`: [`SinkWriter`], which encodes one.

#![allow(unsafe_code)]

mod file_stream;
mod media_foundation;
mod sink_writer;
mod source_reader;

pub(crate) use file_stream::FileStream;
pub(crate) use media_foundation::{Failure, available};
pub(crate) use sink_writer::{SinkWriter, Target};
pub(crate) use source_reader::{PcmFormat, SourceReader};
