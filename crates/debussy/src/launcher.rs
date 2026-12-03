//! [`AppLauncher`]: opening and creating projects for the window, from the projects folder or
//! through file dialogs (`docs/architecture/startup.md` "Application startup",
//! `docs/architecture/project.md` "Projects folder").

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use audio_engine::Engine;
use debussy_ui::{App, Browse, Launcher, OnWindow, ProjectEntry, Start};
use engine_bridge::{Bridge, Samples};
use import_export::Lame;
use platform_interfaces::MidiDevices;
use project_model::Session;
use project_storage::{
    ARCHIVE_SPACE_MARGIN, AppSettings, BUNDLE_EXTENSION as EXTENSION, Bundle,
    Error as StorageError, delete_bundle, unpack_archive,
};
use signal_graph::Config;

use crate::dialogs::Dialogs;
use crate::platform::{SystemDevices, SystemMidi, documents, folders};
use crate::project::is_archive;
use crate::{audio, project, services};

/// The file every project bundle holds; its modification time is the project's age.
const PROJECT_FILE: &str = "project.json";
/// The most projects the Open browser lists.
const MAX_LISTED: usize = 1000;

/// Opens and creates projects, with the app settings at `settings_path`, keeping new projects
/// in `projects_dir`, and giving each the `lame` found at startup.
pub struct AppLauncher {
    settings_path: PathBuf,
    projects_dir: Option<PathBuf>,
    /// Asked for once: the interface wants it each time it draws the Open browser.
    home_dir: Option<PathBuf>,
    lame: Option<Lame>,
    dialogs: Dialogs,
}

impl AppLauncher {
    /// A launcher whose projects use the app settings at `settings_path`, creating them in and
    /// listing them from `projects_dir`, if there is one, and exporting MP3 through `lame`, if
    /// one was found.
    pub fn new(
        settings_path: PathBuf,
        projects_dir: Option<PathBuf>,
        lame: Option<Lame>,
    ) -> AppLauncher {
        AppLauncher {
            settings_path,
            projects_dir,
            home_dir: folders::home_dir(),
            lame,
            dialogs: Dialogs::default(),
        }
    }

    /// Readies the open `bundle` and its `session`: builds the waveform caches, the bridge and
    /// the engine. The returned [`Start`] does what cannot fail: it loads the app settings,
    /// starts the audio output at the project's rate and builds the [`App`].
    ///
    /// # Errors
    ///
    /// If a waveform cannot be built or the project's routing cannot run.
    pub fn ready(&self, bundle: Bundle, session: Session) -> Result<Start> {
        project::build_waveform_caches(&bundle, &session).context("building waveforms")?;
        let rate = bundle.sample_rate();
        let name = bundle.path().file_stem().map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        let (bridge, runner) = Bridge::new(
            session.state(),
            Config::new(rate, project::MAX_BLOCK),
            Samples::new(bundle.audio_dir()),
        )?;
        let output = bridge.output().context("the project has no output")?;
        let (engine, processor) = Engine::new(runner, output, rate)?;
        let settings_path = self.settings_path.clone();
        let lame = self.lame.clone();
        let dialogs = self.dialogs.clone();
        Ok(Box::new(move || {
            let settings = AppSettings::load(&settings_path);
            let (audio, started) = audio::AudioOutput::start(
                Box::new(SystemDevices::new()),
                rate,
                processor,
                settings.device.as_deref(),
            );
            let (midi, midi_error) = midi_devices();
            let services = Box::new(services::AppServices::new(
                bundle,
                audio,
                settings,
                settings_path,
                lame,
                midi,
                dialogs,
            ));
            let mut app = App::new(session, rate, bridge, engine, services);
            app.set_project_name(name);
            // The window still opens; another device can be chosen there.
            let audio_error = started
                .err()
                .map(|error| format!("No audio output: {error:#}"));
            let problems: Vec<String> = audio_error.into_iter().chain(midi_error).collect();
            if !problems.is_empty() {
                app.set_status(problems.join(". "));
            }
            app
        }))
    }

    /// Opens `path`, or creates it at `create` hertz, refusing a path that exists.
    fn load(&self, path: &Path, create: Option<u32>) -> Result<Start> {
        let opened = match create {
            Some(rate) => {
                if path.exists() {
                    bail!("{} already exists", path.display());
                }
                project::open_or_create(path, rate)?
            }
            None if is_archive(path) => return self.load_archive(path),
            None => Bundle::open(path).with_context(|| format!("opening {}", path.display()))?,
        };
        let (bundle, session) = opened;
        self.ready(bundle, session)
    }

    /// Unpacks the project archive at `path` into the projects folder, within its volume's free
    /// space less [`ARCHIVE_SPACE_MARGIN`], and opens the result; a bundle that then fails to
    /// open is deleted (`docs/architecture/archives.md` "Project archives").
    fn load_archive(&self, path: &Path) -> Result<Start> {
        let dir = self
            .projects_dir
            .as_deref()
            .context("there is no projects folder to unpack the archive into")?;
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let free = folders::available_space(dir)
            .with_context(|| format!("finding the free space for {}", dir.display()))?;
        let unpacked = unpack_archive(path, dir, free.saturating_sub(ARCHIVE_SPACE_MARGIN))
            .with_context(|| format!("unpacking {}", path.display()))?;
        let started = Bundle::open(&unpacked)
            .with_context(|| format!("opening {}", unpacked.display()))
            .and_then(|(bundle, session)| self.ready(bundle, session));
        if started.is_err() {
            // The bundle's lock was released with it; the unpacked copy is of no use.
            let _ = delete_bundle(&unpacked);
        }
        started
    }
}

/// The system's MIDI endpoints, or if it has no MIDI to give, none (MIDI is then offered nowhere)
/// and what the status line says about it.
fn midi_devices() -> (Option<Box<dyn MidiDevices>>, Option<String>) {
    match SystemMidi::new() {
        Ok(midi) => (Some(Box::new(midi)), None),
        Err(error) => (None, Some(format!("MIDI is not available: {error}"))),
    }
}

/// `path` with the bundle extension, added if it has another or none.
fn with_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some_and(|e| e == EXTENSION) {
        path
    } else {
        let mut name = path.clone().into_os_string();
        name.push(".");
        name.push(EXTENSION);
        PathBuf::from(name)
    }
}

/// The projects in `dir`, most recently saved first, at most [`MAX_LISTED`] of them: each
/// directory named `*.debussy` that holds a `project.json`. A missing or unreadable `dir` has
/// none.
fn scan(dir: &Path) -> Vec<ProjectEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let mut found: Vec<(Option<SystemTime>, ProjectEntry)> = read
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension().is_none_or(|e| e != EXTENSION) {
                return None;
            }
            let project = std::fs::metadata(path.join(PROJECT_FILE)).ok()?;
            // A project open here or in another process cannot be opened again.
            if !project.is_file() || Bundle::is_open(&path) {
                return None;
            }
            let modified = project.modified().ok();
            let name = path.file_stem()?.to_string_lossy().into_owned();
            // A time in the future counts as just now.
            let age = modified.map(|m| now.duration_since(m).unwrap_or_default());
            Some((modified, ProjectEntry { name, path, age }))
        })
        .collect();
    // Newest first; those of unknown age last, then by name.
    found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.name.cmp(&y.name)));
    found.truncate(MAX_LISTED);
    found.into_iter().map(|(_, entry)| entry).collect()
}

/// What the status line says when `path` could not be opened or created.
fn refusal(path: &Path, error: &anyhow::Error) -> String {
    let locked = error
        .chain()
        .any(|cause| matches!(cause.downcast_ref(), Some(StorageError::Locked(_))));
    if locked {
        let name = path.file_stem().map_or_else(
            || path.display().to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        return format!("Cannot open {name} because it is open in another process.");
    }
    error
        .chain()
        .find_map(|cause| project::advice(cause.downcast_ref()?))
        .unwrap_or_else(|| format!("{error:#}"))
}

/// The first of `Untitled.debussy`, `Untitled 2.debussy`, `Untitled 3.debussy` and so on not
/// taken in `dir`.
fn next_untitled(dir: &Path) -> PathBuf {
    (1u32..)
        .map(|n| match n {
            1 => dir.join(format!("Untitled.{EXTENSION}")),
            n => dir.join(format!("Untitled {n}.{EXTENSION}")),
        })
        .find(|path| !path.exists())
        .unwrap_or_else(|| dir.join(format!("Untitled.{EXTENSION}")))
}

impl Launcher for AppLauncher {
    fn pick_new(&mut self) -> Option<PathBuf> {
        let mut dialog = self
            .dialogs
            .file()
            .set_title("New project")
            .add_filter("Debussy project", &[EXTENSION]);
        let mut name = format!("Untitled.{EXTENSION}");
        // Without the folder the dialog starts where it last was.
        if let Some(dir) = &self.projects_dir
            && std::fs::create_dir_all(dir).is_ok()
        {
            if let Some(free) = next_untitled(dir).file_name() {
                name = free.to_string_lossy().into_owned();
            }
            dialog = dialog.set_directory(dir);
        }
        dialog.set_file_name(name).save_file().map(with_extension)
    }

    fn pick_open(&mut self, browse: Browse) -> Option<PathBuf> {
        let mut dialog = self.dialogs.file().set_title("Open project");
        if let Some(dir) = self.projects_dir.as_ref().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        match browse {
            // A package (ADR-0131), which the open panel picks as a file.
            Browse::Project => dialog
                .add_filter("Debussy project or archive", &[EXTENSION, "zip"])
                .pick_file(),
            Browse::Folder => dialog.pick_folder(),
            Browse::Archive => dialog
                .add_filter("Debussy project archive", &["zip"])
                .pick_file(),
        }
    }

    fn projects_are_folders(&self) -> bool {
        documents::PROJECTS_ARE_FOLDERS
    }

    fn on_window(&mut self) -> Option<OnWindow> {
        self.dialogs.on_window()
    }

    fn projects(&mut self) -> Vec<ProjectEntry> {
        self.projects_dir.as_deref().map(scan).unwrap_or_default()
    }

    fn projects_dir(&self) -> Option<PathBuf> {
        self.projects_dir.clone()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        self.home_dir.clone()
    }

    fn prepare(&mut self, path: &Path, create: Option<u32>) -> Result<Start, String> {
        self.load(path, create).map_err(|e| refusal(path, &e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_with_extension_adds_it_only_when_missing() {
        assert_eq!(
            with_extension(PathBuf::from("/a/Song")),
            PathBuf::from("/a/Song.debussy")
        );
        assert_eq!(
            with_extension(PathBuf::from("/a/Song.debussy")),
            PathBuf::from("/a/Song.debussy")
        );
        assert_eq!(
            with_extension(PathBuf::from("/a/Song.v2")),
            PathBuf::from("/a/Song.v2.debussy")
        );
    }

    #[test]
    fn test_prepare_refuses_to_create_over_an_existing_path() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("debussy-launcher-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut launcher = AppLauncher::new(dir.join("settings.json"), None, None);
        let result = launcher.prepare(&dir, Some(48_000));
        std::fs::remove_dir_all(&dir)?;
        let Err(message) = result else {
            bail!("created over an existing path");
        };
        assert!(message.contains("already exists"), "{message}");
        Ok(())
    }

    /// A folder dialog picks any folder, and where a project is a plain folder the save dialog goes
    /// into it.
    #[test]
    fn test_prepare_refuses_folders_that_are_no_project_and_places_inside_one() -> Result<()> {
        let dir = temp_dir("launcher-folders")?;
        let mut launcher = AppLauncher::new(dir.join("settings.json"), None, None);
        let mut refused = |path: &Path, create| match launcher.prepare(path, create) {
            Ok(_) => bail!("{} was accepted", path.display()),
            Err(message) => Ok(message),
        };
        let song = dir.join("Song.debussy");
        drop(Bundle::create(&song, 48_000)?);
        let audio = song.join("audio");

        assert_eq!(
            refused(&dir.join("Song.debussy").join("New.debussy"), Some(48_000))?,
            "Nothing can be saved inside the project Song. Choose a place outside it."
        );
        assert!(refused(&audio.join("New.debussy"), Some(48_000))?.contains("project Song"));
        assert!(refused(&song, Some(48_000))?.contains("already exists"));

        assert_eq!(
            refused(&audio, None)?,
            "audio is a part of the project Song. Choose Song.debussy instead."
        );
        let other = dir.join("Samples");
        std::fs::create_dir_all(&other)?;
        std::fs::write(other.join("kick.tmp"), b"kept")?;
        assert_eq!(
            refused(&other, None)?,
            "Samples is not a Debussy project. A project is a folder such as Song.debussy."
        );
        assert_eq!(std::fs::read_dir(&other)?.count(), 1, "nothing is touched");
        Ok(())
    }

    #[test]
    fn test_prepare_reports_a_missing_project() {
        let mut launcher = AppLauncher::new(PathBuf::from("settings.json"), None, None);
        let missing = std::env::temp_dir().join("debussy-launcher-missing.debussy");
        assert!(launcher.prepare(&missing, None).is_err());
        assert!(!missing.exists(), "opening never creates");
    }

    #[test]
    fn test_prepare_refuses_a_project_open_elsewhere() -> Result<()> {
        let dir = temp_dir("launcher-locked")?;
        let path = dir.join("Song.debussy");
        let _held = Bundle::create(&path, 48_000)?;
        let mut launcher = AppLauncher::new(dir.join("settings.json"), None, None);
        let result = launcher.prepare(&path, None);
        let Err(message) = result else {
            bail!("opened a project another holder has locked");
        };
        assert_eq!(
            message,
            "Cannot open Song because it is open in another process."
        );
        Ok(())
    }

    /// Copies the directory `from` and all it holds to `to`.
    fn copy_dir(from: &Path, to: &Path) -> Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let to = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy_dir(&entry.path(), &to)?;
            } else {
                std::fs::copy(entry.path(), &to)?;
            }
        }
        Ok(())
    }

    /// Projects with audio and MIDI made on each system (see `project_storage`'s
    /// `tests/portable.rs`), opened as the window opens them, up to starting the audio output.
    #[test]
    fn test_prepare_opens_projects_made_on_each_system() -> Result<()> {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../project_storage/tests/fixtures");
        for system in ["macos", "windows"] {
            let made = fixtures.join(system);
            let dir = temp_dir(&format!("made-on-{system}"))?;
            let projects = dir.join("projects");
            let mut launcher =
                AppLauncher::new(dir.join("settings.json"), Some(projects.clone()), None);
            let folder = dir.join("Song.debussy");
            copy_dir(&made.join("Song.debussy"), &folder)?;
            for (path, opened) in [
                (folder.clone(), folder),
                (made.join("Song.debussy.zip"), projects.join("Song.debussy")),
            ] {
                let started = launcher.prepare(&path, None);
                assert!(started.is_ok(), "{}: {:?}", path.display(), started.err());
                let cache = opened.join("cache").join("Grüße 1 L.wav.waveform");
                assert!(cache.is_file(), "{} is missing", cache.display());
            }
        }
        Ok(())
    }

    #[test]
    fn test_scan_leaves_out_open_projects() -> Result<()> {
        let dir = temp_dir("scan-open")?;
        let held = Bundle::create(&dir.join("Open.debussy"), 48_000)?;
        drop(Bundle::create(&dir.join("Closed.debussy"), 48_000)?);
        let names = |dir: &Path| scan(dir).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(names(&dir), ["Closed"]);
        drop(held);
        let mut all = names(&dir);
        all.sort();
        assert_eq!(all, ["Closed", "Open"]);
        Ok(())
    }

    /// A fresh, empty directory for one test, named `name`.
    fn temp_dir(name: &str) -> Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!("debussy-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// A bundle named `name` in `dir`, saved `age_secs` seconds ago.
    fn bundle(dir: &Path, name: &str, age_secs: u64) -> Result<()> {
        let path = dir.join(name);
        std::fs::create_dir_all(&path)?;
        let file = std::fs::File::create(path.join(PROJECT_FILE))?;
        let saved = SystemTime::now() - std::time::Duration::from_secs(age_secs);
        file.set_modified(saved)?;
        Ok(())
    }

    #[test]
    fn test_scan_keeps_only_bundles_newest_first() -> Result<()> {
        let dir = temp_dir("scan")?;
        bundle(&dir, "Old.debussy", 3600)?;
        bundle(&dir, "New.debussy", 10)?;
        bundle(&dir, "NotABundle", 0)?;
        std::fs::create_dir_all(dir.join("Empty.debussy"))?;
        std::fs::write(dir.join("File.debussy"), b"")?;
        let entries = scan(&dir);
        std::fs::remove_dir_all(&dir)?;
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["New", "Old"]);
        assert_eq!(entries[0].path, dir.join("New.debussy"));
        let age = entries[1].age.context("no age")?;
        assert!((3600..3700).contains(&age.as_secs()), "{age:?}");
        Ok(())
    }

    #[test]
    fn test_scan_of_a_missing_folder_is_empty() {
        let missing = std::env::temp_dir().join("debussy-scan-missing-folder");
        assert!(scan(&missing).is_empty());
    }

    #[test]
    fn test_next_untitled_skips_taken_names() -> Result<()> {
        let dir = temp_dir("untitled")?;
        let first = next_untitled(&dir);
        std::fs::create_dir_all(dir.join("Untitled.debussy"))?;
        std::fs::create_dir_all(dir.join("Untitled 2.debussy"))?;
        let third = next_untitled(&dir);
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(first, dir.join("Untitled.debussy"));
        assert_eq!(third, dir.join("Untitled 3.debussy"));
        Ok(())
    }
}
