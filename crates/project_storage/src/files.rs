//! Renaming, deleting and syncing files on every system (`docs/architecture/project.md`
//! "Saving", ADR-0193). On Windows a virus scanner or indexer can hold a file for a moment and
//! refuse its renaming or deletion, and a directory cannot be synced. This is the only module of
//! the crate that depends on the system, through `cfg!(windows)` and `std` alone.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::error::Error;

/// How long one save, clean-up or archive waits for held files, over all its files.
const HOLD_LIMIT: Duration = Duration::from_secs(1);

/// The first wait for a held file; each later one is twice as long, up to [`LONGEST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_millis(10);

/// The longest single wait for a held file.
const LONGEST_WAIT: Duration = Duration::from_millis(100);

/// The errors with which Windows refuses an operation on a held file: `ERROR_ACCESS_DENIED`,
/// `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`, and for a directory holding one,
/// `ERROR_DIR_NOT_EMPTY` and `ERROR_DELETE_PENDING`. The first also means a lack of permission,
/// which waiting does not cure, so the waiting is short.
const HELD_ERRORS: [i32; 5] = [5, 32, 33, 145, 303];

/// File operations that wait for files held by other programs, for at most [`HOLD_LIMIT`]
/// together. Elsewhere than on Windows they never wait.
#[derive(Debug)]
pub(crate) struct Files {
    /// How much longer to wait.
    left: Duration,
}

impl Files {
    /// Operations that have not waited yet.
    pub(crate) fn new() -> Files {
        Files { left: HOLD_LIMIT }
    }

    /// Opens a new or emptied file at `path` for writing.
    pub(crate) fn create(&mut self, path: &Path) -> Result<File, Error> {
        self.run(path, || File::create(path))
    }

    /// Opens the file at `path` for writing as it is, creating it if missing.
    pub(crate) fn open_or_create(&mut self, path: &Path) -> Result<File, Error> {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(false);
        self.run(path, || options.open(path))
    }

    /// Renames `from` to `to`, replacing a file there.
    pub(crate) fn rename(&mut self, from: &Path, to: &Path) -> Result<(), Error> {
        self.run(to, || fs::rename(from, to))
    }

    /// Deletes the file at `path`.
    pub(crate) fn remove(&mut self, path: &Path) -> Result<(), Error> {
        self.run(path, || fs::remove_file(path))
    }

    /// Deletes the directory at `path` and all it holds.
    pub(crate) fn remove_dir_all(&mut self, path: &Path) -> Result<(), Error> {
        self.run(path, || fs::remove_dir_all(path))
    }

    fn run<T>(
        &mut self,
        path: &Path,
        operation: impl FnMut() -> io::Result<T>,
    ) -> Result<T, Error> {
        retry(&mut self.left, is_held, std::thread::sleep, operation).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })
    }
}

/// Deletes the project bundle at `path`, such as one just unpacked that turned out not to open,
/// waiting briefly for files held by other programs.
///
/// # Errors
///
/// [`Error::Io`].
pub fn delete_bundle(path: &Path) -> Result<(), Error> {
    Files::new().remove_dir_all(path)
}

/// Syncs a directory, so renames and deletions in it survive a crash. Windows has no such
/// operation, so there it does nothing.
pub(crate) fn sync_dir(dir: &Path) -> Result<(), Error> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|source| Error::Io {
            path: dir.to_owned(),
            source,
        })
}

/// Whether `error` is how this system refuses an operation on a file another program holds.
fn is_held(error: &io::Error) -> bool {
    cfg!(windows)
        && error
            .raw_os_error()
            .is_some_and(|code| HELD_ERRORS.contains(&code))
}

/// Runs `operation` until it succeeds, fails with an error that is not `held`, or the waits
/// between tries have used up `left`.
fn retry<T>(
    left: &mut Duration,
    held: impl Fn(&io::Error) -> bool,
    mut wait: impl FnMut(Duration),
    mut operation: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut next = FIRST_WAIT;
    loop {
        match operation() {
            Err(error) if !left.is_zero() && held(&error) => {
                let now = next.min(*left);
                wait(now);
                *left -= now;
                next = (next * 2).min(LONGEST_WAIT);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An operation that fails `failures` times, counting its calls in `calls`.
    fn failing(failures: u32, calls: &mut u32) -> impl FnMut() -> io::Result<()> + '_ {
        move || {
            *calls += 1;
            if *calls <= failures {
                Err(io::Error::from_raw_os_error(32))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn test_retry_waits_for_a_held_file_within_the_limit() -> io::Result<()> {
        let (mut left, mut calls, mut waited) = (HOLD_LIMIT, 0, Duration::ZERO);
        retry(&mut left, |_| true, |d| waited += d, failing(3, &mut calls))?;
        assert_eq!((calls, waited), (4, Duration::from_millis(70)));
        assert_eq!(left + waited, HOLD_LIMIT);
        Ok(())
    }

    #[test]
    fn test_retry_gives_up_at_the_limit_and_then_tries_once() {
        let (mut left, mut calls, mut waited) = (HOLD_LIMIT, 0, Duration::ZERO);
        let operation = failing(u32::MAX, &mut calls);
        assert!(retry(&mut left, |_| true, |d| waited += d, operation).is_err());
        assert_eq!((left, waited), (Duration::ZERO, HOLD_LIMIT));
        assert!(calls > 10, "{calls}");
        // The next file of the same operation is not waited for.
        let mut calls = 0;
        let operation = failing(u32::MAX, &mut calls);
        assert!(retry(&mut left, |_| true, |d| waited += d, operation).is_err());
        assert_eq!((calls, waited), (1, HOLD_LIMIT));
    }

    #[test]
    fn test_retry_returns_other_errors_at_once() {
        let (mut left, mut calls, mut waited) = (HOLD_LIMIT, 0, Duration::ZERO);
        let operation = failing(u32::MAX, &mut calls);
        assert!(retry(&mut left, |_| false, |d| waited += d, operation).is_err());
        assert_eq!((calls, waited), (1, Duration::ZERO));
    }

    #[test]
    fn test_is_held_knows_windows_errors_only_there() {
        let sharing_violation = io::Error::from_raw_os_error(32);
        assert_eq!(is_held(&sharing_violation), cfg!(windows));
        assert!(!is_held(&io::Error::from(io::ErrorKind::NotFound)));
    }
}
