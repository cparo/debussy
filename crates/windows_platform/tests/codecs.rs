//! Media Foundation codecs: FLAC and AAC round trips, MP3 decoding, alignment, and untrusted files
//! refused without panicking. The equivalents of `macos_platform`'s `tests/codecs.rs`.
//!
//! A Windows without Media Foundation skips them, saying so. On GitHub, whose runners have it, that
//! fails instead, so a pass there means that they ran.

#![cfg(target_os = "windows")]

use std::error::Error;
use std::f32::consts::TAU;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use platform_interfaces::{
    CodecFormat, Codecs, EncodeSettings, Error as PlatformError, FlacDepth, SourceInfo,
};
use windows_platform::WindowsCodecs;

type TestResult = Result<(), Box<dyn Error>>;

/// Whether there are codecs to test.
fn codecs_present() -> bool {
    let Some(why) = WindowsCodecs::new().unavailable() else {
        return true;
    };
    assert!(std::env::var_os("CI").is_none(), "{why}");
    eprintln!("SKIPPED: {why}");
    false
}

fn dir(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("windows-platform-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// One second of interleaved stereo: 1 kHz left, 440 Hz right, at half scale.
fn tone(rate: u32) -> Vec<f32> {
    (0..rate)
        .flat_map(|n| {
            let t = n as f32 / rate as f32;
            [
                0.5 * (TAU * 1000.0 * t).sin(),
                0.5 * (TAU * 440.0 * t).sin(),
            ]
        })
        .collect()
}

/// `frames` frames of mono that match themselves at no other position: a sweep up from 200 Hz by
/// 10 kHz a second, at half scale.
fn sweep(frames: usize, rate: u32) -> Vec<f32> {
    (0..frames)
        .map(|n| {
            let t = n as f32 / rate as f32;
            0.5 * (TAU * (200.0 * t + 5000.0 * t * t)).sin()
        })
        .collect()
}

/// Every frame of `path`, interleaved, read in odd-sized chunks.
fn decode(path: &Path) -> Result<(SourceInfo, Vec<f32>), Box<dyn Error>> {
    let mut decoder = WindowsCodecs::new().decode(path)?;
    let info = decoder.info();
    let channels = usize::from(info.channels);
    let mut out = Vec::new();
    let mut buffer = vec![0.0; channels * 777];
    loop {
        let n = decoder.read(&mut buffer)?;
        if n == 0 {
            return Ok((info, out));
        }
        out.extend_from_slice(buffer.get(..channels * n).ok_or("overread")?);
    }
}

/// Encodes `samples` in odd-sized chunks to `path`.
fn encode(
    path: &Path,
    settings: EncodeSettings,
    samples: &[f32],
    rate: u32,
    channels: u16,
) -> TestResult {
    let mut encoder = WindowsCodecs::new().encode(path, settings, rate, channels)?;
    for chunk in samples.chunks(usize::from(channels) * 1001) {
        encoder.write(chunk)?;
    }
    encoder.finish()?;
    Ok(())
}

/// The largest difference between a sample and the one at its place.
fn worst_error(input: &[f32], out: &[f32]) -> f32 {
    let differences = input.iter().zip(out).map(|(a, b)| (a - b).abs());
    differences.fold(0.0, f32::max)
}

/// The shift of `out` against `input`, in frames, at which they match best.
fn lag(input: &[f32], out: &[f32]) -> i64 {
    let at = |samples: &[f32], n: i64| {
        usize::try_from(n)
            .ok()
            .and_then(|n| samples.get(n).copied())
            .unwrap_or(0.0)
    };
    let product = |shift: i64| -> f64 {
        // Enough of the middle to have one best place.
        (4000..7000)
            .map(|n| f64::from(at(input, n)) * f64::from(at(out, n + shift)))
            .sum()
    };
    (-3000..=3000)
        .map(|shift| (shift, product(shift)))
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or(i64::MAX, |(shift, _)| shift)
}

#[test]
fn test_flac_round_trips_within_quantisation() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("flac")?;
    // Every project rate, and those a file being imported is likely to have.
    for rate in [22_050, 44_100, 48_000, 88_200, 96_000, 192_000] {
        for (depth, bits) in [(FlacDepth::Int16, 16), (FlacDepth::Int24, 24)] {
            for channels in [1, 2] {
                let mut samples = tone(rate);
                samples.truncate(usize::from(channels) * 20_001);
                let path = dir.join(format!("{rate}-{bits}-{channels}.flac"));
                let settings = EncodeSettings::Flac { depth };
                encode(&path, settings, &samples, rate, channels)?;
                let (info, out) = decode(&path)?;
                let name = path.display();
                assert_eq!(info.format, CodecFormat::Flac);
                assert_eq!((info.sample_rate, info.channels), (rate, channels));
                assert_eq!(info.frames, Some(20_001), "{name}");
                assert_eq!(out.len(), samples.len(), "{name}");
                let step = 2.0f32.powi(1 - bits);
                let worst = worst_error(&samples, &out);
                assert!(worst <= step, "{name}: error {worst}");
            }
        }
    }
    Ok(())
}

#[test]
fn test_aac_round_trip_lines_up_from_the_first_frame_to_the_last() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("aac")?;
    let encoding = WindowsCodecs::new()
        .aac_encoding()
        .ok_or("no AAC encoder")?;
    for &rate in encoding.sample_rates.ok_or("no rates")? {
        for &bitrate_kbps in encoding.bitrates_kbps {
            // Lengths that end inside a packet of 1024 frames, with one, and just after one.
            for frames in [20_000, 20_480 - 2112, 20_481 - 2112] {
                let samples = sweep(frames, rate);
                let path = dir.join(format!("{rate}-{bitrate_kbps}-{frames}.m4a"));
                encode(
                    &path,
                    EncodeSettings::Aac { bitrate_kbps },
                    &samples,
                    rate,
                    1,
                )?;
                let (info, out) = decode(&path)?;
                let name = path.display();
                assert_eq!(info.format, CodecFormat::Aac);
                assert_eq!((info.sample_rate, info.channels), (rate, 1));
                assert_eq!(info.frames, Some(frames as u64), "{name}");
                assert_eq!(out.len(), frames, "{name}");
                let (lag, worst) = (lag(&samples, &out), worst_error(&samples, &out));
                println!("{name}: lag {lag}, worst difference {worst}");
                assert_eq!(lag, 0, "{name}");
                // No frame is wrong by more than coding is, the first and the last included.
                assert!(worst < 0.1, "{name}: error {worst}");
            }
        }
    }
    Ok(())
}

#[test]
fn test_aac_keeps_stereo() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let path = dir("stereo")?.join("t.m4a");
    let samples = tone(48_000);
    encode(
        &path,
        EncodeSettings::Aac { bitrate_kbps: 192 },
        &samples,
        48_000,
        2,
    )?;
    let (info, out) = decode(&path)?;
    assert_eq!((info.channels, out.len()), (2, samples.len()));
    let worst = worst_error(&samples, &out);
    assert!(worst < 0.1, "error {worst}");
    Ok(())
}

#[test]
fn test_aac_made_on_a_mac_lines_up() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    // The sweep, encoded by `macos_platform`.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/made-on-a-mac.m4a");
    let (info, out) = decode(&path)?;
    assert_eq!((info.sample_rate, info.channels), (44_100, 1));
    let samples = sweep(12_000, 44_100);
    assert_eq!(out.len(), samples.len());
    let (lag, worst) = (lag(&samples, &out), worst_error(&samples, &out));
    assert_eq!(lag, 0);
    assert!(worst < 0.1, "error {worst}");
    Ok(())
}

/// `frames` frames of MPEG-1 Layer III, 128 kbit/s, 44.1 kHz mono, holding digital silence: a
/// valid header and all-zero side information and main data. Made here, so no third-party file.
fn silent_mp3(frames: usize) -> Vec<u8> {
    let mut frame = vec![0xFF, 0xFB, 0x90, 0xC0];
    frame.resize(144 * 128_000 / 44_100, 0);
    frame.repeat(frames)
}

#[test]
fn test_mp3_decodes() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let codecs = WindowsCodecs::new();
    assert!(codecs.can_decode(CodecFormat::Mp3));
    assert!(!codecs.can_encode(CodecFormat::Mp3));
    // The name does not matter, only what is inside.
    for name in ["silence.mp3", "silence.wma", "silence"] {
        let path = dir("mp3")?.join(name);
        std::fs::write(&path, silent_mp3(200))?;
        let (info, out) = decode(&path)?;
        assert_eq!(info.format, CodecFormat::Mp3);
        assert_eq!((info.sample_rate, info.channels), (44_100, 1));
        assert!(out.iter().all(|s| s.abs() < 1e-6));
        // 1152 frames per MP3 frame, less the decoder's delay.
        assert!(
            (200 * 1152 - 3000..=200 * 1152).contains(&out.len()),
            "{} frames",
            out.len()
        );
    }
    Ok(())
}

/// The raw AAC packets of the MPEG-4 file `bytes`, as Windows writes it, behind ADTS headers.
fn to_adts(bytes: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let body = |kind: &[u8; 4]| {
        let at = bytes.windows(4).position(|w| w == kind)?;
        bytes.get(at + 4..)
    };
    let number = |bytes: &[u8], at: usize| -> Option<usize> {
        let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
        usize::try_from(u32::from_be_bytes(bytes)).ok()
    };
    let sizes = body(b"stsz").ok_or("no sizes")?;
    let offsets = body(b"stco").ok_or("no offsets")?;
    assert_eq!(number(offsets, 4), Some(1), "chunks");
    let mut at = number(offsets, 8).ok_or("no offset")?;
    let mut out = Vec::new();
    for packet in 0..number(sizes, 8).ok_or("no count")? {
        let size = number(sizes, 12 + 4 * packet).ok_or("no size")?;
        let length = size + 7;
        // AAC-LC at 44.1 kHz, mono.
        out.extend([
            0xFF,
            0xF1,
            0x50,
            0x40 | (length >> 11) as u8,
            (length >> 3) as u8,
            (length << 5) as u8 | 0x1F,
            0xFC,
        ]);
        out.extend(bytes.get(at..at + size).ok_or("no packet")?);
        at += size;
    }
    Ok(out)
}

#[test]
fn test_adts_decodes() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("adts")?;
    let samples = sweep(12_000, 44_100);
    let mp4 = dir.join("t.m4a");
    encode(
        &mp4,
        EncodeSettings::Aac { bitrate_kbps: 128 },
        &samples,
        44_100,
        1,
    )?;
    let path = dir.join("t.aac");
    std::fs::write(&path, to_adts(&std::fs::read(&mp4)?)?)?;
    let (info, out) = decode(&path)?;
    assert_eq!(info.format, CodecFormat::Aac);
    assert_eq!((info.sample_rate, info.channels), (44_100, 1));
    // The stream cannot say how long the delay before its audio is, so that stays.
    assert_eq!(lag(&samples, &out), 2112);
    Ok(())
}

/// `length` bytes of noise.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x1234_5678u32;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

#[test]
fn test_decode_refuses_untrusted_files_without_panicking() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("untrusted")?;
    let codecs = WindowsCodecs::new();
    // The contract: a missing file is an I/O error.
    assert!(matches!(
        codecs.decode(&dir.join("missing.flac")),
        Err(PlatformError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound
    ));
    // Noise under every extension, as it is and behind the start of each format.
    for start in [
        &b""[..],
        b"fLaC\0\0\0\x22",
        b"\0\0\0\x18ftypM4A ",
        b"ID3\x04\0\0\0\0\0\0",
        b"\xFF\xFB\x90\xC0",
        b"\xFF\xF1\x50\x80",
    ] {
        for name in ["junk.mp3", "junk.m4a", "junk.flac", "junk.bin"] {
            let path = dir.join(name);
            std::fs::write(&path, [start, &noise(50_000)].concat())?;
            let result = decode(&path);
            assert!(result.is_err(), "{name} after {start:?} was accepted");
        }
    }
    // WAV is read in-house (ADR-0025), not through Media Foundation.
    let wav = dir.join("tone.wav");
    // 500 frames of 16-bit mono at 48 kHz.
    let header = [
        &b"RIFF\x0C\x04\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xBB\0\0"[..],
        b"\0\x77\x01\0\x02\0\x10\0data\xE8\x03\0\0",
    ]
    .concat();
    std::fs::write(&wav, [header, vec![0; 1000]].concat())?;
    assert!(matches!(
        codecs.decode(&wav),
        Err(PlatformError::Undecodable(_))
    ));
    Ok(())
}

#[test]
fn test_decode_survives_cut_and_damaged_files() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("damaged")?;
    let rate = 48_000;
    let samples = sweep(rate as usize / 2, rate);
    let flac = dir.join("whole.flac");
    let depth = FlacDepth::Int16;
    encode(&flac, EncodeSettings::Flac { depth }, &samples, rate, 1)?;
    let m4a = dir.join("whole.m4a");
    encode(
        &m4a,
        EncodeSettings::Aac { bitrate_kbps: 96 },
        &samples,
        rate,
        1,
    )?;
    let tame = |bytes: &[u8], name: &str| -> TestResult {
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        // It is refused, fails part way or ends early; whatever comes out is a sane length.
        if let Ok((info, out)) = decode(&path) {
            assert!((1..=2).contains(&info.channels), "{name}");
            assert!(out.len() < 4 * samples.len(), "{name}: {}", out.len());
        }
        Ok(())
    };
    let files = [
        ("flac", std::fs::read(&flac)?),
        ("m4a", std::fs::read(&m4a)?),
        ("mp3", silent_mp3(40)),
    ];
    for (kind, whole) in &files {
        for tenth in 0..10 {
            let cut = whole.get(..whole.len() * tenth / 10).ok_or("past end")?;
            tame(cut, &format!("cut-{tenth}.{kind}"))?;
        }
        for (i, &[a, b, c, change]) in noise(4 * 60).as_chunks().0.iter().enumerate() {
            let at = u32::from_le_bytes([a, b, c, 0]) as usize;
            let mut bad = whole.clone();
            // Half of them in the headers, where damage does most.
            let within = if i % 2 == 0 { 400 } else { bad.len() };
            bad[at % within] ^= change | 1;
            tame(&bad, &format!("bad-{i}.{kind}"))?;
        }
    }
    // The index of an MPEG-4 file is at its end.
    for i in 0..60 {
        let mut bad = files[1].1.clone();
        let at = bad.len() - 1 - 13 * i;
        bad[at] = bad[at].wrapping_add(0x41);
        tame(&bad, &format!("index-{i}.m4a"))?;
    }
    Ok(())
}

#[test]
fn test_decode_keeps_others_from_changing_the_file() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let path = dir("held")?.join("t.mp3");
    std::fs::write(&path, silent_mp3(200))?;
    let decoder = WindowsCodecs::new().decode(&path)?;
    assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
    assert!(std::fs::read(&path).is_ok());
    drop(decoder);
    std::fs::write(&path, b"")?;
    Ok(())
}

#[test]
fn test_files_are_closed_when_a_codec_is_done_with_them() -> TestResult {
    if !codecs_present() {
        return Ok(());
    }
    let dir = dir("closed")?;
    let codecs = WindowsCodecs::new();
    // A decoder's file cannot be opened for writing, nor an encoder's without sharing writing.
    let decoded = |path: &Path| std::fs::OpenOptions::new().write(true).open(path);
    let encoded = |path: &Path| {
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(0x1 | 0x4).open(path)
    };
    let flac = EncodeSettings::Flac {
        depth: FlacDepth::Int16,
    };
    for i in 0..200 {
        // Files Media Foundation is given, and refuses.
        for (name, start) in [
            ("junk.flac", &b"fLaC\0\0\0\x22"[..]),
            ("junk.mp3", &silent_mp3(3)),
        ] {
            let path = dir.join(format!("{i}-{name}"));
            std::fs::write(&path, [start, &noise(50_000)].concat())?;
            drop(codecs.decode(&path));
            decoded(&path).map_err(|e| format!("{name}, round {i}: {e}"))?;
        }
        // One read part way, after one written.
        let path = dir.join(format!("{i}-whole.flac"));
        encode(&path, flac, &[0.25; 9000], 48_000, 1)?;
        encoded(&path).map_err(|e| format!("encoded, round {i}: {e}"))?;
        let mut decoder = codecs.decode(&path)?;
        decoder.read(&mut [0.0; 100])?;
        drop(decoder);
        decoded(&path).map_err(|e| format!("decoded, round {i}: {e}"))?;
    }
    Ok(())
}

#[test]
fn test_encode_refuses_what_it_cannot_write_and_makes_no_file() -> TestResult {
    let codecs = WindowsCodecs::new();
    let path = dir("never")?.join("never");
    let flac = EncodeSettings::Flac {
        depth: FlacDepth::Int16,
    };
    let aac = |bitrate_kbps| EncodeSettings::Aac { bitrate_kbps };
    for (settings, rate, channels) in [
        (flac, 48_000, 0),
        (flac, 48_000, 3),
        (aac(256), 48_000, 2),
        (aac(192), 96_000, 2),
    ] {
        assert!(codecs.encode(&path, settings, rate, channels).is_err());
        assert!(!path.exists());
    }
    Ok(())
}
