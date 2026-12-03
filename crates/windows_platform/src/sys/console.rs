//! The console a windowed program was started from. A program without a console window of its own
//! can write to its parent's after attaching to it, but attaching may put the console in the place
//! of a file or pipe the output was sent to, so those are put back (ADR-0215).

use std::fs::OpenOptions;
use std::os::windows::io::IntoRawHandle;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, CONSOLE_MODE, FreeConsole, GetConsoleMode, GetStdHandle,
    STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};

/// Each standard stream, with the console's own name for it.
const STREAMS: [(STD_HANDLE, &str); 3] = [
    (STD_INPUT_HANDLE, "CONIN$"),
    (STD_OUTPUT_HANDLE, "CONOUT$"),
    (STD_ERROR_HANDLE, "CONOUT$"),
];

/// The handle of the standard stream `which`, if it leads to a file, a pipe or a device.
fn stream(which: STD_HANDLE) -> Option<HANDLE> {
    // SAFETY: this reads a value the process was started with or has set.
    let handle = unsafe { GetStdHandle(which) }.ok()?;
    // SAFETY: the value may be of no open handle, for which the answer is "unknown".
    let kind = unsafe { GetFileType(handle) };
    (kind != FILE_TYPE_UNKNOWN).then_some(handle)
}

/// Makes `handle` the standard stream `which`; a null one leaves it without any.
fn set_stream(which: STD_HANDLE, handle: HANDLE) {
    // SAFETY: the value is only stored. Callers pass null or a handle that stays open: one the
    // process was started with, or one given up to it. A failure leaves the stream as it was.
    let _ = unsafe { SetStdHandle(which, handle) };
}

/// Attaches to the console of the process that started this one, if it has one and this one does
/// not. The standard streams that led nowhere then lead to it; the others are as they were.
/// Returns whether it attached.
pub(crate) fn attach_parent_console() -> bool {
    let before = STREAMS.map(|(which, _)| stream(which));
    // SAFETY: this takes no pointer, and fails without effect if there is nothing to attach to.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return false;
    }
    for ((which, name), before) in STREAMS.into_iter().zip(before) {
        if let Some(handle) = before {
            set_stream(which, handle);
        } else if stream(which).is_none()
            && let Ok(file) = OpenOptions::new().read(true).write(true).open(name)
        {
            // The stream keeps it open.
            set_stream(which, HANDLE(file.into_raw_handle()));
        }
    }
    true
}

/// Leaves the console attached to, taking it from the standard streams that led to it. Printing to
/// those does nothing afterwards.
pub(crate) fn leave_console() {
    for (which, _) in STREAMS {
        let mut mode = CONSOLE_MODE::default();
        // SAFETY: the handle is open, and the pointer is to a valid place for the mode. This fails
        // for what is no console.
        if stream(which).is_some_and(|h| unsafe { GetConsoleMode(h, &mut mode) }.is_ok()) {
            set_stream(which, HANDLE::default());
        }
    }
    // SAFETY: no standard stream leads to the console any more, and nothing else holds it.
    let _ = unsafe { FreeConsole() };
}

/// Whether what is printed to standard error goes anywhere.
pub(crate) fn has_error_stream() -> bool {
    stream(STD_ERROR_HANDLE).is_some()
}
