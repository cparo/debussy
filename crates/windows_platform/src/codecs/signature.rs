//! What an untrusted file is, from its own bytes, before Media Foundation sees any of it
//! (`docs/architecture/platform.md` "Compressed audio codecs", ADR-0198). Its name is not used.
//!
//! Only a FLAC file, an MP3 or ADTS stream (after an ID3v2 tag if there is one), and an MPEG-4
//! file of one AAC track pass.

use std::io::{Read, Seek, SeekFrom};

use platform_interfaces::{CodecFormat, Error};

use super::mp4;

/// How far past an ID3v2 tag, or the start, a stream's first frame may be, in bytes.
const MAX_LEAD: usize = 4096;
/// Enough to hold the longest lead, and the longest MP3 or ADTS frame and the next one's header.
const WINDOW: u64 = MAX_LEAD as u64 + 8192 + 16;

/// What a file holds, as far as its own headers say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Signature {
    /// The codec.
    pub(super) format: CodecFormat,
    /// The container's MIME type.
    pub(super) mime: &'static str,
    /// What its headers say of its length, and of samples that are not part of the audio.
    pub(super) timing: Timing,
}

/// What a file's headers say of its length.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timing {
    /// The rate the two below count in, in hertz; 0 if they say nothing.
    pub(super) rate: u32,
    /// Decoded frames to drop from the start: the encoder's delay.
    pub(super) skip: u64,
    /// Frames of audio after those.
    pub(super) frames: Option<u64>,
    /// Whether any more than `frames` are the encoder's padding, to be dropped. If not, `frames`
    /// is only a container's rounded count.
    pub(super) cut: bool,
}

/// The refusal of a file that is none of the formats read.
fn unknown() -> Error {
    Error::Undecodable("not an MP3, AAC or FLAC file".to_owned())
}

/// Reads up to `most` bytes from `at`; fewer only at the end of the file.
pub(super) fn read_at(
    file: &mut (impl Read + Seek),
    at: u64,
    most: u64,
) -> Result<Vec<u8>, std::io::Error> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Identifies `file`.
///
/// # Errors
///
/// [`Error::Undecodable`] for anything but the formats above, and [`Error::Io`].
pub(super) fn identify(file: &mut (impl Read + Seek)) -> Result<Signature, Error> {
    let head = read_at(file, 0, 42)?;
    if head.starts_with(b"fLaC") {
        return flac(&head);
    }
    if head.get(4..8) == Some(b"ftyp") {
        return Ok(Signature {
            format: CodecFormat::Aac,
            mime: "audio/mp4",
            timing: mp4::read(file)?,
        });
    }
    let start = id3v2_length(&head);
    let window = read_at(file, start, WINDOW)?;
    let (format, mime) = (0..=MAX_LEAD)
        .find_map(|at| {
            let frames = window.get(at..)?;
            if runs_on(frames, mp3_frame) {
                Some((CodecFormat::Mp3, "audio/mpeg"))
            } else if runs_on(frames, adts_frame) {
                Some((CodecFormat::Aac, "audio/vnd.dlna.adts"))
            } else {
                None
            }
        })
        .ok_or_else(unknown)?;
    Ok(Signature {
        format,
        mime,
        timing: Timing::default(),
    })
}

/// The length of the ID3v2 tag `head` starts with; 0 without one.
fn id3v2_length(head: &[u8]) -> u64 {
    match head {
        [b'I', b'D', b'3', _, _, flags, a, b, c, d, ..] if (a | b | c | d) & 0x80 == 0 => {
            let size = [a, b, c, d]
                .iter()
                .fold(0, |size, &&byte| size << 7 | u64::from(byte));
            let footer = if flags & 0x10 == 0 { 0 } else { 10 };
            10 + size + footer
        }
        _ => 0,
    }
}

/// A FLAC file's signature, from its first 42 bytes, which must hold its stream information.
fn flac(head: &[u8]) -> Result<Signature, Error> {
    let broken = || Error::Undecodable("a FLAC file without stream information".to_owned());
    // The first block has to be the stream information, of 34 bytes.
    let info = match head {
        [_, _, _, _, kind, 0, 0, 34, info @ ..] if kind & 0x7F == 0 && info.len() == 34 => info,
        _ => return Err(broken()),
    };
    // 20 bits of rate, 3 of channels, 5 of depth and 36 of frames.
    let packed = info
        .get(10..18)
        .and_then(|b| <[u8; 8]>::try_from(b).ok())
        .map(u64::from_be_bytes)
        .ok_or_else(broken)?;
    let frames = packed & 0xF_FFFF_FFFF;
    Ok(Signature {
        format: CodecFormat::Flac,
        mime: "audio/flac",
        timing: Timing {
            rate: (packed >> 44) as u32,
            frames: (frames > 0).then_some(frames),
            ..Timing::default()
        },
    })
}

/// Whether `bytes` start with a frame `read` knows, followed by another of the same stream or the
/// end of the file. Two in a row are asked for as noise often holds one header.
fn runs_on(bytes: &[u8], read: impl Fn(&[u8]) -> Option<(usize, u32)>) -> bool {
    let Some((length, stream)) = read(bytes) else {
        return false;
    };
    match bytes.get(length..) {
        Some([]) => true,
        Some(next) => read(next).is_some_and(|(_, other)| other == stream),
        None => false,
    }
}

/// The length in bytes of the MPEG audio Layer III frame `bytes` start with, and the header bits
/// every frame of a stream shares.
fn mp3_frame(bytes: &[u8]) -> Option<(usize, u32)> {
    /// Bit rates in kbit/s, for MPEG-1 and for MPEG-2 and 2.5.
    const RATES: [[usize; 14]; 2] = [
        [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ],
        [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let header = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    let (version, layer) = (header >> 19 & 3, header >> 17 & 3);
    if header >> 21 != 0x7FF || version == 1 || layer != 1 {
        return None;
    }
    let mpeg1 = version == 3;
    let sample_rate = [44_100, 48_000, 32_000].get((header >> 10 & 3) as usize)?
        / match version {
            3 => 1,
            2 => 2,
            _ => 4,
        };
    // Index 0 is a "free" rate, which has no length, and 15 is not allowed.
    let index = ((header >> 12 & 15) as usize).checked_sub(1)?;
    let kbps = RATES[usize::from(!mpeg1)].get(index)?;
    let padding = (header >> 9 & 1) as usize;
    let length = if mpeg1 { 144 } else { 72 } * kbps * 1000 / sample_rate + padding;
    // Sync, version, layer and sample rate.
    Some((length, header & 0xFFFE_0C00))
}

/// The length in bytes of the ADTS frame `bytes` start with, and the header bits every frame of a
/// stream shares.
fn adts_frame(bytes: &[u8]) -> Option<(usize, u32)> {
    let header = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    // The sync word, a layer of 0, and one of the 13 sample rates.
    if header >> 20 != 0xFFF || header >> 17 & 3 != 0 || header >> 10 & 15 > 12 {
        return None;
    }
    let rest = u32::from_be_bytes(bytes.get(3..7)?.try_into().ok()?);
    let length = (rest >> 13 & 0x1FFF) as usize;
    // Sync, version, layer, profile, sample rate and channels.
    (length > 7).then_some((length, header & 0xFFFE_FDC0))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn identified(bytes: &[u8]) -> Result<Signature, Error> {
        identify(&mut Cursor::new(bytes))
    }

    /// `count` frames of 128 kbit/s MP3 at 44.1 kHz.
    fn mp3(count: usize) -> Vec<u8> {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0xC0];
        frame.resize(417, 0);
        frame.repeat(count)
    }

    /// `count` ADTS frames of 100 bytes at 44.1 kHz.
    fn adts(count: usize) -> Vec<u8> {
        let mut frame = vec![0xFF, 0xF1, 0x50, 0x80, 100 >> 3, (100 & 7) << 5, 0xFC];
        frame.resize(100, 0);
        frame.repeat(count)
    }

    /// The start of a stereo, 16-bit, 48 kHz FLAC file of 5000 frames.
    fn flac_head() -> Vec<u8> {
        let packed: u64 = 48_000 << 44 | 1 << 41 | 15 << 36 | 5000;
        [
            &b"fLaC"[..],
            &[0x80, 0, 0, 34],
            &[0; 10],
            &packed.to_be_bytes(),
            &[0; 16],
        ]
        .concat()
    }

    #[test]
    fn test_identify_names_the_formats() -> Result<(), Box<dyn std::error::Error>> {
        let mp4 = mp4::tests::file(&mp4::tests::Parts::default());
        for (bytes, format, mime) in [
            (mp3(3), CodecFormat::Mp3, "audio/mpeg"),
            (mp3(1), CodecFormat::Mp3, "audio/mpeg"),
            (adts(3), CodecFormat::Aac, "audio/vnd.dlna.adts"),
            (mp4, CodecFormat::Aac, "audio/mp4"),
            (flac_head(), CodecFormat::Flac, "audio/flac"),
        ] {
            let signature = identified(&bytes)?;
            assert_eq!((signature.format, signature.mime), (format, mime));
        }
        let timing = identified(&flac_head())?.timing;
        assert_eq!((timing.rate, timing.frames), (48_000, Some(5000)));
        Ok(())
    }

    #[test]
    fn test_identify_looks_past_a_tag() -> Result<(), Box<dyn std::error::Error>> {
        // A tag of 300 bytes, then a little that belongs to nothing.
        let tag = [&b"ID3\x04\0\0"[..], &[0, 0, 2, 44], &[7; 300], &[0; 50]].concat();
        let tagged = [tag.clone(), mp3(2)].concat();
        assert_eq!(identified(&tagged)?.format, CodecFormat::Mp3);
        // Nothing else may be behind one, and a tag alone is nothing.
        for rest in [flac_head(), Vec::new()] {
            assert!(identified(&[tag.clone(), rest].concat()).is_err());
        }
        // One that claims to be longer than the file.
        let long = [&b"ID3\x04\0\0\x7F\x7F\x7F\x7F"[..], &mp3(2)].concat();
        assert!(identified(&long).is_err());
        Ok(())
    }

    #[test]
    fn test_identify_refuses_everything_else() {
        let wav = [&b"RIFF\0\0\0\0WAVEfmt "[..], &[0; 100]].concat();
        // Layers I and II, a free bit rate, and a frame that nothing follows.
        let layer_2 = [0xFF, 0xFD, 0x90, 0xC0].repeat(200);
        let free = [0xFF, 0xFB, 0x00, 0xC0].repeat(200);
        let alone = [mp3(1), vec![0x55; 400]].concat();
        let cut = mp3(1)[..200].to_vec();
        let cut_flac = flac_head()[..41].to_vec();
        let ogg = [&b"OggS"[..], &[0; 100]].concat();
        let asf = [
            &[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11][..],
            &[0; 100],
        ]
        .concat();
        let playlist = b"#EXTM3U\nhttp://example.com/a.mp3\n".to_vec();
        for bytes in [
            Vec::new(),
            vec![0; 20_000],
            wav,
            layer_2,
            free,
            alone,
            cut,
            cut_flac,
            ogg,
            asf,
            playlist,
        ] {
            let result = identified(&bytes);
            assert!(matches!(result, Err(Error::Undecodable(_))), "{result:?}");
        }
    }
}
