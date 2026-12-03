//! [`Failure`]: the error of every call to Windows in this module.

use std::fmt;

/// A failed Windows call: what was being done, and what Windows said.
#[derive(Debug, Clone)]
pub(crate) struct Failure {
    /// What failed.
    call: &'static str,
    /// Windows' own error, or the reason given here.
    reason: String,
}

impl Failure {
    /// A failure of `call` that Windows did not report itself.
    pub(super) fn new(call: &'static str, reason: impl Into<String>) -> Self {
        Failure {
            call,
            reason: reason.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed: {}", self.call, self.reason)
    }
}

impl std::error::Error for Failure {}

/// Names the call behind a Windows error.
pub(super) trait Context<T> {
    /// This result, with its error as the [`Failure`] of `call`.
    fn during(self, call: &'static str) -> Result<T, Failure>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn during(self, call: &'static str) -> Result<T, Failure> {
        self.map_err(|e| {
            let code = e.code().0 as u32;
            Failure::new(call, format!("{} ({code:#010X})", e.message().trim()))
        })
    }
}
