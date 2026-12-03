//! [`System`]: what Windows does for MIDI, behind a trait so that everything else here is tested
//! without a device.

use std::sync::Arc;

use platform_interfaces::{Message, MidiDirection};

/// Something about the endpoints that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// An endpoint was found, or is not as it was.
    Present {
        /// Which way it goes.
        direction: MidiDirection,
        /// Its Windows device id.
        id: String,
        /// Its name.
        name: String,
        /// Whether it can be used.
        online: bool,
    },
    /// An endpoint went away.
    Gone(MidiDirection, String),
    /// Every endpoint that was there has been found.
    Listed(MidiDirection),
    /// Windows stopped following the endpoints, without being asked to.
    Stopped(MidiDirection),
}

/// Takes the changes, on a thread of Windows'. It does not block.
pub(super) type OnChange = Arc<dyn Fn(Change) + Send + Sync>;

/// Takes what an input receives, on a thread of Windows': the host time, then the bytes of a message
/// or the next of them, or `None` for one that could not be read.
pub(super) type OnBytes = Box<dyn Fn(u64, Option<&[u8]>) + Send + Sync>;

/// Why a port could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum OpenError {
    /// Windows would not give it, as when another program has it. It does not say which reason it is.
    InUse,
    /// Anything else, in Windows' words.
    Failed(String),
}

/// An open output port.
pub(super) trait OutPort: Send + Sync {
    /// Sends `message` now.
    ///
    /// # Errors
    ///
    /// Windows' words for why it could not.
    fn send(&self, message: &Message) -> Result<(), String>;

    /// Closes it, whoever else still has it; their sends then fail. May wait.
    fn close(&self);
}

/// Windows' MIDI. Its methods may wait, so they are called on a thread of their own. Dropping it
/// ends the following.
pub(super) trait System: Send + 'static {
    /// Starts telling `on_change` of the endpoints of `direction`, beginning with those there now.
    /// An earlier following of the same direction ends.
    ///
    /// # Errors
    ///
    /// Windows' words for why it could not.
    fn follow(&mut self, direction: MidiDirection, on_change: OnChange) -> Result<(), String>;

    /// Opens the input `id`. Dropping what is returned closes it.
    ///
    /// # Errors
    ///
    /// See [`OpenError`].
    fn open_input(&mut self, id: &str, on_bytes: OnBytes) -> Result<Box<dyn Send>, OpenError>;

    /// Opens the output `id`.
    ///
    /// # Errors
    ///
    /// See [`OpenError`].
    fn open_output(&mut self, id: &str) -> Result<Arc<dyn OutPort>, OpenError>;
}
