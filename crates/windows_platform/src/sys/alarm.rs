//! [`Alarm`]: one thread's wait until a time, or until another thread wakes it, for MIDI sent at a
//! given time (ADR-0211).

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_FAILED};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, INFINITE,
    SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForMultipleObjects,
};
use windows::core::PCWSTR;

use super::failure::{Context, Failure};

/// How long a wait that Windows refuses lasts, so that the thread asking does not spin.
const REFUSED_WAIT: Duration = Duration::from_millis(1);

/// A timer and an event, waited for together.
#[derive(Debug)]
pub(crate) struct Alarm {
    timer: OwnedHandle,
    event: OwnedHandle,
}

impl Alarm {
    /// An alarm nobody is waiting for. Its timer is a high-resolution one, or, on a Windows without
    /// those (before version 1803), one as coarse as the system's tick.
    ///
    /// # Errors
    ///
    /// If Windows gives no timer or no event.
    pub(crate) fn new() -> Result<Alarm, Failure> {
        let timer = timer(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION).or_else(|_| timer(0))?;
        // SAFETY: no attributes and no name are given. The event resets itself when a wait ends.
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .during("creating an event")?;
        Ok(Alarm {
            timer,
            // SAFETY: the handle is valid, as checked above, is owned by nothing else, and is
            // closed with `CloseHandle`, as `OwnedHandle` does.
            event: unsafe { OwnedHandle::from_raw_handle(event.0) },
        })
    }

    /// Ends the current wait, or the next if there is none. Does not block.
    pub(crate) fn wake(&self) {
        // SAFETY: the event is open as long as `self` is. The call cannot fail for an event that was
        // opened with every right.
        let _ = unsafe { SetEvent(raw(&self.event)) };
    }

    /// Waits for `after`, or without end if that is `None`, or until [`Alarm::wake`]. It may return
    /// early. Only one thread may wait.
    pub(crate) fn wait(&self, after: Option<Duration>) {
        let handles = [raw(&self.event), raw(&self.timer)];
        let waited = match after {
            None => &handles[..1],
            Some(after) => {
                // In units of 100 ns, rounded up; below 0 is from now.
                let units = i64::try_from(after.as_nanos().div_ceil(100)).unwrap_or(i64::MAX);
                let due = -units.max(1);
                // SAFETY: the timer is open as long as `self` is, and `due` outlives the call. No
                // routine is given, so no argument is needed.
                let set = unsafe { SetWaitableTimer(raw(&self.timer), &due, 0, None, None, false) };
                if set.is_err() {
                    std::thread::sleep(after.min(REFUSED_WAIT));
                    return;
                }
                &handles[..]
            }
        };
        // SAFETY: both handles are open as long as `self` is.
        if unsafe { WaitForMultipleObjects(waited, false, INFINITE) } == WAIT_FAILED {
            std::thread::sleep(REFUSED_WAIT);
        }
    }
}

/// A timer that resets itself when a wait ends, made with `flags`.
fn timer(flags: u32) -> Result<OwnedHandle, Failure> {
    // SAFETY: no attributes and no name are given.
    let timer = unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), flags, TIMER_ALL_ACCESS.0) }
        .during("creating a timer")?;
    // SAFETY: as for the event.
    Ok(unsafe { OwnedHandle::from_raw_handle(timer.0) })
}

/// `handle` as the `windows` crate takes it.
fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn test_timers_are_there_with_and_without_high_resolution() -> TestResult {
        // Every supported Windows has the first; the second is what is used without it.
        timer(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)?;
        timer(0)?;
        Ok(())
    }

    #[test]
    fn test_wait_lasts_as_long_as_asked() -> TestResult {
        let alarm = Alarm::new()?;
        for millis in [0, 1, 20] {
            let after = Duration::from_millis(millis);
            let started = Instant::now();
            alarm.wait(Some(after));
            let waited = started.elapsed();
            // The timer may count from the tick before it was set.
            assert!(waited + Duration::from_millis(1) >= after, "{waited:?}");
            assert!(waited < after + Duration::from_secs(5), "{waited:?}");
        }
        Ok(())
    }

    #[test]
    fn test_wake_ends_a_wait_begun_before_or_after_it() -> TestResult {
        let alarm = Arc::new(Alarm::new()?);
        alarm.wake();
        alarm.wait(None);
        let waker = Arc::clone(&alarm);
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            waker.wake();
        });
        let started = Instant::now();
        alarm.wait(Some(Duration::from_secs(60)));
        assert!(started.elapsed() < Duration::from_secs(30));
        thread.join().map_err(|_| "the thread panicked")?;
        // One wake ends one wait.
        let started = Instant::now();
        alarm.wait(Some(Duration::from_millis(20)));
        assert!(started.elapsed() >= Duration::from_millis(10));
        Ok(())
    }
}
