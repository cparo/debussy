//! The platform crate of the system being built for, under names common to all of them. No other
//! file of this crate names a platform crate (`docs/architecture/crates.md` "Dependency rules",
//! ADR-0189).

#[cfg(target_os = "macos")]
pub use macos_platform::{
    MacCodecs as SystemCodecs, MacDevices as SystemDevices, MacMidi as SystemMidi, console,
    documents, folders,
};
#[cfg(target_os = "windows")]
pub use windows_platform::{
    WindowsCodecs as SystemCodecs, WindowsDevices as SystemDevices, WindowsMidi as SystemMidi,
    console, documents, folders,
};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
compile_error!("Debussy runs on macOS and Windows only (docs/architecture/platform.md)");
