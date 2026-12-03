//! The bundle directory: creating, opening, saving and cleaning up (`docs/architecture/project.md`
//! "Project bundle", "Saving", "Loading", ADR-0013, ADR-0049).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use project_model::{Session, State};
use serde::Serialize;

use crate::error::Error;
use crate::files::{Files, sync_dir};
use crate::format::SavedProject;
use crate::migrate;
use crate::names::{case_clashes, case_key, is_plain_file_name};
use crate::recovery::{self, RECORDING_FILE, Recording, Recovery, SavedRecording};
use crate::validate::{self, MAX_NAME_BYTES, SAMPLE_RATES};

/// The largest file this build will read, in bytes.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// A project bundle's extension.
pub const BUNDLE_EXTENSION: &str = "debussy";

/// The most named versions a bundle may hold.
pub const MAX_VERSIONS: usize = 10_000;

pub(crate) const PROJECT_FILE: &str = "project.json";
pub(crate) const VERSIONS_DIR: &str = "versions";
pub(crate) const AUDIO_DIR: &str = "audio";
pub(crate) const CACHE_DIR: &str = "cache";
/// An empty file a process holds an exclusive lock on while it has the bundle open.
const LOCK_FILE: &str = "lock";
/// The suffix of a file being written; one left by a crash is deleted on open.
const TEMP_SUFFIX: &str = ".tmp";

/// A named version as last saved: its stamp (file name) and its state.
#[derive(Debug, Clone)]
struct SavedVersion {
    stamp: String,
    state: State,
}

/// An open project bundle. It remembers which versions are on disk, so a save writes only what
/// changed, and holds the bundle's lock for its lifetime: no other process can open the bundle
/// until it is dropped.
#[derive(Debug)]
pub struct Bundle {
    path: PathBuf,
    sample_rate: u32,
    versions: BTreeMap<String, SavedVersion>,
    /// The deleted versions, still in `versions`, whose files a save could not remove.
    held: BTreeSet<String>,
    /// What opening found in a recording marker, until taken.
    recovery: Option<Recovery>,
    /// The locked `lock` file; dropping it releases the lock.
    _lock: File,
}

impl Bundle {
    /// Makes a new bundle at `path` (normally `<name>.debussy`) for a new project at
    /// `sample_rate` (no tracks and a project mixer, ADR-0058), with its `audio/`, `versions/`
    /// and `cache/` directories, a `project.json`, and a `lock` the bundle holds locked.
    ///
    /// # Errors
    ///
    /// [`Error::SampleRate`], [`Error::Exists`], [`Error::Inside`] when `path` is inside another
    /// bundle, [`Error::Locked`], [`Error::Io`].
    pub fn create(path: &Path, sample_rate: u32) -> Result<Bundle, Error> {
        if !SAMPLE_RATES.contains(&sample_rate) {
            return Err(Error::SampleRate(sample_rate));
        }
        if path.exists() {
            return Err(Error::Exists(path.to_owned()));
        }
        refuse_inside_bundle(path)?;
        for dir in [AUDIO_DIR, VERSIONS_DIR, CACHE_DIR] {
            let dir = path.join(dir);
            fs::create_dir_all(&dir).map_err(io(&dir))?;
        }
        let lock = lock(path)?;
        let mut bundle = Bundle {
            path: path.to_owned(),
            sample_rate,
            versions: BTreeMap::new(),
            held: BTreeSet::new(),
            recovery: None,
            _lock: lock,
        };
        bundle.save(&Session::new_project())?;
        Ok(bundle)
    }

    /// Opens the bundle at `path`: checks that it holds a `project.json`, without which nothing
    /// there is touched, locks it (creating `lock` if missing), reads and checks `project.json`,
    /// deletes files left half-written by a crash, reads and checks every version (a file from
    /// elsewhere is untrusted), recovers the takes of a pass a crash cut off
    /// ([`Bundle::take_recovery`]), then deletes audio files that neither the state, any version
    /// nor a recovered take uses. A file that cannot be deleted is left for the next open. The
    /// returned [`Bundle`] holds the lock until it is dropped.
    ///
    /// # Errors
    ///
    /// [`Error::NotAProject`], [`Error::Locked`] when another process has the bundle open,
    /// [`Error::Io`] (including a file system that cannot lock), [`Error::Json`],
    /// [`Error::NewerFormat`], [`Error::TooLarge`], [`Error::Invalid`].
    pub fn open(path: &Path) -> Result<(Bundle, Session), Error> {
        let project_path = path.join(PROJECT_FILE);
        check_is_project(path, &project_path)?;
        let lock = lock(path)?;
        let saved = read_saved(&project_path)?;
        let sample_rate = saved.sample_rate;
        if saved.name.is_some() || saved.saved_at.is_some() {
            return Err(invalid(&project_path, "project.json names a version"));
        }
        let state = validate::from_saved(saved).map_err(|r| invalid(&project_path, &r))?;

        // Only now is it sure that the `.tmp` files here are Debussy's: any folder can be chosen,
        // and other programs have a `project.json` too.
        let versions_dir = path.join(VERSIONS_DIR);
        let mut files = Files::new();
        remove_temp_files(path, &mut files)?;
        if versions_dir.is_dir() {
            remove_temp_files(&versions_dir, &mut files)?;
        }
        let mut versions = BTreeMap::new();
        if versions_dir.is_dir() {
            for file in json_files(&versions_dir)? {
                if versions.len() == MAX_VERSIONS {
                    return Err(Error::TooLarge {
                        path: versions_dir,
                        what: "number of versions",
                        limit: MAX_VERSIONS as u64,
                    });
                }
                let (name, version) = read_version(&file, sample_rate)?;
                if versions.insert(name.clone(), version).is_some() {
                    return Err(invalid(&file, &format!("a second version named {name:?}")));
                }
            }
        }
        let session = Session::open(
            state,
            versions
                .iter()
                .map(|(name, v)| (name.clone(), v.state.clone()))
                .collect(),
        );
        let audio = path.join(AUDIO_DIR);
        check_case(&session, &audio).map_err(|r| invalid(&project_path, &r))?;
        let (recovery, keep) = recovery::recover(path, &audio, &session, sample_rate, &mut files);
        let bundle = Bundle {
            path: path.to_owned(),
            sample_rate,
            versions,
            held: BTreeSet::new(),
            recovery,
            _lock: lock,
        };
        // Nothing depends on cleanup, so what it could not do is left for the next open.
        let _ = bundle.clean_up_keeping(&session, &keep, &mut files);
        Ok((bundle, session))
    }

    /// Saves `session`: its current state to `project.json`, each new or changed named version to
    /// `versions/<stamp>.json`, and removes the files of deleted versions. Every file is written
    /// crash-safely: to a temporary file, synced, then renamed over the old one. A deleted
    /// version whose file cannot be removed is reported once all else is saved, and its removal
    /// is tried again by the next save and when the bundle is dropped.
    ///
    /// # Errors
    ///
    /// [`Error::Io`], [`Error::Json`].
    pub fn save(&mut self, session: &Session) -> Result<(), Error> {
        let mut files = Files::new();
        let saved = validate::to_saved(session.state(), self.sample_rate);
        write_json(&self.path.join(PROJECT_FILE), &saved, &mut files)?;

        let versions_dir = self.path.join(VERSIONS_DIR);
        fs::create_dir_all(&versions_dir).map_err(io(&versions_dir))?;
        for (name, state) in session.versions() {
            if self.versions.get(name).is_some_and(|v| v.state == *state) {
                continue;
            }
            let stamp = match self.versions.get(name) {
                Some(version) => version.stamp.clone(),
                None => self.new_stamp(),
            };
            let mut saved = validate::to_saved(state, self.sample_rate);
            saved.name = Some(name.clone());
            saved.saved_at = Some(stamp.clone());
            let file = versions_dir.join(format!("{stamp}.json"));
            write_json(&file, &saved, &mut files)?;
            self.versions.insert(
                name.clone(),
                SavedVersion {
                    stamp,
                    state: state.clone(),
                },
            );
        }
        // A version is forgotten only once its file is gone. Otherwise the file would never be
        // tried again, and a new version of the same name would leave two files with one name.
        self.held.clear();
        let mut left = Ok(());
        self.versions.retain(|name, version| {
            if session.versions().contains_key(name) {
                return true;
            }
            let file = versions_dir.join(format!("{}.json", version.stamp));
            match files.remove(&file) {
                Ok(()) => false,
                Err(error) if is_missing(&error) => false,
                Err(error) => {
                    left = Err(error);
                    self.held.insert(name.clone());
                    true
                }
            }
        });
        sync_dir(&versions_dir)?;
        left
    }

    /// Deletes every audio file in `audio/` that neither `session`'s current state nor any of its
    /// versions uses, and every MIDI take journal, returning their names. A file that cannot be
    /// deleted is left for the next time. Call it only when no undo history can refer to them:
    /// [`Bundle::open`] does, and the application does on closing the project.
    ///
    /// # Errors
    ///
    /// [`Error::Io`].
    pub fn clean_up(&self, session: &Session) -> Result<Vec<String>, Error> {
        self.clean_up_keeping(session, &BTreeSet::new(), &mut Files::new())
    }

    /// [`Bundle::clean_up`], also keeping the files in `extra`.
    fn clean_up_keeping(
        &self,
        session: &Session,
        extra: &BTreeSet<String>,
        files: &mut Files,
    ) -> Result<Vec<String>, Error> {
        let audio = self.audio_dir();
        if !audio.is_dir() {
            return Ok(Vec::new());
        }
        let mut used: BTreeSet<&str> = session.referenced_files();
        used.extend(extra.iter().map(String::as_str));
        // Every name is read before any file is deleted, to know which files the used names reach.
        let mut listed = BTreeMap::new();
        for entry in fs::read_dir(&audio).map_err(io(&audio))? {
            let entry = entry.map_err(io(&audio))?;
            if let Ok(name) = entry.file_name().into_string() {
                listed.insert(name, entry.file_type().is_ok_and(|t| t.is_file()));
            }
        }
        let keep = names_on_disk(&audio, &used, &listed);
        let mut removed = Vec::new();
        for (name, is_file) in listed {
            if is_file
                && is_plain_file_name(&name)
                && is_take_file(&name)
                && !keep.contains(&name)
                && files.remove(&audio.join(&name)).is_ok()
            {
                removed.push(name);
            }
        }
        Ok(removed)
    }

    /// Records the pass being recorded in `recording.json`, crash-safely, so its takes can be
    /// recovered if the process dies before they are placed (`docs/architecture/recording.md`
    /// "Take recovery").
    ///
    /// # Errors
    ///
    /// [`Error::Io`], [`Error::Json`].
    pub fn mark_recording(&self, recording: &Recording) -> Result<(), Error> {
        write_json(
            &self.path.join(RECORDING_FILE),
            &SavedRecording::from(recording),
            &mut Files::new(),
        )
    }

    /// Removes `recording.json`, if present, once the pass's takes are placed or discarded.
    ///
    /// # Errors
    ///
    /// [`Error::Io`].
    pub fn clear_recording(&self) -> Result<(), Error> {
        let marker = self.path.join(RECORDING_FILE);
        match Files::new().remove(&marker) {
            Ok(()) => sync_dir(&self.path),
            Err(error) if is_missing(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// What [`Bundle::open`] found in a recording marker, the first time it is asked.
    pub fn take_recovery(&mut self) -> Option<Recovery> {
        self.recovery.take()
    }

    /// Whether a process (this one included) has the bundle at `path` open, judged by trying a
    /// shared lock on its `lock` file and releasing it at once. A bundle without a `lock` file,
    /// or whose lock cannot be checked, counts as not open; [`Bundle::open`] reports the latter.
    pub fn is_open(path: &Path) -> bool {
        let Ok(file) = File::open(path.join(LOCK_FILE)) else {
            return false;
        };
        matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
    }

    /// The bundle's directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The project sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The directory of the project's audio files.
    pub fn audio_dir(&self) -> PathBuf {
        self.path.join(AUDIO_DIR)
    }

    /// The directory of derived data, which may be deleted at any time.
    pub fn cache_dir(&self) -> PathBuf {
        self.path.join(CACHE_DIR)
    }

    /// A stamp for a new version: now, in ISO 8601 basic UTC with milliseconds, moved on a
    /// millisecond at a time past any stamp in use.
    fn new_stamp(&self) -> String {
        let mut millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let used: BTreeSet<&str> = self.versions.values().map(|v| v.stamp.as_str()).collect();
        loop {
            let stamp = stamp(millis);
            let taken = used.contains(stamp.as_str())
                || self
                    .path
                    .join(VERSIONS_DIR)
                    .join(format!("{stamp}.json"))
                    .exists();
            if !taken {
                return stamp;
            }
            millis += 1;
        }
    }
}

impl Drop for Bundle {
    /// Tries again to remove the files of deleted versions, which would otherwise come back when
    /// the project is next opened. The lock is still held.
    fn drop(&mut self) {
        let mut files = Files::new();
        for version in self.held.iter().filter_map(|name| self.versions.get(name)) {
            let file = format!("{}.json", version.stamp);
            let _ = files.remove(&self.path.join(VERSIONS_DIR).join(file));
        }
    }
}

/// `millis` since the Unix epoch as an ISO 8601 basic UTC stamp, `YYYYMMDDTHHMMSS.mmmZ`.
pub(crate) fn stamp(millis: u64) -> String {
    let (year, month, day, hour, minute, second) = civil(millis / 1000);
    format!(
        "{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}.{:03}Z",
        millis % 1000
    )
}

/// The UTC year, month, day, hour, minute and second `secs` seconds after the Unix epoch.
pub(crate) fn civil(secs: u64) -> (i64, i64, i64, u64, u64, u64) {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Whether `text` has the shape of a stamp from [`stamp`].
fn is_stamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(i, &b)| match i {
            8 => b == b'T',
            15 => b == b'.',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Opens (creating if missing) the bundle's `lock` file and takes an exclusive lock on it without
/// waiting. The lock is released when the returned file is closed, or by the OS if the process
/// dies.
fn lock(bundle: &Path) -> Result<File, Error> {
    let path = bundle.join(LOCK_FILE);
    let file = Files::new().open_or_create(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Locked(bundle.to_owned())),
        Err(TryLockError::Error(source)) => Err(Error::Io { path, source }),
    }
}

/// Refuses `path`, changing nothing there, if it has no `project.json` at `project_path`.
fn check_is_project(path: &Path, project_path: &Path) -> Result<(), Error> {
    match fs::metadata(project_path) {
        Ok(found) if found.is_file() => Ok(()),
        Err(source)
            if !path.exists()
                || !matches!(
                    source.kind(),
                    ErrorKind::NotFound | ErrorKind::NotADirectory
                ) =>
        {
            Err(Error::Io {
                path: path.to_owned(),
                source,
            })
        }
        _ => Err(Error::NotAProject(path.to_owned())),
    }
}

/// The innermost project bundle that `path`, which need not exist, is inside of; `None` if it is
/// in none. A bundle is a directory named `*.debussy`, or one holding both a `project.json` and an
/// `audio` directory, as a renamed one does.
pub fn enclosing_bundle(path: &Path) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    // Where part of the path does not exist yet, it starts from the part that does.
    let dir = path
        .ancestors()
        .skip(1)
        .find_map(|d| d.canonicalize().ok())?;
    dir.ancestors()
        .find(|dir| {
            dir.is_dir()
                && (dir
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(BUNDLE_EXTENSION))
                    || (dir.join(PROJECT_FILE).is_file() && dir.join(AUDIO_DIR).is_dir()))
        })
        .map(Path::to_owned)
}

/// Refuses a `path` for a new file or bundle that is inside a project bundle, where Debussy deletes
/// files it does not know, and where a save dialog can go on a system that shows a project as a
/// plain folder.
///
/// # Errors
///
/// [`Error::Inside`].
pub fn refuse_inside_bundle(path: &Path) -> Result<(), Error> {
    match enclosing_bundle(path) {
        Some(bundle) => Err(Error::Inside {
            path: path.to_owned(),
            bundle,
        }),
        None => Ok(()),
    }
}

fn invalid(path: &Path, reason: &str) -> Error {
    Error::Invalid {
        path: path.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Reads and parses a saved file, refusing one over [`MAX_FILE_BYTES`].
fn read_saved(path: &Path) -> Result<SavedProject, Error> {
    let file = File::open(path).map_err(io(path))?;
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(io(path))?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::TooLarge {
            path: path.to_owned(),
            what: "file size",
            limit: MAX_FILE_BYTES,
        });
    }
    migrate::parse(path, &text)
}

/// Reads and checks one version file, returning its name and state.
fn read_version(path: &Path, sample_rate: u32) -> Result<(String, SavedVersion), Error> {
    let saved = read_saved(path)?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let (Some(name), Some(stamp)) = (saved.name.clone(), saved.saved_at.clone()) else {
        return Err(invalid(path, "a version needs a name and saved_at"));
    };
    if !is_stamp(&stamp) || stamp != stem {
        return Err(invalid(path, "saved_at does not match the file name"));
    }
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err(invalid(path, "a version name must be 1 to 1024 bytes"));
    }
    if saved.sample_rate != sample_rate {
        return Err(invalid(
            path,
            "the version's sample rate differs from the project's",
        ));
    }
    let state = validate::from_saved(saved).map_err(|r| invalid(path, &r))?;
    Ok((name, SavedVersion { stamp, state }))
}

/// The `*.json` files directly in `dir`, in name order.
fn json_files(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(io(dir))? {
        let path = entry.map_err(io(dir))?.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Deletes files in `dir` left half-written by a crash. One that cannot be deleted is left:
/// nothing reads it, and the next open tries again.
fn remove_temp_files(dir: &Path, files: &mut Files) -> Result<(), Error> {
    for entry in fs::read_dir(dir).map_err(io(dir))? {
        let path = entry.map_err(io(dir))?.path();
        let temp = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(TEMP_SUFFIX));
        if temp && path.is_file() {
            let _ = files.remove(&path);
        }
    }
    Ok(())
}

/// Writes `saved` to `path` crash-safely: to `<path>.tmp`, synced, renamed over `path`, then the
/// directory synced, so `path` always holds either the old or the new file.
fn write_json<T: Serialize>(path: &Path, saved: &T, files: &mut Files) -> Result<(), Error> {
    let text = serde_json::to_vec_pretty(saved).map_err(|source| Error::Json {
        path: path.to_owned(),
        source,
    })?;
    let mut temp = path.as_os_str().to_owned();
    temp.push(TEMP_SUFFIX);
    let temp = PathBuf::from(temp);
    let mut file = files.create(&temp)?;
    file.write_all(&text).map_err(io(&temp))?;
    file.sync_all().map_err(io(&temp))?;
    drop(file);
    files.rename(&temp, path)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir)?;
    }
    Ok(())
}

/// Whether `error` says the file is not there.
fn is_missing(error: &Error) -> bool {
    matches!(error, Error::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
}

/// Refuses audio file names in `session` that differ only by case, unless `audio` holds a file of
/// each name: where a file system takes both for one file, one track's audio would be another's.
fn check_case(session: &Session, audio: &Path) -> Result<(), String> {
    let two_files =
        |a: &str, b: &str| match (audio.join(a).canonicalize(), audio.join(b).canonicalize()) {
            (Ok(a), Ok(b)) => a != b,
            _ => false,
        };
    match case_clashes(session.referenced_files())
        .iter()
        .find(|(a, b)| !two_files(a, b))
    {
        Some((a, b)) => Err(format!(
            "the audio file names {a:?} and {b:?} differ only by case"
        )),
        None => Ok(()),
    }
}

/// The names, of those `listed` in the directory `audio`, that the `used` names reach. A name is
/// itself where it is listed. Where it is not, the file system may know a file by it all the same,
/// by its own rules on case and accents, and any name differing only by case counts too.
fn names_on_disk(
    audio: &Path,
    used: &BTreeSet<&str>,
    listed: &BTreeMap<String, bool>,
) -> BTreeSet<String> {
    let mut keep = BTreeSet::new();
    let mut unlisted = BTreeSet::new();
    for &name in used {
        if listed.contains_key(name) {
            keep.insert(name.to_owned());
        } else {
            unlisted.insert(case_key(name));
            if let Ok(found) = audio.join(name).canonicalize()
                && let Some(found) = found.file_name().and_then(|n| n.to_str())
            {
                keep.insert(found.to_owned());
            }
        }
    }
    if !unlisted.is_empty() {
        keep.extend(
            listed
                .keys()
                .filter(|name| unlisted.contains(&case_key(name)))
                .cloned(),
        );
    }
    keep
}

/// Whether `name` is a file cleanup manages: a WAV file, or a MIDI take journal.
fn is_take_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".wav") || lower.ends_with(".midilog")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stamp_formats_iso_8601_basic_utc() {
        assert_eq!(stamp(0), "19700101T000000.000Z");
        // 2026-11-07 15:30:12.345 UTC.
        assert_eq!(stamp(1_794_065_412_345), "20261107T153012.345Z");
        // A leap day.
        assert_eq!(stamp(951_782_400_000), "20000229T000000.000Z");
        assert!(is_stamp(&stamp(1_794_065_412_345)));
        assert!(!is_stamp("2026-11-07T15:30:12Z"));
    }
}
