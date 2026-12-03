//! [`Library`]: a library of Windows' own, loaded when first used. A program does not start if it
//! is linked to a library its Windows does not have; one loaded here may be missing.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use super::failure::{Context, Failure};

/// A function's address, before its signature is known.
pub(super) type Address = unsafe extern "system" fn() -> isize;

/// A library from the system folder. It is never unloaded.
#[derive(Clone, Copy)]
pub(super) struct Library(HMODULE);

impl Library {
    /// Loads the library `name`, a file name, from the system folder only. `call` is what a
    /// failure is called.
    pub(super) fn load(name: PCWSTR, call: &'static str) -> Result<Library, Failure> {
        // SAFETY: callers pass a constant, zero-ended string (`w!`). Only the system folder is
        // searched, so the library is Windows' own, and running its start-up code is as safe as if
        // it were linked.
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .during(call)
            .map(Library)
    }

    /// The address of the function `name`. `call` is what a failure is called.
    pub(super) fn function(self, name: PCSTR, call: &'static str) -> Result<Address, Failure> {
        // SAFETY: the library is loaded, and is never freed; callers pass a constant, zero-ended
        // string (`s!`).
        unsafe { GetProcAddress(self.0, name) }.ok_or_else(|| Failure::new(call, "it is missing"))
    }
}
