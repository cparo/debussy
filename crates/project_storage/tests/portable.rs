//! A project with audio and MIDI made on each system opens on every other, as a folder and as an
//! archive (`docs/architecture/project.md` "Project bundle", `docs/architecture/archives.md`
//! "Project archives").
//!
//! `fixtures/macos` and `fixtures/windows` each hold `Song.debussy` and `Song.debussy.zip`, made
//! on that system by this file's ignored test, which makes the project of [`session`]:
//!
//! ```sh
//! cargo test -p project_storage --test portable -- --ignored
//! ```
//!
//! The macOS files come from a developer's Mac and the Windows ones from GitHub's Windows runner,
//! out of its log. They stay as they are when the saved format moves on, as older projects do.

use std::error::Error;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use audio_buffers::Layout;
use project_model::{AudioFile, Clip, Control, Note, Sequence, Session, Source};
use project_storage::{Bundle, unpack_archive, write_archive};
use wav_files::{Channels, SampleFormat, Spec, WavWriter};

const RATE: u32 = 48_000;
const FRAMES: usize = 1_000;
/// The stored audio files: a mono take, and a stereo one whose name is not ASCII.
const AUDIO: [&str; 3] = ["Vox 1.wav", "Grüße 1 L.wav", "Grüße 1 R.wav"];

/// A fresh, empty directory for one test.
fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("project-portable-{}-{name}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn file(index: usize) -> AudioFile {
    AudioFile {
        name: AUDIO[index].to_owned(),
        frames: FRAMES as u64,
    }
}

/// The project every fixture holds: a mono, a stereo and a MIDI track, and a named version from
/// before the last.
fn session() -> Result<Session, Box<dyn Error>> {
    let mut session = Session::new_project();
    let vox = session.add_track("Vox", Layout::Mono)?;
    let mut clip = Clip::new(Source::Mono(file(0)), 100, 800, 24_000);
    clip.gain_db = -3.5;
    clip.fade_in = 40;
    session.add_clip(vox, clip)?;
    let drums = session.add_track("Grüße ✓", Layout::Stereo)?;
    let source = Source::Stereo {
        left: file(1),
        right: file(2),
    };
    session.add_clip(drums, Clip::new(source, 0, FRAMES as u64, 0))?;
    session.save_version("Before the keys?")?;
    let keys = session.add_midi_track("Keys")?;
    let notes = [(0, 60), (12_000, 64), (24_000, 67)].map(|(start, pitch)| Note {
        start,
        length: 10_000,
        channel: 0,
        pitch,
        velocity: 100,
    });
    let controls = vec![Control {
        frame: 6_000,
        channel: 0,
        controller: 64,
        value: 127,
    }];
    let sequence = Arc::new(Sequence::new(48_000, notes.to_vec(), controls)?);
    session.add_clip(keys, Clip::new(Source::Midi(sequence), 0, 48_000, 0))?;
    session.set_instrument(keys, "fm")?;
    Ok(session)
}

/// Writes audio file `index` at `path`; its samples are fractions of 100, different in each file.
fn write_audio(index: usize, path: &Path) -> Result<(), Box<dyn Error>> {
    let spec = Spec {
        channels: Channels::Mono,
        sample_rate: RATE,
        format: SampleFormat::Float32,
    };
    let samples: Vec<f32> = (0..FRAMES)
        .map(|n| ((n * (37 + index)) % 201) as f32 / 100.0 - 1.0)
        .collect();
    let mut writer = WavWriter::new(File::create(path)?, spec)?;
    writer.write(&[&samples])?;
    writer.finish()?;
    Ok(())
}

/// Makes the project in `dir` as `Song.debussy` and `Song.debussy.zip`.
fn make(dir: &Path) -> Result<(), Box<dyn Error>> {
    let path = dir.join("Song.debussy");
    let mut bundle = Bundle::create(&path, RATE)?;
    for (index, name) in AUDIO.iter().enumerate() {
        write_audio(index, &bundle.audio_dir().join(name))?;
    }
    bundle.save(&session()?)?;
    write_archive(&path, &dir.join("Song.debussy.zip"))?;
    Ok(())
}

/// Opens the bundle at `path` and checks it holds the project of [`session`] with its audio,
/// before and after another save and cleanup.
fn check(path: &Path) -> Result<(), Box<dyn Error>> {
    let expected = session()?;
    let reference = path.with_extension("expected.wav");
    for _ in 0..2 {
        let (mut bundle, opened) = Bundle::open(path)?;
        assert_eq!(bundle.sample_rate(), RATE);
        assert_eq!(opened.state().tracks, expected.state().tracks);
        assert_eq!(opened.state().nodes.len(), expected.state().nodes.len());
        assert_eq!(
            opened.state().connections.len(),
            expected.state().connections.len()
        );
        assert_eq!(
            opened.versions().keys().collect::<Vec<_>>(),
            ["Before the keys?"]
        );
        for (index, name) in AUDIO.iter().enumerate() {
            write_audio(index, &reference)?;
            assert!(
                fs::read(bundle.audio_dir().join(name))? == fs::read(&reference)?,
                "{name} differs"
            );
        }
        bundle.save(&opened)?;
        assert_eq!(bundle.clean_up(&opened)?, Vec::<String>::new());
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// The fixtures made on `system`.
fn fixtures(system: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(system)
}

/// Checks the folder and the archive in `made`, a directory of fixtures, in copies.
fn check_made(made: &Path, name: &str) -> Result<(), Box<dyn Error>> {
    let dir = scratch(name)?;
    let copy = dir.join("Copy.debussy");
    copy_dir(&made.join("Song.debussy"), &copy)?;
    check(&copy)?;
    let unpacked = unpack_archive(&made.join("Song.debussy.zip"), &dir, u64::MAX)?;
    assert_eq!(unpacked, dir.join("Song.debussy"));
    check(&unpacked)
}

#[test]
fn test_project_made_here_opens_here() -> Result<(), Box<dyn Error>> {
    let dir = scratch("made")?;
    make(&dir)?;
    check_made(&dir, "here")
}

#[test]
fn test_project_made_on_macos_opens() -> Result<(), Box<dyn Error>> {
    check_made(&fixtures("macos"), "macos")
}

#[test]
fn test_project_made_on_windows_opens() -> Result<(), Box<dyn Error>> {
    check_made(&fixtures("windows"), "windows")
}

#[test]
#[ignore = "makes this system's fixtures, which are kept in the repository"]
fn test_make_fixtures() -> Result<(), Box<dyn Error>> {
    let dir = fixtures(std::env::consts::OS);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    make(&dir)
}
