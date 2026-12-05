//! [`Launcher`]: how the window opens and creates projects, which `debussy` implements
//! (`docs/architecture/startup.md` "Application startup").

use std::path::{Path, PathBuf};
use std::time::Duration;

use iced::window::Window;

use crate::app::App;

/// What to do with the window once it is open, on its own thread.
pub type OnWindow = Box<dyn FnOnce(&dyn Window) + Send>;

/// What an open dialog picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browse {
    /// A project or an archive, where the system shows a project as one file.
    Project,
    /// A project's folder.
    Folder,
    /// A project archive.
    Archive,
}

/// The last step of switching to a prepared project: opens the audio output and builds the
/// [`App`]. It cannot fail; a missing audio output shows in the app's status line.
pub type Start = Box<dyn FnOnce() -> App>;

/// A project in the projects folder, as the Open browser lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEntry {
    /// The project's name: its bundle's name without the extension.
    pub name: String,
    /// The project bundle's path.
    pub path: PathBuf,
    /// How long ago the project was last saved; `None` if unknown.
    pub age: Option<Duration>,
}

/// Opens and creates projects for the window, which does no I/O of its own.
///
/// Switching is split in two so that a project that fails to open leaves the current one
/// untouched: [`Launcher::prepare`] does everything that can fail while the current project
/// still runs, and its [`Start`] runs after the current project's [`App`] (and with it its
/// audio output) has been dropped.
pub trait Launcher {
    /// Asks where to create a new project, through a save dialog; `None` if cancelled.
    fn pick_new(&mut self) -> Option<PathBuf>;

    /// Asks which project to open, through a dialog for what `browse` names; `None` if cancelled.
    fn pick_open(&mut self, browse: Browse) -> Option<PathBuf>;

    /// Whether the system shows a project as a plain folder. No one dialog picks both a folder and
    /// a file, so the Open browser then has a button for each in place of Browse….
    fn projects_are_folders(&self) -> bool;

    /// What to do with the window once it is open, if anything. Asked once, before it opens.
    fn on_window(&mut self) -> Option<OnWindow>;

    /// The projects in the projects folder, most recently saved first; empty if there is no
    /// such folder.
    fn projects(&mut self) -> Vec<ProjectEntry>;

    /// The projects folder, which the Open browser names; `None` if there is none.
    fn projects_dir(&self) -> Option<PathBuf>;

    /// The user's home folder, which the Open browser writes as `~`; `None` if not known.
    fn home_dir(&self) -> Option<PathBuf>;

    /// Opens the project at `path`, or with `create` set creates it there at that sample rate
    /// in hertz, refusing a path that exists.
    ///
    /// # Errors
    ///
    /// A message for the user if the project cannot be created or opened.
    fn prepare(&mut self, path: &Path, create: Option<u32>) -> Result<Start, String>;
}
