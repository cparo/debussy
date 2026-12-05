//! [`WindowsCodecs`]: the compressed codecs, not available until #241 adds them
//! (`docs/architecture/platform.md` "Compressed audio codecs").

use std::fs::File;
use std::path::Path;

use platform_interfaces::{CodecFormat, Codecs, Decoder, EncodeSettings, Encoder, Error};

/// The Windows codecs. They can decode and encode nothing yet.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsCodecs;

impl WindowsCodecs {
    /// The system's codecs.
    pub fn new() -> Self {
        WindowsCodecs
    }
}

impl Codecs for WindowsCodecs {
    fn can_decode(&self, _format: CodecFormat) -> bool {
        false
    }

    fn can_encode(&self, _format: CodecFormat) -> bool {
        false
    }

    fn decode(&self, path: &Path) -> Result<Box<dyn Decoder>, Error> {
        // A file that is missing or unreadable is reported as that.
        File::open(path)?;
        Err(Error::Undecodable(
            "only WAV files can be read on Windows so far".to_owned(),
        ))
    }

    fn encode(
        &self,
        _path: &Path,
        settings: EncodeSettings,
        _sample_rate: u32,
        _channels: u16,
    ) -> Result<Box<dyn Encoder>, Error> {
        Err(Error::UnsupportedFormat(settings.format()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_reports_a_missing_file_as_io() {
        let missing = std::env::temp_dir().join("debussy-no-such-file.mp3");
        let result = WindowsCodecs::new().decode(&missing);
        assert!(matches!(result, Err(Error::Io(_))));
    }

    #[test]
    fn test_decode_refuses_a_file_that_is_there() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("debussy-codec-{}.mp3", std::process::id()));
        std::fs::write(&path, b"ID3")?;
        let result = WindowsCodecs::new().decode(&path);
        std::fs::remove_file(&path)?;
        assert!(matches!(result, Err(Error::Undecodable(_))));
        Ok(())
    }

    #[test]
    fn test_encode_is_unsupported_and_writes_nothing() {
        let path = std::env::temp_dir().join(format!("debussy-codec-{}.m4a", std::process::id()));
        let settings = EncodeSettings::Aac { bitrate_kbps: 192 };
        let result = WindowsCodecs::new().encode(&path, settings, 48_000, 2);
        assert!(matches!(
            result,
            Err(Error::UnsupportedFormat(CodecFormat::Aac))
        ));
        assert!(!path.exists());
    }
}
