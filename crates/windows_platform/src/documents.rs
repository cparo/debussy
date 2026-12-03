//! How projects look to the system, and those it asks the app to open. Windows sends none: a
//! project is a plain folder there, which no program can be registered to open.

use std::convert::Infallible;
use std::path::PathBuf;

/// Whether the system shows a project as a plain folder, which is opened with a folder dialog and
/// which every dialog can go into.
pub const PROJECTS_ARE_FOLDERS: bool = true;

/// Whether a file dialog needs to be told which window it belongs to, to stay in front of it and
/// keep it from being used meanwhile.
pub const DIALOGS_NEED_A_WINDOW: bool = true;

/// Does nothing, and drops `on_open`: Windows never asks a running app to open a project.
///
/// # Errors
///
/// Never.
pub fn on_open_documents(_on_open: impl Fn(PathBuf) + 'static) -> Result<(), Infallible> {
    Ok(())
}
