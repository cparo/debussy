//! The system's dialogs: file dialogs that belong to the window, and the message shown when
//! Debussy cannot start and nothing printed would be seen (`docs/architecture/startup.md`,
//! ADR-0215, ADR-0217).

use std::sync::{Arc, Mutex, PoisonError};

use debussy_ui::OnWindow;
use rfd::{FileDialog, MessageDialog, MessageLevel};

use crate::platform::documents;

/// Where every file dialog comes from. Clones share the window the dialogs belong to.
#[derive(Clone, Default)]
pub struct Dialogs {
    /// A dialog without anything set but the window it belongs to, once that is known.
    blank: Arc<Mutex<FileDialog>>,
}

impl Dialogs {
    /// A file dialog with nothing set. It belongs to the window if this system needs that.
    pub fn file(&self) -> FileDialog {
        self.blank
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Where a dialog has to belong to the window, what to do with that once it is open.
    pub fn on_window(&self) -> Option<OnWindow> {
        if !documents::DIALOGS_NEED_A_WINDOW {
            return None;
        }
        let blank = Arc::clone(&self.blank);
        Some(Box::new(move |window| {
            *blank.lock().unwrap_or_else(PoisonError::into_inner) =
                FileDialog::new().set_parent(window);
        }))
    }
}

/// Shows why Debussy could not start, and waits for the user to close it.
pub fn show_startup_error(message: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("Debussy")
        .set_description(message)
        .show();
}
