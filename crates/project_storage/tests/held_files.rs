//! Files another program holds, as a virus scanner does on Windows: opening and saving ride it
//! out, and nothing deleted comes back (`docs/architecture/project.md` "Saving", "Cleanup").

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use project_model::Session;
use project_storage::Bundle;

/// A fresh, empty directory for one test.
fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("project-held-{}-{name}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Keeps a file from being deleted or replaced until dropped: on Windows by opening it without
/// sharing that right, elsewhere by making its directory read-only.
struct Held {
    #[cfg(windows)]
    _file: fs::File,
    #[cfg(unix)]
    dir: PathBuf,
}

impl Held {
    #[cfg(windows)]
    fn new(path: &Path) -> Result<Held, Box<dyn Error>> {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ alone.
        let file = fs::OpenOptions::new().read(true).share_mode(1).open(path)?;
        Ok(Held { _file: file })
    }

    #[cfg(unix)]
    fn new(path: &Path) -> Result<Held, Box<dyn Error>> {
        use std::os::unix::fs::PermissionsExt;
        let dir = path.parent().ok_or("no directory")?.to_owned();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555))?;
        Ok(Held { dir })
    }
}

#[cfg(unix)]
impl Drop for Held {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o755));
    }
}

/// The only file in `dir`.
fn only_file(dir: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let files: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    match files.as_slice() {
        [file] => Ok(file.clone()),
        other => Err(format!("{other:?}").into()),
    }
}

#[test]
fn test_open_succeeds_with_a_held_stray_file() -> Result<(), Box<dyn Error>> {
    let path = scratch("stray")?.join("Song.debussy");
    drop(Bundle::create(&path, 48_000)?);
    for stray in ["audio/stale.wav", "versions/old.json.tmp"] {
        let stray = path.join(stray);
        fs::write(&stray, b"x")?;
        let held = Held::new(&stray)?;
        drop(Bundle::open(&path)?);
        assert!(stray.exists(), "{} was not held", stray.display());
        drop(held);
        drop(Bundle::open(&path)?);
        assert!(!stray.exists(), "{} was left", stray.display());
    }
    Ok(())
}

#[test]
fn test_removed_version_whose_file_is_held_goes_with_a_later_save() -> Result<(), Box<dyn Error>> {
    let path = scratch("version")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let mut session = Session::new_project();
    session.save_version("Old")?;
    bundle.save(&session)?;
    let held = Held::new(&only_file(&path.join("versions"))?)?;
    session.remove_version("Old")?;
    assert!(bundle.save(&session).is_err(), "the file was not held");
    drop(held);
    bundle.save(&session)?;
    drop(bundle);
    let (_, opened) = Bundle::open(&path)?;
    assert!(opened.versions().is_empty(), "the version came back");
    Ok(())
}

#[test]
fn test_removed_version_whose_file_was_held_goes_when_the_project_closes()
-> Result<(), Box<dyn Error>> {
    let path = scratch("version-close")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let mut session = Session::new_project();
    session.save_version("Keep")?;
    bundle.save(&session)?;
    let kept = only_file(&path.join("versions"))?;
    session.save_version("Old")?;
    bundle.save(&session)?;
    let old = fs::read_dir(path.join("versions"))?
        .map(|e| e.map(|e| e.path()))
        .find(|p| !p.as_ref().is_ok_and(|p| *p == kept))
        .ok_or("one file")??;
    let held = Held::new(&old)?;
    session.remove_version("Old")?;
    assert!(bundle.save(&session).is_err(), "the file was not held");
    drop(held);
    drop(bundle);
    assert_eq!(only_file(&path.join("versions"))?, kept);
    Ok(())
}

#[test]
fn test_version_named_as_one_whose_file_is_held_leaves_one_file() -> Result<(), Box<dyn Error>> {
    let path = scratch("version-again")?.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let mut session = Session::new_project();
    session.save_version("Mix")?;
    bundle.save(&session)?;
    let held = Held::new(&only_file(&path.join("versions"))?)?;
    session.remove_version("Mix")?;
    assert!(bundle.save(&session).is_err(), "the file was not held");
    drop(held);
    session.add_midi_track("Keys")?;
    session.save_version("Mix")?;
    bundle.save(&session)?;
    drop(bundle);
    only_file(&path.join("versions"))?;
    // Two files with one name would refuse the whole project.
    let (_, opened) = Bundle::open(&path)?;
    assert_eq!(opened.versions(), session.versions());
    Ok(())
}

/// Opens `path` as a scanner does, refusing others its renaming and deletion, and lets go after a
/// moment.
#[cfg(windows)]
fn hold_briefly(path: &Path) -> Result<std::thread::JoinHandle<()>, Box<dyn Error>> {
    let held = Held::new(path)?;
    Ok(std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        drop(held);
    }))
}

#[cfg(windows)]
#[test]
fn test_files_held_briefly_are_waited_for() -> Result<(), Box<dyn Error>> {
    use project_storage::{AppSettings, write_archive};

    let dir = scratch("briefly")?;
    let path = dir.join("Song.debussy");
    let mut bundle = Bundle::create(&path, 48_000)?;
    let mut session = Session::new_project();

    session.save_version("Old")?;
    let scanner = hold_briefly(&path.join("project.json"))?;
    bundle.save(&session)?;
    scanner.join().map_err(|_| "the scanner panicked")?;

    let scanner = hold_briefly(&only_file(&path.join("versions"))?)?;
    session.remove_version("Old")?;
    bundle.save(&session)?;
    scanner.join().map_err(|_| "the scanner panicked")?;
    assert_eq!(fs::read_dir(path.join("versions"))?.count(), 0);

    let archive = dir.join("Song.debussy.zip");
    write_archive(&path, &archive)?;
    let scanner = hold_briefly(&archive)?;
    write_archive(&path, &archive)?;
    scanner.join().map_err(|_| "the scanner panicked")?;

    let settings = dir.join("settings.json");
    AppSettings::default().save(&settings)?;
    let scanner = hold_briefly(&settings)?;
    AppSettings::default().save(&settings)?;
    scanner.join().map_err(|_| "the scanner panicked")?;

    let stray = path.join("audio").join("stale.wav");
    fs::write(&stray, b"x")?;
    let scanner = hold_briefly(&stray)?;
    assert_eq!(bundle.clean_up(&session)?, ["stale.wav"]);
    scanner.join().map_err(|_| "the scanner panicked")?;
    Ok(())
}
