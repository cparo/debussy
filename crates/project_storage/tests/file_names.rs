//! Audio file names and the file system's own idea of which names are the same
//! (`docs/architecture/project.md` "File names", "Cleanup").

use std::error::Error;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use audio_buffers::Layout;
use project_model::{AudioFile, Clip, Session, Source};
use project_storage::{Bundle, Error as StorageError, unpack_archive, write_archive};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A fresh, empty directory for one test.
fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("project-names-{}-{name}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A session with a mono track holding one clip of each named file.
fn session(names: &[&str]) -> Result<Session, Box<dyn Error>> {
    let mut session = Session::new_project();
    for name in names {
        let track = session.add_track("Vox", Layout::Mono)?;
        let file = AudioFile {
            name: (*name).to_owned(),
            frames: 100,
        };
        session.add_clip(track, Clip::new(Source::Mono(file), 0, 10, 0))?;
    }
    Ok(session)
}

#[test]
fn test_clean_up_keeps_a_used_file_whose_case_differs_on_disk() -> Result<(), Box<dyn Error>> {
    let path = scratch("case")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    bundle.save(&session(&["vox.wav", "grüße.wav", "Bass.wav"])?)?;
    let audio = bundle.audio_dir();
    for name in ["Vox.wav", "GRÜßE.wav", "Bass.wav", "stale.wav"] {
        fs::write(audio.join(name), b"x")?;
    }
    drop(bundle);
    drop(Bundle::open(&path)?);
    for name in ["Vox.wav", "GRÜßE.wav", "Bass.wav"] {
        assert!(audio.join(name).exists(), "{name} was deleted");
    }
    assert!(!audio.join("stale.wav").exists());
    Ok(())
}

#[test]
fn test_open_refuses_file_names_another_system_would_not_keep() -> Result<(), Box<dyn Error>> {
    let path = scratch("refused")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    for name in [
        "NUL.wav", "com1.wav", "a?.wav", "a\".wav", "a\t.wav", "a.wav.", "a.wav ",
    ] {
        bundle.save(&session(&[name])?)?;
        drop(bundle);
        let error = Bundle::open(&path)
            .err()
            .ok_or(format!("{name:?} opened"))?;
        assert!(matches!(error, StorageError::Invalid { .. }), "{error}");
        fs::remove_dir_all(&path)?;
        bundle = Bundle::create(&path, 48_000)?;
    }
    Ok(())
}

#[test]
fn test_open_takes_names_differing_only_by_case_only_where_both_files_are_there()
-> Result<(), Box<dyn Error>> {
    let path = scratch("both")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let audio = bundle.audio_dir();
    bundle.save(&session(&["Vox.wav", "vox.wav"])?)?;
    drop(bundle);
    let refused = |path: &Path| matches!(Bundle::open(path), Err(StorageError::Invalid { .. }));
    assert!(refused(&path), "neither file is there");
    fs::write(audio.join("Vox.wav"), b"x")?;
    assert!(refused(&path), "one file is there");
    fs::write(audio.join("vox.wav"), b"x")?;
    // A case-sensitive file system now holds both, as it may have since they were recorded.
    let both = fs::read_dir(&audio)?.count() == 2;
    assert_eq!(refused(&path), !both);
    assert_eq!(fs::read_dir(&audio)?.count(), if both { 2 } else { 1 });
    // Neither an archive nor another system could hold them.
    let archive = path.with_extension("zip");
    assert_eq!(write_archive(&path, &archive).is_err(), both);
    Ok(())
}

/// Writes a zip at `path` holding a bundle named `top` with `audio` files.
fn zip_of(path: &Path, top: &str, audio: &[&str]) -> Result<(), Box<dyn Error>> {
    let mut zip = ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file(format!("{top}/project.json"), options)?;
    for name in audio {
        zip.start_file(format!("{top}/audio/{name}"), options)?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn test_unpack_archive_cleans_the_project_name() -> Result<(), Box<dyn Error>> {
    let dir = scratch("cleaned")?;
    let archive = dir.join("a.zip");
    for (top, unpacked) in [
        ("What? *Live*.debussy", "What_ _Live_.debussy"),
        ("a\tb.debussy", "a_b.debussy"),
        ("CON.debussy", "_CON.debussy"),
        ("prn.v2.debussy", "_prn.v2.debussy"),
        ("Song. .debussy", "Song. .debussy"),
    ] {
        zip_of(&archive, top, &["a.wav"])?;
        let path = unpack_archive(&archive, &dir, u64::MAX)?;
        assert_eq!(path, dir.join(unpacked));
        assert!(path.join("audio").join("a.wav").is_file());
    }
    // What was refused before still is.
    for top in [".hidden.debussy", "..", "C:a.debussy", "a\\b.debussy"] {
        zip_of(&archive, top, &[])?;
        let result = unpack_archive(&archive, &dir, u64::MAX);
        assert!(result.is_err(), "{top:?} unpacked");
    }
    Ok(())
}

#[test]
fn test_unpack_archive_refuses_audio_names_another_system_would_not_keep()
-> Result<(), Box<dyn Error>> {
    let dir = scratch("archive")?;
    let projects = dir.join("projects");
    fs::create_dir(&projects)?;
    let archive = dir.join("a.zip");
    for audio in [
        &["NUL.wav"] as &[&str],
        &["lpt1.x.wav"],
        &["a|b.wav"],
        &["Vox.wav", "vox.wav"],
        &["É.wav", "é.wav"],
    ] {
        zip_of(&archive, "Song.debussy", audio)?;
        let result = unpack_archive(&archive, &projects, u64::MAX);
        assert!(
            matches!(result, Err(StorageError::Archive { .. })),
            "{audio:?}: {result:?}"
        );
        assert_eq!(fs::read_dir(&projects)?.count(), 0);
    }
    Ok(())
}

#[test]
fn test_project_works_at_a_path_longer_than_windows_usually_takes() -> Result<(), Box<dyn Error>> {
    let mut dir = scratch("long")?;
    for _ in 0..4 {
        dir.push(
            "a folder with quite a long name, as deep as some people like to sort their music",
        );
    }
    fs::create_dir_all(&dir)?;
    assert!(dir.as_os_str().len() > 300);
    let path = dir.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let mut session = session(&["used.wav"])?;
    session.save_version("First")?;
    bundle.save(&session)?;
    for name in ["used.wav", "stale.wav"] {
        fs::write(bundle.audio_dir().join(name), b"x")?;
    }
    assert!(Bundle::is_open(&path));
    drop(bundle);
    let (bundle, opened) = Bundle::open(&path)?;
    assert_eq!(opened.state(), session.state());
    assert_eq!(opened.versions(), session.versions());
    assert_eq!(fs::read_dir(bundle.audio_dir())?.count(), 1);
    drop(bundle);
    let archive = dir.join("Song.debussy.zip");
    write_archive(&path, &archive)?;
    let unpacked = unpack_archive(&archive, &dir, u64::MAX)?;
    assert_eq!(unpacked, dir.join("Song 2.debussy"));
    let (_, opened) = Bundle::open(&unpacked)?;
    assert_eq!(opened.state(), session.state());
    // `canonicalize` gives Windows' `\\?\` form of the path, which must open too.
    drop(Bundle::open(&path.canonicalize()?)?);
    Ok(())
}
