//! `platform_interfaces` for Windows (`docs/architecture/platform.md`), the sibling of
//! `macos_platform` (ADR-0189): where the app keeps its files ([`folders`]), the compressed
//! codecs, the audio devices, and the MIDI devices. Nothing outside this crate sees a type of the
//! `windows` crate or `cpal`.
//!
//! `unsafe` code is allowed only in a `sys` module, and only for the APIs ADR-0191 lists. Now
//! that is Media Foundation, device properties, thread priority, the performance counter,
//! waitable timers and the console; the Windows Runtime classes used here are safe to call.
//!
//! # Modules
//!
//! - `clock`: the host clock, which audio and MIDI share.
//! - `codecs`: [`WindowsCodecs`], MP3, AAC and FLAC through Media Foundation.
//! - [`console`]: the console Debussy was started from.
//! - `devices`: [`WindowsDevices`], the audio devices through `cpal` and WASAPI.
//! - [`documents`]: projects the system asks the app to open, of which Windows sends none.
//! - [`folders`]: the home and projects folders, the settings file's path and a volume's free space.
//! - `midi_devices`: [`WindowsMidi`], the MIDI devices through the Windows Runtime.
//! - `sys`: the crate's only `unsafe` code.

#![cfg(target_os = "windows")]
#![deny(unsafe_code)]

mod clock;
mod codecs;
pub mod console;
mod devices;
pub mod documents;
pub mod folders;
mod midi_devices;
mod sys;

pub use codecs::WindowsCodecs;
pub use devices::WindowsDevices;
pub use midi_devices::WindowsMidi;

// The unit tests run under the real-time guard's allocator, which the audio threads' tests need
// (ADR-0226). It only counts while a test has marked its thread real-time.
#[cfg(test)]
#[global_allocator]
static ALLOCATOR: realtime_guard::GuardAllocator = realtime_guard::GuardAllocator;
