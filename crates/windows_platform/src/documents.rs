//! Projects the system asks the app to open. Windows sends none: a project is a plain folder
//! there, which no program can be registered to open.

use std::convert::Infallible;
use std::path::PathBuf;

/// Does nothing, and drops `on_open`: Windows never asks a running app to open a project.
///
/// # Errors
///
/// Never.
pub fn on_open_documents(_on_open: impl Fn(PathBuf) + 'static) -> Result<(), Infallible> {
    Ok(())
}
