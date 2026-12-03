//! Where a program with a window prints to (`docs/architecture/startup.md` "Printed messages and
//! startup errors"). On macOS a program always has the output it was started with.

/// The place printed messages go.
#[derive(Debug)]
pub struct Console;

impl Console {
    /// The output the program was started with.
    #[must_use]
    pub fn attach() -> Console {
        Console
    }

    /// Whether an error printed now can reach anyone: always, if only in the system's log.
    #[must_use]
    pub fn can_print(&self) -> bool {
        true
    }

    /// Does nothing: a program here keeps the output it was started with.
    pub fn leave(&mut self) {}
}
