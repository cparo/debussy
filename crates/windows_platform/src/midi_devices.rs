//! [`WindowsMidi`]: the MIDI devices, not available until #243 adds them
//! (`docs/architecture/platform.md` "MIDI devices").

use std::convert::Infallible;

use platform_interfaces::{
    Error, MidiDevices, MidiEndpointId, MidiEndpointInfo, MidiInput, MidiInputCallback, MidiOutput,
};

/// The Windows MIDI devices. [`WindowsMidi::new`] always fails, so there is never one of these.
#[derive(Debug)]
pub struct WindowsMidi {
    never: Infallible,
}

impl WindowsMidi {
    /// Connects to the system's MIDI devices.
    ///
    /// # Errors
    ///
    /// [`Error::Platform`], always.
    pub fn new() -> Result<Self, Error> {
        Err(Error::Platform(
            "MIDI devices are not available on Windows yet".to_owned(),
        ))
    }
}

impl MidiDevices for WindowsMidi {
    fn endpoints(&self) -> Result<Vec<MidiEndpointInfo>, Error> {
        match self.never {}
    }

    fn on_change(&self, _listener: Box<dyn Fn() + Send + Sync>) {
        match self.never {}
    }

    fn open_input(
        &self,
        _id: &MidiEndpointId,
        _callback: Box<dyn MidiInputCallback>,
    ) -> Result<Box<dyn MidiInput>, Error> {
        match self.never {}
    }

    fn open_output(&self, _id: &MidiEndpointId) -> Result<Box<dyn MidiOutput>, Error> {
        match self.never {}
    }

    fn host_nanos(&self) -> u64 {
        crate::clock::host_nanos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_says_midi_is_not_available() {
        let result = WindowsMidi::new();
        assert!(matches!(result, Err(Error::Platform(m)) if m.contains("not available")));
    }
}
