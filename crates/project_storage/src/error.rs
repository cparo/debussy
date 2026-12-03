//! The crate's error type.

use std::path::PathBuf;

/// Why a bundle could not be read, written or cleaned up.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or directory operation failed.
    #[error("{path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
    /// A file is not valid JSON of the saved format.
    #[error("{path}: {source}")]
    Json {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        source: serde_json::Error,
    },
    /// The file was written by a newer Debussy.
    #[error("{path} is format version {found}; this build reads up to {supported}")]
    NewerFormat {
        /// The file.
        path: PathBuf,
        /// Its format version.
        found: u32,
        /// The newest this build reads.
        supported: u32,
    },
    /// The file is over a load limit: too large, too deeply nested, or holding too many items.
    #[error("{path}: {what} is over the limit of {limit}")]
    TooLarge {
        /// The file.
        path: PathBuf,
        /// What is over the limit.
        what: &'static str,
        /// The limit.
        limit: u64,
    },
    /// The file parses but describes an invalid project.
    #[error("{path}: {reason}")]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        reason: String,
    },
    /// A file is not a project archive, or breaks a rule for one (`docs/architecture/archives.md`
    /// "Project archives").
    #[error("{path}: {reason}")]
    Archive {
        /// The archive.
        path: PathBuf,
        /// What is wrong.
        reason: String,
    },
    /// A bundle already exists where a new one was to be made.
    #[error("{0} already exists")]
    Exists(PathBuf),
    /// There is no `project.json` at the path, so it is not a project bundle.
    #[error("{0} is not a Debussy project")]
    NotAProject(PathBuf),
    /// A new file or bundle was to be made inside a project bundle.
    #[error("{path} is inside a project")]
    Inside {
        /// Where it was to be made.
        path: PathBuf,
        /// The bundle, as a canonical path, whose name alone is fit to show.
        bundle: PathBuf,
    },
    /// Another process has the bundle open (`docs/architecture/project.md` "Project bundle").
    #[error("{0} is open in another Debussy process")]
    Locked(PathBuf),
    /// A sample rate other than 44.1, 48, 88.2 or 96 kHz (`docs/architecture/engine.md` "Sample
    /// rate").
    #[error("{0} Hz is not a project sample rate")]
    SampleRate(u32),
}
