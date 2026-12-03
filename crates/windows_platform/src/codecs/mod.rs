//! [`WindowsCodecs`]: MP3 decoding and AAC and FLAC encoding and decoding through Media Foundation
//! (`docs/architecture/platform.md` "Compressed audio codecs", ADR-0024, ADR-0198).
//!
//! An imported file is untrusted. It is opened once, kept from being changed, and identified from
//! its own bytes ([`signature`]) before Media Foundation reads it through that open file. This
//! module refuses any file whose format is not MP3, AAC or FLAC, or that has more than
//! [`MAX_CHANNELS`] channels, a sample rate outside [`MIN_SAMPLE_RATE`]..=[`MAX_SAMPLE_RATE`], or
//! more than [`MAX_SECONDS`] of audio, and stops a decode that runs past that length. Every result
//! is checked; nothing panics on bad input.
//!
//! - `signature`: what a file is, from its own bytes.
//! - `mp4`: an MPEG-4 file's tracks, and the encoder delay it declares.

mod mp4;
mod signature;

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use platform_interfaces::{
    AacEncoding, CodecFormat, Codecs, Decoder, EncodeSettings, Encoder, Error, FlacDepth,
    SourceInfo,
};

use crate::sys::{self, Failure, FileStream, PcmFormat, SinkWriter, SourceReader, Target};

use signature::{Signature, Timing};

/// The most channels a decoded file may have; stored audio is mono or stereo (ADR-0029).
pub const MAX_CHANNELS: u16 = 2;
/// The lowest sample rate accepted, in hertz.
pub const MIN_SAMPLE_RATE: u32 = 8_000;
/// The highest sample rate accepted, in hertz.
pub const MAX_SAMPLE_RATE: u32 = 384_000;
/// The longest file accepted, in seconds: 24 hours.
pub const MAX_SECONDS: u64 = 24 * 60 * 60;

/// What to tell the user of a Windows without Media Foundation.
const MISSING: &str = "Windows' media features are not available, so only WAV files can be read \
or written. Windows N editions need the Media Feature Pack, under Optional features in Settings.";

/// Others may read the file or delete its name, but not write to it: what is decoded is what was
/// checked (`FILE_SHARE_READ | FILE_SHARE_DELETE`).
const SHARE_READ_ONLY: u32 = 0x1 | 0x4;

/// What Windows' AAC encoder is documented to take, in every supported version.
const AAC: AacEncoding = AacEncoding {
    bitrates_kbps: &[96, 128, 160, 192],
    default_kbps: 192,
    sample_rates: Some(&[44_100, 48_000]),
    sixteen_bit: true,
};

/// Frames of silence encoded before AAC audio, and dropped again when it is decoded. Each block of
/// 1024 frames decodes correctly only after the one before it, so without them the first is lost.
/// This is the delay of Apple's encoder, which players assume of a file that names none.
const AAC_DELAY: u64 = 2112;
/// The frames in one AAC packet.
const AAC_PACKET: u64 = 1024;

/// The Windows codecs.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsCodecs;

impl WindowsCodecs {
    /// The system's codecs.
    pub fn new() -> Self {
        WindowsCodecs
    }
}

/// Why there are no codecs, if there are none.
fn missing() -> Option<String> {
    sys::available().err().map(|e| format!("{MISSING} ({e})"))
}

/// Checks that Windows has its codecs.
fn check_available() -> Result<(), Error> {
    missing().map_or(Ok(()), |why| Err(Error::Platform(why)))
}

/// The refusal of a file longer than [`MAX_SECONDS`].
fn too_long() -> Error {
    Error::Undecodable(format!("longer than {MAX_SECONDS} seconds"))
}

/// Checks what an untrusted file reports, returning its channels.
fn check_source(format: &PcmFormat) -> Result<u16, Error> {
    let rate = format.sample_rate;
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate) {
        return Err(Error::Undecodable(format!("sample rate {rate} Hz")));
    }
    u16::try_from(format.channels)
        .ok()
        .filter(|c| (1..=MAX_CHANNELS).contains(c))
        .ok_or_else(|| {
            Error::Undecodable(format!(
                "{} channels; at most {MAX_CHANNELS} are supported",
                format.channels
            ))
        })
}

/// Converts whole little-endian samples to floating point.
fn to_floats<'a>(bytes: &'a [u8], format: &PcmFormat) -> impl Iterator<Item = f32> + 'a {
    let (float, width) = (format.float, (format.bits / 8).max(1) as usize);
    bytes.chunks_exact(width).map(move |sample| {
        // The sample at the top of 32 bits, whatever its width.
        let mut top = [0; 4];
        for (to, from) in top.iter_mut().rev().zip(sample.iter().rev()) {
            *to = *from;
        }
        if float {
            f32::from_le_bytes(top)
        } else {
            i32::from_le_bytes(top) as f32 / 2_147_483_648.0
        }
    })
}

/// Appends `samples` to `bytes` as little-endian integers of `bits` bits, rounded and clipped.
fn to_integers(samples: &[f32], bits: u32, bytes: &mut Vec<u8>) {
    let scale = 2.0f64.powi(bits as i32 - 1);
    let width = (bits / 8) as usize;
    for &sample in samples {
        let value = (f64::from(sample) * scale)
            .round()
            .clamp(-scale, scale - 1.0) as i32;
        bytes.extend(value.to_le_bytes().into_iter().take(width));
    }
}

/// A decoder of one file, reading interleaved `f32` at the file's rate and channels.
struct WindowsDecoder {
    file: FileStream,
    reader: SourceReader,
    info: SourceInfo,
    /// The layout of `decoded`.
    format: PcmFormat,
    /// Decoded bytes, the first `used` of them already returned.
    decoded: Vec<u8>,
    used: usize,
    ended: bool,
    /// Frames still to drop from the start.
    skip: u64,
    /// Frames still to return, if what follows them is padding.
    left: Option<u64>,
    /// Frames decoded so far, and the most allowed.
    total: u64,
    limit: u64,
}

impl WindowsDecoder {
    fn open(file: FileStream, signature: Signature) -> Result<Self, Error> {
        let failed = |e: Failure| undecodable(&file, &e);
        let mut reader =
            SourceReader::open(&file, signature.format, signature.mime).map_err(failed)?;
        // Some streams say what they hold only once decoded.
        let mut decoded = Vec::new();
        let mut ended = false;
        while decoded.is_empty() && !ended {
            ended = !reader.read(&mut decoded).map_err(failed)?;
        }
        let format = reader.format();
        let channels = check_source(&format)?;
        let sample_rate = format.sample_rate;
        let limit = u64::from(sample_rate) * MAX_SECONDS;
        let Timing {
            rate,
            skip,
            frames,
            cut,
        } = signature.timing;
        // A stream can decode to a multiple of the rate its container counts in.
        let scaled = |n: u64| {
            let n = u128::from(n) * u128::from(sample_rate) / u128::from(rate.max(1));
            u64::try_from(n).unwrap_or(u64::MAX)
        };
        let frames = frames.map(scaled);
        if frames.is_some_and(|n| n > limit) {
            return Err(too_long());
        }
        Ok(WindowsDecoder {
            file,
            reader,
            info: SourceInfo {
                format: signature.format,
                sample_rate,
                channels,
                frames,
            },
            format,
            decoded,
            used: 0,
            ended,
            skip: if rate == 0 { 0 } else { scaled(skip) },
            left: frames.filter(|_| cut),
            total: 0,
            limit,
        })
    }

    /// Bytes per frame of `decoded`.
    fn frame(&self) -> usize {
        (self.format.channels * self.format.bits / 8).max(1) as usize
    }

    /// Frames decoded but not yet returned.
    fn ready(&self) -> usize {
        self.decoded.len().saturating_sub(self.used) / self.frame()
    }

    /// Decodes the next samples in place of `decoded`.
    fn refill(&mut self) -> Result<(), Error> {
        self.decoded.clear();
        self.used = 0;
        self.ended = !self
            .reader
            .read(&mut self.decoded)
            .map_err(|e| undecodable(&self.file, &e))?;
        self.format = self.reader.format();
        if check_source(&self.format)? != self.info.channels
            || self.format.sample_rate != self.info.sample_rate
        {
            return Err(Error::Undecodable(
                "its sample rate or channels change part way".to_owned(),
            ));
        }
        Ok(())
    }
}

/// The error for `failure` while decoding `file`: the file's own, if reading it failed.
fn undecodable(file: &FileStream, failure: &Failure) -> Error {
    file.take_error()
        .map_or_else(|| Error::Undecodable(failure.to_string()), Error::Io)
}

impl Decoder for WindowsDecoder {
    fn info(&self) -> SourceInfo {
        self.info
    }

    fn read(&mut self, interleaved: &mut [f32]) -> Result<usize, Error> {
        let channels = usize::from(self.info.channels);
        let wanted = (interleaved.len() / channels) as u64;
        let wanted = self.left.map_or(wanted, |left| left.min(wanted));
        if wanted == 0 {
            return Ok(0);
        }
        loop {
            let frame = self.frame();
            let ready = self.ready() as u64;
            let dropped = ready.min(self.skip);
            self.skip -= dropped;
            self.used += dropped as usize * frame;
            self.total += dropped;
            let n = (ready - dropped).min(wanted) as usize;
            if self.total > self.limit {
                return Err(too_long());
            }
            if n > 0 {
                let bytes = self
                    .decoded
                    .get(self.used..self.used + n * frame)
                    .unwrap_or_default();
                for (to, from) in interleaved.iter_mut().zip(to_floats(bytes, &self.format)) {
                    *to = from;
                }
                self.used += n * frame;
                self.total += n as u64;
                if let Some(left) = &mut self.left {
                    *left -= n as u64;
                }
                return Ok(n);
            }
            if self.ended {
                return Ok(0);
            }
            self.refill()?;
        }
    }
}

/// An encoder writing interleaved `f32` frames into a file as integers.
struct WindowsEncoder {
    file: FileStream,
    writer: SinkWriter,
    settings: EncodeSettings,
    channels: usize,
    bits: u32,
    bytes: Vec<u8>,
    frames: u64,
}

/// The error for `failure` while encoding to `file`: the file's own, if writing it failed.
fn unencodable(file: &FileStream, failure: &Failure) -> Error {
    file.take_error()
        .map_or_else(|| Error::Platform(failure.to_string()), Error::Io)
}

impl Encoder for WindowsEncoder {
    fn write(&mut self, interleaved: &[f32]) -> Result<(), Error> {
        let whole = interleaved.len() / self.channels * self.channels;
        for chunk in interleaved[..whole].chunks(self.channels * 16_384) {
            self.bytes.clear();
            to_integers(chunk, self.bits, &mut self.bytes);
            self.writer
                .write(&self.bytes)
                .map_err(|e| unencodable(&self.file, &e))?;
            self.frames += (chunk.len() / self.channels) as u64;
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), Error> {
        if self.frames == 0 {
            return Err(Error::Platform("there is no audio to encode".to_owned()));
        }
        self.writer
            .finish()
            .map_err(|e| unencodable(&self.file, &e))?;
        match self.settings {
            EncodeSettings::Aac { .. } => {
                let used = AAC_DELAY + self.frames;
                let padding = used.next_multiple_of(AAC_PACKET) - used;
                self.file
                    .with_file(|f| mp4::write_gapless(f, AAC_DELAY, padding, self.frames))
            }
            EncodeSettings::Flac { .. } => Ok(()),
        }
    }
}

impl Codecs for WindowsCodecs {
    fn can_decode(&self, _format: CodecFormat) -> bool {
        sys::available().is_ok()
    }

    fn can_encode(&self, format: CodecFormat) -> bool {
        format != CodecFormat::Mp3 && sys::available().is_ok()
    }

    fn aac_encoding(&self) -> Option<AacEncoding> {
        sys::available().is_ok().then_some(AAC)
    }

    fn unavailable(&self) -> Option<String> {
        missing()
    }

    fn decode(&self, path: &Path) -> Result<Box<dyn Decoder>, Error> {
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_ONLY)
            .open(path)?;
        let signature = signature::identify(&mut file)?;
        check_available()?;
        let decoder = WindowsDecoder::open(FileStream::reading(file), signature)?;
        Ok(Box::new(decoder))
    }

    fn encode(
        &self,
        path: &Path,
        settings: EncodeSettings,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Box<dyn Encoder>, Error> {
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(Error::Platform(format!(
                "cannot encode {channels} channels"
            )));
        }
        check_available()?;
        let (target, bits) = match settings {
            EncodeSettings::Aac { bitrate_kbps } => {
                if !AAC.bitrates_kbps.contains(&bitrate_kbps)
                    || AAC.sample_rate_for(sample_rate) != sample_rate
                {
                    return Err(Error::Platform(format!(
                        "cannot encode AAC at {bitrate_kbps} kbit/s and {sample_rate} Hz"
                    )));
                }
                let bytes_per_second = bitrate_kbps * 1000 / 8;
                (Target::Aac { bytes_per_second }, 16)
            }
            EncodeSettings::Flac { depth } => (
                Target::Flac,
                match depth {
                    FlacDepth::Int16 => 16,
                    FlacDepth::Int24 => 24,
                },
            ),
        };
        let file: File = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        let file = FileStream::writing(file);
        let failed = |e: Failure| unencodable(&file, &e);
        let mut writer =
            SinkWriter::create(&file, target, sample_rate, channels, bits).map_err(failed)?;
        if let Target::Aac { .. } = target {
            let samples = AAC_DELAY as usize * usize::from(channels);
            writer.write(&vec![0; samples * 2]).map_err(failed)?;
        }
        Ok(Box::new(WindowsEncoder {
            file,
            writer,
            settings,
            channels: channels.into(),
            bits,
            bytes: Vec::new(),
            frames: 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(sample_rate: u32, channels: u32) -> PcmFormat {
        PcmFormat {
            sample_rate,
            channels,
            bits: 32,
            float: true,
        }
    }

    #[test]
    fn test_check_source_limits_rate_and_channels() {
        assert_eq!(check_source(&pcm(48_000, 2)).ok(), Some(2));
        for (rate, channels) in [(7_999, 1), (384_001, 1), (48_000, 0), (48_000, 6)] {
            assert!(matches!(
                check_source(&pcm(rate, channels)),
                Err(Error::Undecodable(_))
            ));
        }
    }

    #[test]
    fn test_integers_convert_both_ways() {
        let samples = [0.0, 0.5, -1.0, 1.0, -0.25, 2.0, f32::NAN];
        for (bits, top) in [(16, 32_767.0 / 32_768.0), (24, 8_388_607.0 / 8_388_608.0)] {
            let mut bytes = Vec::new();
            to_integers(&samples, bits, &mut bytes);
            assert_eq!(bytes.len(), samples.len() * bits as usize / 8);
            let format = PcmFormat {
                bits,
                float: false,
                ..pcm(48_000, 1)
            };
            let back: Vec<f32> = to_floats(&bytes, &format).collect();
            assert_eq!(back, [0.0, 0.5, -1.0, top, -0.25, top, 0.0]);
        }
    }

    #[test]
    fn test_floats_are_kept() {
        let samples = [0.1f32, -3.0];
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let back: Vec<f32> = to_floats(&bytes, &pcm(48_000, 1)).collect();
        assert_eq!(back, samples);
    }
}
