//! [`WindowsDevices`]: the audio devices, not available until #239 adds them
//! (`docs/architecture/platform.md` "Audio device I/O").

use platform_interfaces::{
    AudioCallback, AudioDevices, AudioStream, DeviceInfo, Error, StreamConfig,
};

/// The Windows audio devices. None can be listed or opened yet.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsDevices;

impl WindowsDevices {
    /// The system's audio devices.
    pub fn new() -> Self {
        WindowsDevices
    }
}

fn unavailable() -> Error {
    Error::Platform("audio devices are not available on Windows yet".to_owned())
}

impl AudioDevices for WindowsDevices {
    fn devices(&self) -> Result<Vec<DeviceInfo>, Error> {
        Err(unavailable())
    }

    fn open(
        &self,
        _config: &StreamConfig,
        _callback: Box<dyn AudioCallback>,
    ) -> Result<Box<dyn AudioStream>, Error> {
        Err(unavailable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_devices_says_they_are_not_available() {
        let result = WindowsDevices::new().devices();
        assert!(matches!(result, Err(Error::Platform(m)) if m.contains("not available")));
    }
}
