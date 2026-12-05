//! [`ProAudio`]: an audio thread's registration with the Multimedia Class Scheduler Service
//! (MMCSS), which gives it the priority Windows keeps for audio (ADR-0203).

use std::ffi::c_void;
use std::mem::transmute;

use windows::core::{BOOL, PCWSTR, s, w};

use super::failure::Failure;
use super::library::{Address, Library};

/// `AvSetMmThreadCharacteristicsW`, given the task's name and where its index is. Returns null if
/// it fails.
type Register = unsafe extern "system" fn(PCWSTR, *mut u32) -> *mut c_void;
/// `AvRevertMmThreadCharacteristics`, given what the function above returned.
type Revert = unsafe extern "system" fn(*mut c_void) -> BOOL;

/// What the thread that owns this is to Windows.
enum State {
    /// [`ProAudio::register`] has not run.
    Waiting,
    /// Registered. The handle is never 0, and is kept as a number so that this can be sent to its
    /// thread before it registers.
    Registered(isize),
    /// Windows refused, and is not asked again.
    Refused,
}

/// The registration of the thread that owns this, which ends when this is dropped.
pub(crate) struct ProAudio {
    register: Register,
    revert: Revert,
    state: State,
}

impl ProAudio {
    /// Finds the functions [`ProAudio::register`] needs, so that it loads nothing. Call on a thread
    /// that may wait.
    ///
    /// # Errors
    ///
    /// If this Windows does not have them.
    pub(crate) fn load() -> Result<ProAudio, Failure> {
        const CALL: &str = "loading the multimedia scheduler";
        let library = Library::load(w!("avrt.dll"), CALL)?;
        let register = library.function(s!("AvSetMmThreadCharacteristicsW"), CALL)?;
        let revert = library.function(s!("AvRevertMmThreadCharacteristics"), CALL)?;
        Ok(ProAudio {
            // SAFETY: the address is that function's, and this is its documented signature, with
            // the handle as a pointer, which is what it is.
            register: unsafe { transmute::<Address, Register>(register) },
            // SAFETY: as above.
            revert: unsafe { transmute::<Address, Revert>(revert) },
            state: State::Waiting,
        })
    }

    /// Registers the calling thread as a "Pro Audio" one, the first time only. If Windows refuses,
    /// the thread runs on at the priority it has. Call from the thread that will drop this.
    ///
    /// The first call is a system call; the rest are a comparison.
    pub(crate) fn register(&mut self) {
        if !matches!(self.state, State::Waiting) {
            return;
        }
        let mut index = 0;
        // SAFETY: the name is a constant, zero-ended string, and `index` is a valid place for the
        // number, 0 as a thread joining no other's task must have it.
        let handle = unsafe { (self.register)(w!("Pro Audio"), &mut index) };
        self.state = if handle.is_null() {
            State::Refused
        } else {
            State::Registered(handle as isize)
        };
    }
}

impl Drop for ProAudio {
    fn drop(&mut self) {
        if let State::Registered(handle) = self.state {
            // SAFETY: `handle` came from the function this one undoes, and is used once. On any
            // thread but the one registered the call fails and does nothing else, and Windows ends
            // the registration when that thread exits.
            let _ = unsafe { (self.revert)(handle as *mut c_void) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use windows::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};

    /// The calling thread's priority.
    fn priority() -> i32 {
        // SAFETY: no requirement; the handle is the calling thread's own.
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    #[test]
    fn test_register_happens_once_and_ends_when_dropped() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut pro_audio = ProAudio::load()?;
        let run = move || {
            let before = priority();
            let mut handle = || {
                pro_audio.register();
                match pro_audio.state {
                    State::Registered(handle) => handle,
                    State::Waiting | State::Refused => 0,
                }
            };
            let (first, again) = (handle(), handle());
            assert_eq!(first, again, "registered a second time");
            let during = priority();
            drop(pro_audio);
            (first != 0, before, during, priority())
        };
        let (registered, before, during, after) = std::thread::spawn(run)
            .join()
            .map_err(|_| "the thread panicked")?;
        // A refusal is allowed: the service is off on some servers. Said past the runner's capture.
        let _ = writeln!(
            std::io::stderr(),
            "MMCSS test: registered: {registered}; priority {before}, then {during}, then {after}"
        );
        assert_eq!(before, after);
        Ok(())
    }
}
