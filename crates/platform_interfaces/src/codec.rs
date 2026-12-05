//! Compressed-audio codecs (`docs/architecture/platform.md` "Compressed audio codecs").

use std::path::Path;

use crate::error::Error;

/// A compressed format the platform may handle (ADR-0024). MP3 is decode-only here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecFormat {
    /// MPEG-1/2 Layer III; decode only.
    Mp3,
    /// AAC in an MPEG-4 container.
    Aac,
    /// FLAC.
    Flac,
}

/// The integer depth of a FLAC file. Dither is applied before encoding, in `dsp` (ADR-0025).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlacDepth {
    /// 16-bit.
    Int16,
    /// 24-bit.
    Int24,
}

/// How to encode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeSettings {
    /// AAC at a bit rate in kilobits per second.
    Aac {
        /// Bit rate in kbit/s.
        bitrate_kbps: u32,
    },
    /// Lossless FLAC at a bit depth.
    Flac {
        /// Bit depth.
        depth: FlacDepth,
    },
}

impl EncodeSettings {
    /// The format these settings produce.
    pub fn format(&self) -> CodecFormat {
        match self {
            EncodeSettings::Aac { .. } => CodecFormat::Aac,
            EncodeSettings::Flac { .. } => CodecFormat::Flac,
        }
    }
}

/// What the platform's AAC encoder takes, for mono and stereo alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AacEncoding {
    /// The bit rates to offer, in kbit/s, lowest first; never empty.
    pub bitrates_kbps: &'static [u32],
    /// The one used unless another is asked for; one of `bitrates_kbps`.
    pub default_kbps: u32,
    /// The only sample rates it encodes, in hertz; `None` if it is to be given every rate, and
    /// refuses those it cannot encode.
    pub sample_rates: Option<&'static [u32]>,
    /// Whether it rounds samples to 16 bits, so that they must be dithered to that first.
    pub sixteen_bit: bool,
}

impl AacEncoding {
    /// The rate to encode audio at `rate` hertz at: `rate` itself if it can be, else the highest
    /// that divides it, else the highest.
    pub fn sample_rate_for(&self, rate: u32) -> u32 {
        let Some(rates) = self.sample_rates.filter(|r| !r.contains(&rate)) else {
            return rate;
        };
        let divisor = rates.iter().filter(|&&r| r > 0 && rate.is_multiple_of(r));
        divisor
            .max()
            .or(rates.iter().max())
            .copied()
            .unwrap_or(rate)
    }
}

/// What a decoded source holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceInfo {
    /// The format.
    pub format: CodecFormat,
    /// Frames per second.
    pub sample_rate: u32,
    /// Channels per frame.
    pub channels: u16,
    /// Total frames, if the file says.
    pub frames: Option<u64>,
}

/// A streaming decoder, used off the real-time thread (import).
pub trait Decoder: Send {
    /// What the source holds.
    fn info(&self) -> SourceInfo;
    /// Fills `interleaved` with whole frames and returns the number of frames; 0 at the end.
    ///
    /// # Errors
    ///
    /// [`Error::Undecodable`], [`Error::Io`] or [`Error::Platform`].
    fn read(&mut self, interleaved: &mut [f32]) -> Result<usize, Error>;
}

/// A streaming encoder, used off the real-time thread (export).
pub trait Encoder: Send {
    /// Appends whole interleaved frames.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] or [`Error::Platform`].
    fn write(&mut self, interleaved: &[f32]) -> Result<(), Error>;
    /// Flushes and closes the file.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] or [`Error::Platform`].
    fn finish(self: Box<Self>) -> Result<(), Error>;
}

/// The platform's codecs.
pub trait Codecs: Send + Sync {
    /// Whether this platform can decode `format`.
    fn can_decode(&self, format: CodecFormat) -> bool;
    /// Whether this platform can encode `format`. MP3 is never encoded here (ADR-0024); MP3
    /// export runs a host-installed `lame` instead (ADR-0129).
    fn can_encode(&self, format: CodecFormat) -> bool;
    /// What AAC can be encoded at; `None` if [`can_encode`](Codecs::can_encode) says it cannot.
    fn aac_encoding(&self) -> Option<AacEncoding>;
    /// Why this system has no codecs at all, in words for the user; `None` if it has them.
    fn unavailable(&self) -> Option<String> {
        None
    }
    /// Opens `path` for decoding, detecting its format.
    ///
    /// # Errors
    ///
    /// [`Error::Io`], [`Error::Undecodable`], or [`Error::UnsupportedFormat`].
    fn decode(&self, path: &Path) -> Result<Box<dyn Decoder>, Error>;
    /// Creates `path` and returns an encoder for `channels` channels at `sample_rate`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`], [`Error::UnsupportedFormat`], or [`Error::Platform`].
    fn encode(
        &self,
        path: &Path,
        settings: EncodeSettings,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Box<dyn Encoder>, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sample_rate_for_keeps_or_divides_the_rate() {
        let encoding = AacEncoding {
            bitrates_kbps: &[96, 192],
            default_kbps: 192,
            sample_rates: Some(&[44_100, 48_000]),
            sixteen_bit: true,
        };
        for (rate, encoded) in [
            (44_100, 44_100),
            (48_000, 48_000),
            (88_200, 44_100),
            (96_000, 48_000),
            (32_000, 48_000),
        ] {
            assert_eq!(encoding.sample_rate_for(rate), encoded);
        }
        let any = AacEncoding {
            sample_rates: None,
            ..encoding
        };
        assert_eq!(any.sample_rate_for(96_000), 96_000);
    }
}
