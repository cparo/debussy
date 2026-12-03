//! `platform_interfaces` for Windows (`docs/architecture/platform.md`), the sibling of
//! `macos_platform` (ADR-0189): where the app keeps its files ([`folders`]), the compressed
//! codecs, the audio devices, and the MIDI devices, which say they are not available until they are
//! built (#243). Nothing outside this crate sees a type of the `windows` crate or `cpal`.
//!
//! `unsafe` code is allowed only in a `sys` module, and only for the APIs ADR-0191 lists. Now
//! that is Media Foundation, device properties, thread priority and the performance counter; the
//! Windows Runtime classes used here are safe to call.
//!
//! # Modules
//!
//! - `clock`: the host clock, which audio and MIDI share.
//! - `codecs`: [`WindowsCodecs`], MP3, AAC and FLAC through Media Foundation.
//! - `devices`: [`WindowsDevices`], the audio devices through `cpal` and WASAPI.
//! - [`documents`]: projects the system asks the app to open, of which Windows sends none.
//! - [`folders`]: the projects folder, the settings file's path and a volume's free space.
//! - `midi_devices`: [`WindowsMidi`], which cannot be made yet.
//! - `sys`: the crate's only `unsafe` code.

#![cfg(target_os = "windows")]
#![deny(unsafe_code)]

mod clock;
mod codecs;
mod devices;
pub mod documents;
pub mod folders;
mod midi_devices;
mod sys;

pub use codecs::WindowsCodecs;
pub use devices::WindowsDevices;
pub use midi_devices::WindowsMidi;
