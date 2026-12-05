//! Where a program with a window prints to (`docs/architecture/startup.md` "Printed messages and
//! startup errors", ADR-0215).

use crate::sys;

/// The place printed messages go: the console Debussy was started from, or wherever its output was
/// sent.
#[derive(Debug)]
pub struct Console {
    /// Whether this program attached to its parent's console. A program with a console of its own,
    /// as a debug build is, does not.
    attached: bool,
}

impl Console {
    /// Attaches to the console of the process that started this one, if it has one. Output sent to
    /// a file or a pipe still goes there. Call this before anything is printed.
    #[must_use]
    pub fn attach() -> Console {
        Console {
            attached: sys::attach_parent_console(),
        }
    }

    /// Whether an error printed now can reach anyone.
    #[must_use]
    pub fn can_print(&self) -> bool {
        sys::has_error_stream()
    }

    /// Leaves the console attached to, so that closing it, or pressing Ctrl+C in it, does not end
    /// the program. Output sent to a file or a pipe still goes there.
    pub fn leave(&mut self) {
        if std::mem::take(&mut self.attached) {
            sys::leave_console();
        }
    }
}
